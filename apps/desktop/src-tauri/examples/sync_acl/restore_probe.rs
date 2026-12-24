use crate::{auth, backup, commands, desktop_lifecycle, jobs, storage};
use rusqlite::Connection;
use serde_json::json;
use std::{fs, path::PathBuf};
use tauri::{Listener, Manager};

fn seed(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("BEGIN;
        CREATE TABLE fixture_restore(v TEXT NOT NULL);
        INSERT INTO fixture_restore VALUES('saved');
        INSERT INTO github_accounts(id,login,token_ref) VALUES('fixture','sample','none');
        INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,spend_authorized_until)
          VALUES('single','fixture','repo_card','repository','item','queued','2999-01-01');
        INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
          VALUES('batch','fixture','summarize','succeeded','spend-batch:v1:fixture','{}');
        INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,input_tokens,output_tokens,reserved_at,settled_at)
          VALUES('history','search','succeeded',0,700,300,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP);
        COMMIT;")
}

pub(super) fn run(mode: &str) {
    assert!(matches!(mode, "button" | "later" | "resident"));
    let home = PathBuf::from(std::env::var_os("FSL_SYNC_TEST_HOME").expect("需要隔离目录"));
    assert_eq!(std::env::var_os("HOME").as_deref(), Some(home.as_os_str()));
    assert!(home.join(".sync-test").is_file());
    auth::block_secure_store_for_test("恢复测试禁止真实凭据");
    let manual = mode == "later";
    let resident = mode == "resident";
    let context = tauri::generate_context!("examples/sync_acl/tauri.conf.json");
    let id = "com.foxwork.fsl.sync-acl.dev";
    assert_eq!(context.config().identifier, id);
    tauri::Builder::default()
        .on_window_event(desktop_lifecycle::window_event)
        .invoke_handler(tauri::generate_handler![
            commands::backup::request_restore_backup, commands::backup::get_backup_status,
            commands::backup::list_backups, commands::backup::restart_for_pending_restore,
        ])
        .setup(move |app| {
            let data = app.path().app_data_dir()?;
            assert!(data.starts_with(&home) && data.ends_with(id));
            let phase = if home.join("checked.json").is_file() { 3 } else if home.join("armed.json").is_file() { 2 } else { 1 };
            let pid = std::process::id();
            let db_path = data.join(storage::SQLITE_DATABASE_FILE_NAME);
            let pending = data.join("pending-restore.json");
            assert_eq!(pending.exists(), phase == 2);
            storage::AppStorage::claim_process(app.handle())?;
            assert!(commands::backup::apply_pending_restore_at_startup(app.handle())?);
            storage::AppStorage::activate_process(app.handle())?;
            let store = storage::AppStorage::from_app_handle(app.handle())?;
            let db = Connection::open(store.database_path())?;
            #[cfg(target_os = "macos")]
            if resident {
                drop(db);
                let address = crate::local_api::start_at(db_path.clone(), "127.0.0.1:0".parse()?)?;
                let handle = app.handle().clone();
                let evidence = home.join("resident.json");
                tauri::WebviewWindowBuilder::new(app,"main",tauri::WebviewUrl::App("index.html".into()))
                    .incognito(true).visible(false).build()?;
                std::thread::spawn(move || {
                    crate::lifecycle::cycles(&handle, &db_path).expect("隔离进程应能隐藏及唤回");
                    assert_eq!(crate::local_api::start_at(db_path, "127.0.0.1:0".parse().unwrap()).unwrap(),address);
                    assert_eq!(std::net::TcpListener::bind(address).unwrap_err().kind(), std::io::ErrorKind::AddrInUse);
                    fs::write(evidence,serde_json::to_vec(&json!({"pid":pid,"port":address.port(),"listeners":1})).unwrap()).unwrap();
                    handle.exit(0);
                });
                return Ok(());
            }
            let control = jobs::queue_control_path(&db_path);
            let now = commands::backup::get_backup_status(app.handle().clone())?;
            if phase == 1 {
                assert_eq!(now.restore_state, backup::pending_restart::RestoreState::None);
                seed(&db)?;
                jobs::set_daily_budget(&control,100_000)?;
                jobs::set_on_demand_budget(&control,100_000)?;
                backup::create_backup(&db_path,&data.join("backups"),backup::BackupKind::Manual)?;
                db.execute("UPDATE fixture_restore SET v='live'",[])?;
                drop(db);
                let exit = app.handle().clone();
                app.listen_any("restore-fixture-exit",move |_| exit.exit(0));
                app.listen_any("restore-fixture-error",move |event| {
                    eprintln!("RESTORE_FIXTURE_ERROR|{}",event.payload());
                    std::process::exit(2);
                });
                fs::write(home.join("armed.json"),serde_json::to_vec(&json!({"pid":pid,"startup":"none"}))?)?;
                let script = format!("window.MANUAL={manual};\n{}", include_str!("restore_probe.js"));
                tauri::WebviewWindowBuilder::new(app,"main",tauri::WebviewUrl::App("index.html".into()))
                    .incognito(true).visible(false).initialization_script(script).build()?;
            } else {
                let expected = if phase == 2 {backup::pending_restart::RestoreState::Completed} else {backup::pending_restart::RestoreState::None};
                assert_eq!(now.restore_state,expected);
                let marker:String=db.query_row("SELECT v FROM fixture_restore",[],|r|r.get(0))?;
                assert_eq!(marker,if phase==2 {"saved"} else {"after"});
                let c=jobs::read_control(&control);
                assert_eq!((c.daily_budget_tokens,c.on_demand_daily_budget_tokens),(0,0));
                assert!(c.full_scan.is_none());
                let receipt:(i64,i64,i64)=db.query_row("SELECT
                   (SELECT count(*) FROM ai_jobs WHERE spend_authorized_until IS NOT NULL),
                   (SELECT json_extract(payload_json,'$.revokedByRestore') FROM jobs WHERE id='batch'),
                   (SELECT sum(input_tokens+output_tokens) FROM ai_spend_requests)",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
                assert_eq!(receipt,(0,1,1000));
                assert_eq!(db.query_row("PRAGMA integrity_check",[],|r|r.get::<_,String>(0))?,"ok");
                assert!(!db.prepare("PRAGMA foreign_key_check")?.exists([])?);
                assert!(!pending.exists());
                if phase==2 { db.execute("UPDATE fixture_restore SET v='after'",[])?; }
                drop(db);
                app.manage(jobs::start_worker(&db_path,vec![]));
                fs::write(home.join(if phase==2 {"checked.json"} else {"third.json"}),serde_json::to_vec(&json!({
                    "pid":pid,"phase":phase,"marker":marker,"authorizedSingle":receipt.0,"revokedBatch":receipt.1,
                    "history":receipt.2,"budgets":[0,0],"integrity":"ok","foreignKeys":0,"startupState":expected,
                    "workerAfterRestore":true
                }))?)?;
                let exit=app.handle().clone();
                std::thread::spawn(move||exit.exit(0));
            }
            Ok(())
        })
        .build(context).expect("隔离恢复应用装配失败")
        .run(desktop_lifecycle::run_event);
}
