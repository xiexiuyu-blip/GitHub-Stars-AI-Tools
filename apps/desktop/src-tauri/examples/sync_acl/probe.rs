use crate::{
    auth, commands, db, durable_followups, item_commands, local_captures, macos_notice,
    spend_contract, storage::AppStorage,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use tauri::{Listener, Manager};

const BLOCKED: &str = "同步隔离测试：凭据入口已关闭";
const ID: &str = "com.foxwork.fsl.sync-acl.dev";
static HITS: AtomicUsize = AtomicUsize::new(0);

// 注册但不授权，唯一可观测副作用为进程内计数。不能以 unknown command 充当拒绝。
#[tauri::command]
fn arch_sync_forbidden_probe() {
    HITS.fetch_add(1, Ordering::SeqCst);
}

// 只读取固定来源配置，原生隔离测试不联网。
fn notice_passed(result: &Value, version: &str) -> bool {
    let (status, key) = if std::env::consts::ARCH == "aarch64" {
        ("configured", Some("github-releases-v1"))
    } else {
        ("unsupported", None)
    };
    result["noticeConfig"]
        == json!({"status":status,"currentVersion":version,"architecture":std::env::consts::ARCH,"sourceKey":key,"release":null})
        && result.get("noticeCheck").is_none()
        && result["noticeSignals"] == json!(["started", "fallback", "v2.3.0"])
}

fn passed(result: &Value, status: &str, hits: usize, version: &str) -> bool {
    let denied = result["denied"].as_str().unwrap_or_default();
    let invalid = result["invalid"].as_str().unwrap_or_default();
    result["ready"] == "本地服务已就绪"
        && result["search"] == json!([1, ["42:9"], false, false])
        && result["searchProgress"]
            == json!([
                ["plan", "running"],
                ["vector", "running"],
                ["analyze", "running"],
                ["done", "succeeded"]
            ])
        && result["searchStream"]
            == json!([
                ["plan", "started"],
                ["vector", "started"],
                ["vector", "finished"],
                ["analyze", "started"],
                ["analyze", "finished"],
                ["done", "finished"]
            ])
        && result["library"] == json!([1, ["42:9"], []])
        && result["missingItem"] == "没有找到这个条目"
        && result["reading"] == json!([true, true, true])
        && result["clearReading"] == json!([true])
        && result["translate"] == json!([true, true])
        && result["publicSearch"] == json!([true, true, true, true])
        && result["discovery_marks"] == json!([true])
        && result["channels"] == json!([true])
        && result["localCheck"] == json!([true])
        && result["feedback"] == json!([true, true])
        && result["trial"] == json!([true, true, true, true])
        && result["inbox"] == json!([0, [], 0])
        && result["backup"]
            == json!([
                "manual",
                1,
                db::migrations::latest_migration().version,
                true
            ])
        && result["missingBackup"] == "找不到这份备份"
        && result["noRestore"] == "没有等待恢复的备份。"
        && notice_passed(result, version)
        && result["noticeInvalid"] == "更新检查参数无效。"
        && result["noticeExtra"] == "更新检查参数无效。"
        && result["localScopes"] == true
        && result["estimates"] == json!([null, 0, 0, true])
        && result["spendScope"] == json!([0, 50000, true, false, 50000, 0])
        && result["star"] == BLOCKED
        && result["reconcile"] == BLOCKED
        && result["current"] == BLOCKED
        && result["disconnected"] == "账号已变化，请重新连接并预览。"
        && result["legacy"] == BLOCKED
        && denied.contains("arch_sync_forbidden_probe")
        && denied.contains("not allowed")
        && invalid.contains("requestId")
        && invalid.contains("invalid")
        && result["stages"] == json!(["queue", "auth", "error", "queue", "auth", "error"])
        && result["pending"] == true
        && result["item"] == json!(["done", "budget", false])
        && result["stale"] == durable_followups::item::STALE
        && result["other"] == durable_followups::item::SWITCHED
        && result["badStep"]
            .as_str()
            .is_some_and(|s| s.contains("invalid") && s.contains("step"))
        && status == "disconnected"
        && result["spend"] == json!([9000, 36000, 1, "stopped"])
        && result["oldConfirm"] == spend_contract::STALE
        && result["replay"] == spend_contract::STALE
        && hits == 0
}

fn observe(app: &tauri::App, path: std::path::PathBuf) {
    let report = app.handle().clone();
    let version = app.package_info().version.to_string();
    // 凭据替身会使第一次同步断连。只给测试页面一次重新建立合成会话的机会，
    // 两次真实 IPC 都须独立经过排队、鉴权、失败三段，期间断连请求必须在排队前拒绝。
    let fixture = app.handle().clone();
    app.once("sync-probe-reconnect", move |_| {
        let storage = AppStorage::from_app_handle(&fixture).expect("应能打开隔离库");
        let db = rusqlite::Connection::open(storage.database_path()).expect("应能核对隔离账号");
        let status: String = db
            .query_row(
                "SELECT connection_status FROM github_accounts WHERE id='42'",
                [],
                |r| r.get(0),
            )
            .expect("应有测试账号");
        assert_eq!(status, "disconnected", "凭据被拒后不得保留旧连接");
        storage
            .upsert_github_account(&auth::GitHubUser {
                id: 42,
                login: "fixture".into(),
                name: None,
                avatar_url: None,
                html_url: "https://example.invalid/fixture".into(),
            })
            .expect("应能重连合成账号");
        tauri::Emitter::emit_to(&fixture, "main", "sync-probe-reconnected", ())
            .expect("应能通知隔离窗口");
    });
    app.listen_any("sync-probe-result", move |event| {
        let result: Value = serde_json::from_str(event.payload()).expect("窗口结果应为 JSON");
        let db = rusqlite::Connection::open(&path).expect("应能重开临时库");
        let status: String = db
            .query_row(
                "SELECT connection_status FROM github_accounts WHERE id='42'",
                [],
                |r| r.get(0),
            )
            .expect("应有测试账号");
        let queued:i64=db.query_row("SELECT count(*) FROM ai_jobs WHERE target_id='42:9' AND status='queued' AND spend_authorized_until IS NULL",[],|r|r.get(0)).expect("应能检查队列");
        let hits = HITS.load(Ordering::SeqCst);
        println!("ACL|result={result}|status={status}|probe_hits={hits}");
        // macOS 窗口循环可能以 0 结束，即使请求了非零退出码；不能把错误回执算作通过。
        if queued != 1 || !passed(&result, &status, hits, &version) {
            std::process::exit(2);
        }
        #[cfg(target_os="macos")]
        {
            let handle=report.clone();
            let path=path.clone();
            std::thread::spawn(move||{
                if let Err(error) = crate::lifecycle::cycles(&handle, &path) {
                    eprintln!("原生生命周期失败：{error}");
                    std::process::exit(2);
                }
                handle.exit(0);
            });
        }
        #[cfg(not(target_os="macos"))]
        report.exit(0);
    });
}

pub(super) fn start() {
    auth::block_secure_store_for_test(BLOCKED);
    let home =
        std::path::PathBuf::from(std::env::var_os("FSL_SYNC_TEST_HOME").expect("需要隔离目录"));
    assert_eq!(std::env::var_os("HOME").as_deref(), Some(home.as_os_str()));
    assert!(home.join(".sync-test").is_file());
    let context = tauri::generate_context!("examples/sync_acl/tauri.conf.json");
    assert_eq!(context.config().identifier, ID);
    let app = tauri::Builder::default()
        .on_window_event(crate::desktop_lifecycle::window_event)
        .invoke_handler(tauri::generate_handler![
            commands::system::get_backend_status,
            commands::search::search_repositories,
            commands::library::list_library_cards,
            commands::library::get_library_item,
            commands::inbox::list_inbox,
            commands::backup::create_backup_now,
            commands::backup::list_backups,
            commands::backup::request_restore_backup,
            commands::backup::restart_for_pending_restore,
            commands::library::get_library_detail,
            commands::library::save_trial_record,
            local_captures::get_local_capture_record,
            commands::solve::get_solve_feedback,
            commands::reading::open_reading,
            commands::reading::load_reading_image,
            commands::reading::star_reading_project,
            commands::reading::clear_reading_cache,
            commands::reading::read_segments,
            commands::reading::cancel_reading,
            commands::public_search::discover_intent,
            commands::public_search::search_public_projects,
            commands::public_search::verify_public_projects,
            commands::public_search::cancel_discovery,
            commands::public_search::list_discovery_marks,
            commands::discovery_channels::discovery_channels,
            commands::local_api::check_local_search,
            commands::jobs::get_ai_automation,
            commands::spend::get_ai_spend_snapshot,
            commands::spend::set_ai_on_demand_budget,
            commands::spend::set_all_paid_ai_paused,
            commands::spend::review_ai_estimates,
            commands::jobs::start_full_scan,
            commands::jobs::stop_full_scan,
            macos_notice::macos_update_notice,
            commands::capture_inbox::star_inbox_repository,
            commands::capture_inbox::reconcile_inbox_repository,
            commands::local_api::get_local_api_search_token,
            commands::local_api::rotate_local_api_search_token,
            commands::local_api::get_local_api_capture_token,
            commands::local_api::rotate_local_api_capture_token,
            commands::sync::sync_github_stars,
            item_commands::get_item_progress,
            item_commands::retry_item_step,
            arch_sync_forbidden_probe
        ])
        .setup(move |app| {
            let dir = app.path().app_data_dir()?;
            assert!(dir.starts_with(&home) && dir.ends_with(ID) && !dir.exists());
            AppStorage::claim_process(app.handle())?;
            AppStorage::activate_process(app.handle())?;
            let storage = AppStorage::from_app_handle(app.handle())?;
            let db = rusqlite::Connection::open(storage.database_path())?;
            db.execute(
                "INSERT INTO github_accounts(id,login,token_ref,connection_status)
                 VALUES('42','fixture','none','connected')",
                [],
            )?;
            db.execute("INSERT INTO local_captures VALUES('wire-local','fixture','demo','','','其他','',0,1)",[])?;
            let settings=commands::settings::app_settings_path(app.handle())?;
            assert!(settings.starts_with(&home));
            std::fs::create_dir_all(settings.parent().expect("隔离设置目录"))?;
            std::fs::write(settings, r#"{"ai":{"provider":"openai","model":"fixture"}}"#)?;
            // 单步补排与全量确认共用一个仓库，既核对队列，也核对一张卡的预估。
            db.execute("INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at)
                VALUES('42:9','42','fixture','demo','fixture/demo','https://example.invalid/demo','2026-01-01')",[])?;
            let tx=db.unchecked_transaction()?;
            durable_followups::store::record(&tx,"42",&["42:9".to_owned()],&[],1)?;
            tx.commit()?;
            observe(app, storage.database_path().to_owned());
            let handle=app.handle().clone();
            app.once("sync-notice-ready",move |_|macos_notice::probe_progress(handle));
            tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .incognito(true)
            .title("Fox Stars Lab · 隔离窗口验收")
            .visible(false)
            .initialization_script(include_str!("probe.js"))
            .build()?;
            Ok(())
        })
        .build(context)
        .expect("无法启动隔离窗口");
    std::process::exit(app.run_return(crate::desktop_lifecycle::run_event));
}
