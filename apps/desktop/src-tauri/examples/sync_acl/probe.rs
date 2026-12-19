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

// 配置来自构建环境；隔离窗口进程无这两个环境变量，且始终禁止外网。
fn notice_passed(result: &Value, version: &str) -> bool {
    let origin = option_env!("FSL_MACOS_NOTICE_ORIGIN").filter(|v| !v.is_empty());
    let endpoint = option_env!("FSL_MACOS_NOTICE_URL").filter(|v| !v.is_empty());
    let (status, key) = match (origin, endpoint) {
        (None, None) => ("unconfigured", None),
        (Some(_), Some(_)) => {
            let Some(key) = result["noticeConfig"]["sourceKey"].as_str() else {
                return false;
            };
            if key.is_empty() || key.contains('/') {
                return false;
            }
            ("configured", Some(key))
        }
        _ => return false,
    };
    let expected = json!({"status":status,"currentVersion":version,
        "architecture":std::env::consts::ARCH,"sourceKey":key,"release":null});
    result["noticeConfig"] == expected
        && if key.is_some() {
            result.get("noticeCheck").is_none()
        } else {
            result["noticeCheck"] == expected
        }
}

fn passed(result: &Value, status: &str, hits: usize, version: &str) -> bool {
    let denied = result["denied"].as_str().unwrap_or_default();
    let invalid = result["invalid"].as_str().unwrap_or_default();
    result["ready"] == get_backend_status().backend
        && notice_passed(result, version)
        && result["noticeInvalid"] == "更新检查参数无效。"
        && result["noticeExtra"] == "更新检查参数无效。"
        && result["localScopes"] == true
        && result["star"] == BLOCKED
        && result["reconcile"] == BLOCKED
        && result["current"] == BLOCKED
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
        assert_eq!(queued,1);
        let hits = HITS.load(Ordering::SeqCst);
        println!("ACL|result={result}|status={status}|probe_hits={hits}");
        // macOS 窗口循环可能以 0 结束，即使请求了非零退出码；不能把错误回执算作通过。
        if !passed(&result, &status, hits, &version) {
            std::process::exit(2);
        }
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
        .invoke_handler(tauri::generate_handler![
            get_backend_status, get_ai_automation, start_full_scan, stop_full_scan,
            macos_notice::macos_update_notice,
            commands::capture_inbox::star_inbox_repository,
            commands::capture_inbox::reconcile_inbox_repository,
            get_local_api_search_token,rotate_local_api_search_token,
            get_local_api_capture_token,rotate_local_api_capture_token,
            sync_github_stars,
            item_commands::get_item_progress,
            item_commands::retry_item_step,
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
            let settings=app_settings_path(app.handle())?;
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
