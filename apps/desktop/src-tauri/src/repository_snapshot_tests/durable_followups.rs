//! 每个子进程打开同一临时库，在已提交的边界直接退出。父进程保留并最终清理整个目录。
use super::*;
use crate::{
    github::ReadmeDocument, readme_follow::FetchLimits, repository_snapshot, PostSyncFlow,
};

const PATH_KEY: &str = "FSL_TEST_FOLLOW_DB";
const POINT_KEY: &str = "FSL_TEST_FOLLOW_EXIT";
fn new_lab() -> Lab {
    let db = Lab::new();
    db.sql("UPDATE github_accounts SET updated_at='2030-01-01' WHERE id='1001'");
    db
}
fn doc(id: &str) -> ReadmeDocument {
    ReadmeDocument {
        repo_id: id.to_owned(),
        raw_markdown: "做海报，也能做封面".into(),
        content_hash: "fixed".into(),
        source_path: "README.md".into(),
        fetched_at: "2026-12-01T00:00:00Z".into(),
    }
}
fn run(
    storage: &AppStorage,
    rows: &[StarredRepository],
    stop: &str,
    fetch: crate::ReadmeFetcher<'_>,
) -> crate::StarSyncSummary {
    repository_snapshot::finish(
        storage,
        "1001".into(),
        "alice".into(),
        Some(2),
        rows,
        |_| {
            if stop == "commit" {
                std::process::exit(73)
            }
        },
        |ids, changed| {
            crate::run_post_sync_steps(
                &mut PostSyncFlow {
                    storage,
                    account_id: "1001",
                    on_scenarios_changed: changed,
                    emit: &|_| {},
                    fetch,
                    now: &std::time::Instant::now,
                    new_star_limits: FetchLimits::for_new_stars(),
                    limits: FetchLimits::for_sync(),
                },
                ids,
            )
        },
        |_| {},
    )
    .unwrap()
}
fn incoming() -> [StarredRepository; 2] {
    [repo(2, NAME), repo(9, "owner/new")]
}
#[test]
fn child() {
    let Some(path) = std::env::var_os(PATH_KEY) else {
        return;
    };
    let storage = AppStorage::for_test(path.into());
    let stop = std::env::var(POINT_KEY).unwrap();
    let s = run(&storage, &incoming(), &stop, &|id, _| Ok(Some(doc(id))));
    assert_eq!(s.created_count, 0);
}
fn process(db: &Lab, point: &str, code: i32) {
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "repository_snapshot_tests::durable_followups::child",
            "--nocapture",
        ])
        .env(PATH_KEY, db.0.database_path())
        .env(POINT_KEY, point)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(code), "退出位置 {point}");
}
fn counts(db: &Lab) -> (i64, i64, i64, i64) {
    db.conn()
        .query_row(
            "SELECT
      (SELECT count(*) FROM repositories WHERE id='1001:9' AND sync_status='active'),
      (SELECT count(*) FROM repo_readmes WHERE repo_id='1001:9'),
      (SELECT count(*) FROM ai_jobs WHERE target_id='1001:9' AND job_type='repo_card'),
      (SELECT count(*) FROM entity_scenarios WHERE entity_id='1001:9' AND scenario_id='scn-img')",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap()
}
#[test]
fn repeat_after_commit_exit_recovers_even_with_no_new_ids() {
    let db = new_lab();
    process(&db, "commit", 73);
    assert_eq!(counts(&db), (1, 0, 0, 0));
    process(&db, "sync", 0);
    assert_eq!(
        counts(&db),
        (1, 1, 1, 1),
        "重复同步不能只补 README 而漏掉排队和规则归类"
    );
}

use crate::durable_followups::store::{progress, Step, Work};
fn work(db: &Lab, id: &str) -> Work {
    progress(&db.conn(), "1001", id).unwrap().unwrap()
}
#[test]
fn snapshot_records_batch_steps_or_nothing() {
    let db = new_lab();
    db.sql("CREATE TRIGGER skip_todo BEFORE INSERT ON jobs WHEN NEW.idempotency_key GLOB 'stars-follow:v1:*'
       BEGIN SELECT RAISE(IGNORE); END;");
    assert!(apply(&db.0, &incoming()).is_err());
    assert_eq!(counts(&db), (0, 0, 0, 0));
    assert_eq!(
        db.conn()
            .query_row("SELECT count(*) FROM jobs", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    db.sql("DROP TRIGGER skip_todo");
    db.step(&incoming());
    assert!(progress(&db.conn(), "1001", OLD).unwrap().is_none());
    let w = work(&db, NEW);
    assert_eq!(w.readme, Step::Pending);
    assert_eq!(w.classify, Step::Pending);
    assert_eq!(w.queue, Step::Pending);
    let batch: String = db
        .conn()
        .query_row(
            "SELECT json_extract(payload_json,'$.batch') FROM jobs
        WHERE idempotency_key='stars-batch:v1:1001'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(w.batch, batch);
    db.step(&incoming());
    assert_eq!(w, work(&db, NEW));
    db.step(&[repo(2, NAME)]);
    let skipped = work(&db, NEW);
    assert!(matches!(skipped.queue, Step::Skipped(_)));
    assert!(!skipped.readme.pending() && !skipped.classify.pending());
}
