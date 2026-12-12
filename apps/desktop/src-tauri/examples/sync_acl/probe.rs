use super::*;
use serde_json::{json, Value};
use std::sync::atomic::AtomicUsize;
use tauri::Listener;

const BLOCKED: &str = "同步隔离测试：凭据入口已关闭";
const ID: &str = "com.foxwork.fsl.sync-acl.dev";
static HITS: AtomicUsize = AtomicUsize::new(0);

// 注册但不授权，唯一可观测副作用为进程内计数。不能以 unknown command 充当拒绝。
#[tauri::command]
fn arch_sync_forbidden_probe() {
    HITS.fetch_add(1, Ordering::SeqCst);
}

fn passed(result: &Value, status: &str, hits: usize) -> bool {
    let denied = result["denied"].as_str().unwrap_or_default();
    let invalid = result["invalid"].as_str().unwrap_or_default();
    result["ready"] == get_backend_status().backend
        && result["current"] == BLOCKED
        && result["legacy"] == BLOCKED
        && denied.contains("arch_sync_forbidden_probe")
        && denied.contains("not allowed")
        && invalid.contains("requestId")
        && invalid.contains("invalid")
        && result["stages"] == json!(["queue", "auth", "error", "queue", "auth", "error"])
        && status == "disconnected"
        && hits == 0
}

fn observe(app: &tauri::App, path: std::path::PathBuf) {
    let report = app.handle().clone();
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
        let hits = HITS.load(Ordering::SeqCst);
        println!("ACL|result={result}|status={status}|probe_hits={hits}");
        report.exit(if passed(&result, &status, hits) { 0 } else { 2 });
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
        .invoke_handler(tauri::generate_handler![
            get_backend_status,
            sync_github_stars,
            arch_sync_forbidden_probe
        ])
        .setup(move |app| {
            let dir = app.path().app_data_dir()?;
            assert!(dir.starts_with(&home) && dir.ends_with(ID) && !dir.exists());
            let storage = AppStorage::from_app_handle(app.handle())?;
            let db = rusqlite::Connection::open(storage.database_path())?;
            db.execute(
                "INSERT INTO github_accounts(id,login,token_ref,connection_status)
                 VALUES('42','fixture','none','connected')",
                [],
            )?;
            observe(app, storage.database_path().to_owned());
            tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .incognito(true)
            .visible(false)
            .initialization_script(include_str!("probe.js"))
            .build()?;
            Ok(())
        })
        .build(context)
        .expect("无法启动隔离窗口");
    std::process::exit(app.run_return(|_, _| {}));
}
