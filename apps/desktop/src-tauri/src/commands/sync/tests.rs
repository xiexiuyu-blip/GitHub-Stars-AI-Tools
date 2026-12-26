use super::*;
use crate::events::StarSyncCommit;
use std::collections::{HashMap, HashSet};

#[test]
fn sync_commit_preserves_progress_and_identifies_the_account_even_without_new_stars() {
    let mut event = TaskProgressEvent::succeeded("sync-stars", "sync", 4, 4, "完成");
    assert!(serde_json::to_value(&event)
        .unwrap()
        .get("syncCommit")
        .is_none());
    event.sync_commit = Some(StarSyncCommit {
        request_id: 7,
        account_id: "42".to_owned(),
        created_count: 0,
    });
    let value = serde_json::to_value(&event).unwrap();
    assert_eq!(value["taskId"], "sync-stars");
    assert_eq!(value["status"], "succeeded");
    assert_eq!(
        value["syncCommit"],
        serde_json::json!({
            "requestId": 7, "accountId": "42", "createdCount": 0
        })
    );
}

#[test]
fn sync_scenario_event_and_command_fallback_use_the_desktop_contract() {
    let commit = StarSyncCommit {
        request_id: 8,
        account_id: "42".to_owned(),
        created_count: 1,
    };
    assert_eq!(SYNC_SCENARIOS_CHANGED_EVENT, "sync-scenarios-changed");
    assert_eq!(
        serde_json::to_value(&commit).unwrap(),
        serde_json::json!({"requestId": 8, "accountId": "42", "createdCount": 1})
    );
    for changed in [false, true] {
        let result = StarSyncSummary {
            account_id: commit.account_id.clone(),
            account_login: "fixture".to_owned(),
            scenarios_changed: changed,
            active_count: 5,
            created_count: commit.created_count,
            updated_count: 4,
            removed_count: 0,
            scanned_count: 5,
        };
        let value = serde_json::to_value(result).unwrap();
        assert_eq!(value["accountId"], "42");
        assert_eq!(value["scenariosChanged"], changed);
    }
}

#[test]
fn the_sync_message_does_not_claim_how_many_were_updated() {
    // `updated_count` 是已有收藏的全部个数，不是信息变了的个数：这一句里不能出现「更新」
    let message = sync_complete_message(497, 14, 2);
    assert_eq!(
        message,
        "同步完成：你现在共收藏 497 个，新增 14 个，有 2 个是你在 GitHub 上取消收藏的（已从资料库隐藏）。"
    );
    assert!(!message.contains("更新"), "{message}");
}

fn sync_states(values: &[(&str, &str)]) -> HashMap<String, String> {
    values
        .iter()
        .map(|(id, status)| ((*id).to_owned(), (*status).to_owned()))
        .collect()
}

#[test]
fn authoritative_star_scan_reads_until_short_page() {
    let pages = [vec!["account:1", "account:2"], vec!["account:3"]];
    let mut requested_pages = Vec::new();

    let repositories = collect_authoritative_star_pages(2, |page| {
        requested_pages.push(page);
        Ok(pages[(page - 1) as usize].clone())
    })
    .expect("完整扫描应读取到末页");

    assert_eq!(requested_pages, vec![1, 2]);
    assert_eq!(repositories, vec!["account:1", "account:2", "account:3"]);
}

#[test]
fn authoritative_star_scan_requests_empty_page_after_exact_page_size() {
    let pages = [vec!["account:1", "account:2"], Vec::new()];
    let mut requested_pages = Vec::new();

    let repositories = collect_authoritative_star_pages(2, |page| {
        requested_pages.push(page);
        Ok(pages[(page - 1) as usize].clone())
    })
    .expect("满页后应继续确认末页");

    assert_eq!(requested_pages, vec![1, 2]);
    assert_eq!(repositories, vec!["account:1", "account:2"]);
}

