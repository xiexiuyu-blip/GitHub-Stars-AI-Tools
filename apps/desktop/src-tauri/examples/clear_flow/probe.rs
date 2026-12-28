use crate::{
    auth, backup, commands, desktop_lifecycle, item_commands, jobs, local_captures, spend_guard,
    storage::{
        self,
        local_clear::{Status, PROCESS},
        AppStorage,
    },
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tauri::{Listener, Manager};

const GITHUB: &str = "github-pat";

fn slots() -> [String; 5] {
    use commands::credentials::{ai_api_key_account, embedding_keychain_account};
    [
        ai_api_key_account("openai").unwrap(),
        ai_api_key_account("openai-compatible").unwrap(),
        ai_api_key_account("anthropic").unwrap(),
        embedding_keychain_account(),
        GITHUB.to_owned(),
    ]
}

fn present() -> Vec<bool> {
    slots()
        .iter()
        .map(|key| {
            auth::read_secure_password(auth::credential_service(), key)
                .unwrap()
                .is_some()
        })
        .collect()
}

// 不让生产登录检查向 GitHub 验证夹具令牌。其余清空、保存、撤权和收集均走原生命令。
#[tauri::command]
fn get_github_auth_state() -> Value {
    if present()[4] {
        json!({"hasToken":true,"user":{"id":42,"login":"fixture","name":"隔离验收"}})
    } else {
        json!({"hasToken":false,"user":null})
    }
}

fn db_at(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap()
}

fn seed(db: &Path, settings: &Path, mode: &str) {
    let conn = db_at(db);
    conn.execute_batch("BEGIN;
        INSERT INTO github_accounts(id,login,token_ref,connection_status) VALUES('42','fixture','none','connected');
        INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at)
          SELECT '42:'||n, '42','fixture','tool'||n,'fixture/tool'||n,'https://example.invalid/'||n,'2026-01-01'
          FROM (SELECT 1 n UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4);
        INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,spend_authorized_until)
          VALUES('old','42','repo_card','repository','42:1','queued','2999-01-01');
        INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,input_tokens,output_tokens,reserved_at,settled_at)
          VALUES('paid','search','succeeded',10000,700,300,CURRENT_TIMESTAMP,CURRENT_TIMESTAMP);
        COMMIT;").unwrap();
    let control = jobs::queue_control_path(db);
    jobs::set_daily_budget(&control, 100000).unwrap();
    jobs::set_on_demand_budget(&control, 20000).unwrap();
    if matches!(mode, "unknown" | "review" | "disconnect") {
        conn.execute_batch("BEGIN; INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,reserved_at,sent_at)
            VALUES('timeout','solve-rerank','sent',10000,'2025-01-01','2025-01-01'); COMMIT;").unwrap();
    }
    if mode == "review" {
        conn.execute_batch("BEGIN;
            UPDATE ai_spend_requests SET reserved_at='2025-01-01T01:00:00.000Z',sent_at='2025-01-01T01:00:00.000Z' WHERE request_id='timeout';
            INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,spend_scope,input_tokens,started_at,finished_at)
            VALUES('failed','42','repo_card','repository','42:2','failed','background',12000,'2025-01-01T01:00:00.000Z','2025-01-01T01:00:01.000Z');
            INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
            VALUES('estimate','42','summarize','succeeded','spend-estimate:v1:failed',json_object('owner','failed','tokens',12000,'known',0));
            COMMIT;").unwrap();
    }
    drop(conn);
    if mode == "restore" {
        backup::create_backup(
            db,
            &db.parent().unwrap().join("backups"),
            backup::BackupKind::Manual,
        )
        .unwrap();
    }
    for account in slots() {
        auth::save_secure_password(auth::credential_service(), &account, "fixture-clear").unwrap();
    }
    assert_eq!(present(), [true; 5]);
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(settings,r#"{"theme":{"mode":"dark"},"general":{"showWelcomeOnStartup":false},"sync":{"enableAutoSync":false}}"#).unwrap();
}

fn inspect(db: &Path) -> Value {
    let c = db_at(db);
    assert_eq!(
        c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert!(!c
        .prepare("PRAGMA foreign_key_check")
        .unwrap()
        .exists([])
        .unwrap());
    let schema = c
        .query_row("SELECT max(version) FROM schema_migrations", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap();
    assert_eq!(schema, "046");
    let number = |q| c.query_row(q, [], |r| r.get::<_, i64>(0)).unwrap();
    json!({"schema":schema,"integrity":"ok","foreignKeys":0,
        "repos":number("SELECT count(*) FROM repositories"),
        "connected":number("SELECT count(*) FROM github_accounts WHERE connection_status='connected'"),
        "tasks":number("SELECT count(*) FROM ai_jobs"),
        "requests":number("SELECT count(*) FROM ai_spend_requests"),
        "paid":number("SELECT coalesce(sum(input_tokens+output_tokens),0) FROM ai_spend_requests WHERE estimated=0"),
        "captures":number("SELECT count(*) FROM local_captures")})
}

fn verify(mode: &str, db: &Path, settings: &Path) -> Value {
    let slots = present();
    if mode == "disconnect" {
        let state = inspect(db);
        assert_eq!(slots, [false, true, true, true, false]);
        assert_eq!(state["connected"], 0);
        assert_eq!(state["repos"], 4);
        assert!(settings.is_file());
        assert_eq!(
            spend_guard::ledger::snapshot(db).unwrap().on_demand_pending,
            10000
        );
        return json!({"library":state,"credentials":slots,"pending":10000});
    }
    if mode == "review" {
        assert!(backup::list_backups(&db.with_file_name("backups")).is_empty());
    }
    if matches!(mode, "restore" | "unknown") {
        let state = inspect(db);
        assert_eq!(slots, [true; 5]);
        let saved: Value = serde_json::from_slice(&fs::read(settings).unwrap()).unwrap();
        assert_eq!(saved["theme"]["mode"], "dark");
        assert_eq!(state["repos"], 4);
        assert_eq!(state["connected"], 1);
        assert_eq!(state["paid"], 1000);
        assert_eq!(state["tasks"], 1);
        let pending = db.with_file_name(backup::PENDING_RESTORE_FILE).is_file();
        assert_eq!(pending, mode == "restore");
        let spend = spend_guard::ledger::snapshot(db).unwrap();
        assert_eq!(spend.on_demand_pending, if pending { 0 } else { 10000 });
        assert_eq!(spend.on_demand_limit, if pending { 20000 } else { 0 });
        if !pending {
            assert!(spend.pause_all_paid_ai);
        }
        return json!({"library":state,"credentials":slots,"theme":"dark","pendingRestore":pending,
            "pending":spend.on_demand_pending,"limit":spend.on_demand_limit});
    }
    if matches!(mode, "guest" | "again") {
        let state = inspect(db);
        assert_eq!(state["captures"], 1);
        assert_eq!(state["requests"], 0);
        assert_eq!(state["tasks"], 0);
        assert_eq!(state["repos"], 0);
        assert_eq!(slots, [false; 5]);
        let ctl = jobs::read_control(&jobs::queue_control_path(db));
        assert_eq!(
            (ctl.daily_budget_tokens, ctl.on_demand_daily_budget_tokens),
            (0, 0)
        );
        assert!(ctl.full_scan.is_none());
        return json!({"library":state,"credentials":slots,"budgets":[0,0]});
    }
    assert!(!db.exists());
    assert!(jobs::claim_for_worker(db, &[]).is_err());
    assert!(!db.exists());
    if mode == "interrupt" {
        assert!(matches!(PROCESS.status(), Status::Pending { .. }));
        assert_eq!(slots, [false, false, false, false, true]);
        assert!(settings.is_dir());
        fs::remove_dir(settings).unwrap();
    } else {
        assert_eq!(PROCESS.status(), Status::Complete);
        assert_eq!(slots, [false; 5]);
        assert!(!settings.exists());
    }
    json!({"database":false,"credentials":slots,"status":PROCESS.status(),"lateClaim":"rejected"})
}

#[cfg(target_os = "macos")]
fn cycle(app: tauri::AppHandle) {
    let w = app.get_webview_window("main").unwrap();
    let original = w.ns_window().unwrap();
    let wait = |visible| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while w.is_visible().unwrap() != visible {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    w.close().unwrap();
    wait(false);
    desktop_lifecycle::reopen(&app);
    wait(true);
    assert_eq!(original, w.ns_window().unwrap());
    assert_eq!(PROCESS.status(), Status::Complete);
    assert!(AppStorage::from_app_handle(&app).is_err());
    w.eval("location.reload()").unwrap();
}

pub(super) fn run() {
    let home = PathBuf::from(std::env::var_os("FSL_SYNC_TEST_HOME").unwrap());
    assert_eq!(std::env::var_os("HOME").as_deref(), Some(home.as_os_str()));
    assert!(home.join(".sync-test").is_file());
    let mode = std::env::var("FSL_CLEAR_PROBE").unwrap();
    assert!(matches!(
        mode.as_str(),
        "restore"
            | "unknown"
            | "review"
            | "disconnect"
            | "clear"
            | "interrupt"
            | "resume"
            | "guest"
            | "again"
    ));
    let context = tauri::generate_context!("examples/clear_flow/tauri.conf.json");
    let id = "com.foxwork.fsl.sync-acl.dev";
    assert_eq!(context.config().identifier, id);
    tauri::Builder::default()
        .on_window_event(desktop_lifecycle::window_event)
        .invoke_handler(tauri::generate_handler![
            get_github_auth_state,
            commands::system::get_backend_status,
            commands::system::get_health_summary,
            commands::system::get_app_identity,
            commands::library::get_today_view,
            commands::settings::get_app_settings,
            commands::settings::save_app_settings,
            commands::settings::clear_local_database,
            commands::settings::clear_app_settings,
            commands::accounts::save_github_token,
            commands::accounts::clear_github_token,
            commands::credentials::save_ai_api_key,
            commands::credentials::has_ai_api_key,
            commands::credentials::clear_ai_api_key,
            commands::credentials::clear_embedding_api_key,
            commands::backup::get_backup_status,
            commands::backup::list_backups,
            commands::backup::request_restore_backup,
            commands::jobs::list_ai_jobs,
            commands::jobs::get_ai_automation,
            commands::spend::get_ai_spend_snapshot,
            commands::spend::review_ai_estimates,
            commands::sync::sync_github_stars,
            commands::inbox::commit_capture_batch,
            commands::inbox::list_inbox,
            item_commands::retry_item_step,
            local_captures::save_local_capture,
            local_captures::preview_local_capture,
            local_captures::list_local_captures
        ])
        .on_page_load(|_, payload| println!("WEBVIEW|{:?}", payload.event()))
        .setup(move |app| {
            println!("START|{mode}");
            crate::enforce_dev_data_isolation(app.handle())?;
            let db = AppStorage::database_path_from_app_handle(app.handle())?;
            let settings = commands::settings::app_settings_path(app.handle())?;
            assert!(
                db.starts_with(&home)
                    && db.parent().unwrap().ends_with(id)
                    && settings.starts_with(&home)
            );
            AppStorage::claim_process(app.handle())?;
            let pending = PROCESS.resume(&db)?;
            assert_eq!(pending, mode == "resume");
            if pending {
                assert!(!db.exists());
                auth::save_secure_password(auth::credential_service(), GITHUB, "fixture-clear")?;
            } else {
                assert!(commands::backup::apply_pending_restore_at_startup(
                    app.handle()
                )?);
                if mode == "guest" {
                    assert!(!db.exists() && !settings.exists());
                }
                AppStorage::activate_process(app.handle())?;
                if !matches!(mode.as_str(), "guest" | "again") {
                    seed(&db, &settings, &mode);
                }
                spend_guard::ledger::recover(&db)?;
                if mode == "unknown" {
                    spend_guard::ledger::recover(&db)?;
                }
                if mode == "guest" {
                    let state = inspect(&db);
                    for key in ["captures", "tasks", "requests", "repos", "connected"] {
                        assert_eq!(state[key], 0);
                    }
                    println!("EMPTY|{state}");
                }
                let storage = AppStorage::from_app_handle(app.handle())?;
                spend_guard::install(&storage)?;
            }
            println!("STORE|{:?}", PROCESS.status());
            app.listen_any("fixture-step", |event| println!("STEP|{}", event.payload()));
            let fault = settings.clone();
            if mode == "interrupt" {
                app.listen_any("fixture-occupy-settings", move |_| {
                    fs::remove_file(&fault).unwrap();
                    fs::create_dir(&fault).unwrap();
                });
            }
            let script = format!("window.clearMode={mode:?};\n{}", include_str!("probe.js"));
            let handle = app.handle().clone();
            #[cfg(target_os = "macos")]
            app.listen_any("fixture-cycle", move |_| {
                let handle = handle.clone();
                std::thread::spawn(move || cycle(handle));
            });
            let exit = app.handle().clone();
            app.listen_any("fixture-clear-result", move |event| {
                let ui: Value = serde_json::from_str(event.payload()).unwrap();
                if ui["passed"] != true {
                    eprintln!("CLEAR_FAILURE|{ui}");
                    std::process::exit(2);
                }
                let checked = verify(&mode, &db, &settings);
                let evidence =
                    json!({"pid":std::process::id(),"mode":mode,"checked":checked,"ui":ui});
                fs::write(
                    home.join(format!("{mode}.json")),
                    serde_json::to_vec(&evidence).unwrap(),
                )
                .unwrap();
                println!("CLEAR|{evidence}");
                exit.exit(0);
            });
            tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("Fox Stars Lab · 清空隔离验收")
            .incognito(true)
            .inner_size(900., 680.)
            .initialization_script(script)
            .build()?;
            Ok(())
        })
        .build(context)
        .expect("隔离清空宿主构建失败")
        .run(desktop_lifecycle::run_event);
}
