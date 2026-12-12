//! 用工作线程实际的后处理和临时 SQLite，只替换 GitHub 响应与事件出口。
use super::*;
use crate::{
    github::ReadmeDocument, readme_follow::FetchLimits, repository_snapshot, PostSyncFlow,
};
use std::{cell::RefCell, sync::Mutex};

#[test]
fn failed_write_cannot_publish_or_run_followups() {
    for fault in [
        "BEFORE UPDATE OF sync_status ON repositories WHEN NEW.sync_status='removed'",
        "BEFORE INSERT ON annotations WHEN NEW.repo_id='1001:9'",
        "BEFORE INSERT ON repositories WHEN NEW.id='1001:9'",
    ] {
        let db = Lab::new();
        db.sql(&format!(
            "CREATE TRIGGER abort_snapshot {fault}
            BEGIN SELECT RAISE(ABORT,'synthetic-failure'); END"
        ));
        let failed = repository_snapshot::finish(
            &db.0,
            "1001".into(),
            "alice".into(),
            Some(8),
            &[repo(9, NAME)],
            |_| panic!("提交失败不能报成功"),
            |_, _| panic!("不能后处理"),
            |_| panic!("不能通知归类"),
        );
        assert!(failed.err().unwrap().contains("synthetic-failure"));
        db.check(&[(OLD, NAME)]);
        assert_eq!(db.0.list_repository_sync_states("1001").unwrap().len(), 1);
        db.sql("DROP TRIGGER abort_snapshot");
        assert_eq!(db.step(&[repo(9, NAME)]), (vec![NEW.into()], 0, 1, 1));
        db.check(&[(NEW, NAME)]);
    }
}

#[test]
fn committed_ids_drive_real_readme_queue_and_classification() {
    for request in [Some(7), None] {
        let db = Lab::new();
        db.sql("UPDATE github_accounts SET updated_at='2026-01-01' WHERE id='1001'");
        let seen = RefCell::new(Vec::new());
        let fetches = Mutex::new(Vec::new());
        // 非平台类场景要求 README 命中两个不同的关键词。
        let fetch = |id: &str, name: &str| {
            fetches
                .lock()
                .unwrap()
                .push((id.to_owned(), name.to_owned()));
            Ok(Some(ReadmeDocument {
                repo_id: id.into(),
                raw_markdown: "做海报，也能做封面".into(),
                content_hash: "new".into(),
                source_path: "README.md".into(),
                fetched_at: "2026-12-12T00:00:00Z".into(),
            }))
        };
        let summary = repository_snapshot::finish(
            &db.0,
            "1001".into(),
            "alice".into(),
            request,
            &[repo(9, NAME), repo(9, NAME)],
            |event| {
                // 在另一个连接中确认事件发出时快照已经可见。
                db.check(&[(NEW, NAME)]);
                assert_eq!((event.stage, event.current, event.total), ("done", 1, 1));
                assert_eq!(
                    event
                        .sync_commit
                        .map(|c| (c.request_id, c.account_id, c.created_count)),
                    request.map(|id| (id, "1001".to_owned(), 1))
                );
                seen.borrow_mut().push("done");
            },
            |ids, changed| {
                assert_eq!(ids, [NEW]);
                seen.borrow_mut().push("follow");
                crate::run_post_sync_steps(
                    &mut PostSyncFlow {
                        on_scenarios_changed: changed,
                        storage: &db.0,
                        account_id: "1001",
                        emit: &|_| {},
                        fetch: &fetch,
                        now: &std::time::Instant::now,
                        new_star_limits: FetchLimits::for_new_stars(),
                        limits: FetchLimits::for_sync(),
                    },
                    ids,
                );
            },
            |commit| {
                assert_eq!(Some(commit.request_id), request);
                assert_eq!((&*commit.account_id, commit.created_count), ("1001", 1));
                let current = library_view::get_library_detail(db.0.database_path(), NEW).unwrap();
                assert!(current.item.scenario_ids.iter().any(|id| id == "scn-img"));
                seen.borrow_mut().push("scenarios");
            },
        )
        .unwrap();
        let expected = if request.is_some() {
            vec!["done", "follow", "scenarios"]
        } else {
            vec!["done", "follow"]
        };
        assert_eq!(seen.into_inner(), expected);
        assert_eq!(fetches.into_inner().unwrap(), [(NEW.into(), NAME.into())]);
        assert!(summary.scenarios_changed);
        assert_eq!(
            (
                summary.created_count,
                summary.updated_count,
                summary.removed_count,
                summary.active_count,
                summary.scanned_count
            ),
            (1, 0, 1, 1, 1)
        );
        let c = db.conn();
        let count: i64 = c
            .query_row("SELECT count(*) FROM ai_jobs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
        let valid: bool = c.query_row(
            "SELECT target_id='1001:9' AND account_id='1001'
            AND job_type='repo_card' AND status='queued' AND spend_authorized_until IS NULL FROM ai_jobs",
            [], |r|r.get(0),
        ).unwrap();
        assert!(valid);
        for (id, excerpt) in [(OLD, "README-only-2"), (NEW, "做海报，也能做封面")] {
            let detail = library_view::get_library_detail(db.0.database_path(), id).unwrap();
            assert_eq!(detail.readme_excerpt.as_deref(), Some(excerpt));
        }
    }
}

#[test]
fn commit_error_or_missing_annotation_cannot_publish_a_snapshot() {
    for trigger in [
        "CREATE TRIGGER dropped_annotation BEFORE INSERT ON annotations
            WHEN NEW.repo_id='1001:9' BEGIN SELECT RAISE(IGNORE); END;",
        "CREATE TABLE delayed_failure(id TEXT REFERENCES repositories(id) DEFERRABLE INITIALLY DEFERRED);
         CREATE TRIGGER deferred_error AFTER INSERT ON repositories
            BEGIN INSERT INTO delayed_failure VALUES ('missing-id'); END;",
    ] {
        let db=Lab::new();
        db.sql(trigger);
        let result=repository_snapshot::finish(&db.0,"1001".into(),"alice".into(),None,
            &[repo(9,NAME)], |_|panic!("没有完成提交"),|_,_| panic!("不能后处理"), |_|panic!("不能通知"));
        assert!(result.is_err());
        db.check(&[(OLD,NAME)]);
    }
}