#[test]
fn authoritative_star_scan_accepts_empty_remote_list() {
    let mut requested_pages = Vec::new();

    let repositories = collect_authoritative_star_pages::<String, _>(2, |page| {
        requested_pages.push(page);
        Ok(Vec::new())
    })
    .expect("空 Stars 列表应是有效完整结果");

    assert_eq!(requested_pages, vec![1]);
    assert!(repositories.is_empty());
}

#[test]
fn authoritative_star_scan_discards_partial_result_after_page_failure() {
    let result = collect_authoritative_star_pages(2, |page| match page {
        1 => Ok(vec!["account:1", "account:2"]),
        _ => Err("第二页请求失败".to_owned()),
    });

    assert_eq!(
        result.expect_err("分页失败不得返回可用于删除对账的集合"),
        "第二页请求失败"
    );
}

#[test]
fn authoritative_sync_computes_only_missing_active_repositories() {
    let existing_states = sync_states(&[
        ("account:1", "active"),
        ("account:2", "active"),
        ("account:3", "removed"),
    ]);
    let incoming_ids = HashSet::from(["account:1"]);
    let mut removed_ids =
        repository_snapshot::compute_removed_repository_ids(&existing_states, &incoming_ids);
    removed_ids.sort();

    assert_eq!(removed_ids, vec!["account:2".to_owned()]);
}

#[test]
fn e231_sync_snapshot_rechecks_connection_under_write_lock() {
    let mut stale = Vec::new();
    for how in ["normal", "disconnect", "reconnect", "switch", "restore"] {
        let path = crate::test_scratch::Scratch::database();
        let db = crate::v2_ops::ensure_ready(&path).unwrap();
        let s = AppStorage::for_test(path.to_path_buf());
        let user = |id| auth::GitHubUser {
            id,
            login: format!("acct{id}"),
            name: None,
            avatar_url: None,
            html_url: String::new(),
        };
        s.upsert_github_account(&user(1)).unwrap();
        db.execute_batch(
            "INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at)
            VALUES('1:1','1','fox','a','fox/a','https://github.com/fox/a','2026-01-01');",
        )
        .unwrap();
        let request = sync_handle(AppStorage::for_test(path.to_path_buf())).unwrap();
        let rows = collect_authoritative_star_pages(2, |page| {
            assert_eq!(page, 1);
            // 最后一页已经在途。写事务必须独立核实连接，不能只依赖分页前的检查。
            match how {
                "disconnect" => s.mark_github_accounts_disconnected().unwrap(),
                "reconnect" | "switch" => {
                    s.mark_github_accounts_disconnected().unwrap();
                    s.upsert_github_account(&user(if how == "switch" { 2 } else { 1 }))
                        .unwrap();
                }
                "restore" => {
                    let mut swap = crate::storage::LibrarySwitch::begin(&path, false).unwrap();
                    swap.installing().unwrap();
                    swap.restored();
                }
                _ => {}
            }
            Ok(Vec::new())
        })
        .unwrap();
        let mut stages = Vec::new();
        let result = repository_snapshot::finish(
            &request,
            "1".to_owned(),
            "acct1".to_owned(),
            Some(2),
            &rows,
            |progress| stages.push(progress.status),
            |_, _| {},
            |_| panic!("未发生场景变化"),
        );
        let active = db
            .query_row(
                "SELECT sync_status='active' FROM repositories WHERE id='1:1'",
                [],
                |r| r.get::<_, bool>(0),
            )
            .unwrap();
        println!("SYNC change={how} active={active} stages={stages:?}");
        if how == "normal" {
            assert!(!active);
            assert_eq!(result.unwrap().removed_count, 1);
            assert_eq!(stages, ["succeeded"]);
        } else if result.is_ok() || !active || !stages.is_empty() {
            stale.push(how);
        }
    }
    assert!(stale.is_empty(), "旧同步与成功进度仍然写回 {stale:?}");
}
