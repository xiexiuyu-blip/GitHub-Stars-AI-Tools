// 同一份样本交给 TypeScript 和浏览器。只比较协议字段，消息文案由测试指定。
use crate::commands::sync::{sync_github_stars, StarSyncSummary};
use crate::events::{
    StarSyncCommit, TaskProgressEvent, SYNC_SCENARIOS_CHANGED_EVENT, TASK_PROGRESS_EVENT,
};
use serde_json::{json, Value};

#[test]
fn sync_contract_desktop_wire() {
    fn signature<F: std::future::Future<Output = Result<StarSyncSummary, String>>>(
        _: fn(tauri::AppHandle, Option<u32>) -> F,
    ) {
    }
    signature(sync_github_stars);
    let wire: Value =
        serde_json::from_str(include_str!("../../../../tools/dev-ui/sync-wire.json")).unwrap();
    let mut event = TaskProgressEvent::succeeded("sync-stars", "sync", 5, 5, "完成");
    assert_eq!(TASK_PROGRESS_EVENT, wire["progressEvent"]);
    assert_eq!(SYNC_SCENARIOS_CHANGED_EVENT, wire["scenarioEvent"]);
    let mut legacy = wire["progress"].clone();
    legacy.as_object_mut().unwrap().remove("syncCommit");
    assert_eq!(json!(event), legacy);

    let summary = StarSyncSummary {
        account_id: "1".into(),
        scenarios_changed: true,
        account_login: "fixture-user".into(),
        active_count: 5,
        created_count: 1,
        updated_count: 4,
        removed_count: 0,
        scanned_count: 5,
    };
    event.sync_commit = Some(StarSyncCommit {
        request_id: 1,
        account_id: summary.account_id.clone(),
        created_count: summary.created_count,
    });
    assert_eq!(json!(event), wire["progress"]);
    assert_eq!(json!(summary), wire["summary"]);
}
