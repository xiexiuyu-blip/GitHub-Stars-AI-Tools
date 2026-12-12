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
    if stop != "commit" && stop != "sync" {
        crate::durable_followups::startup::recover(
            &storage,
            |account| {
                assert_eq!(account, "1001");
                Ok("synthetic".into())
            },
            |_, id, _| Ok(Some(doc(id))),
            &|id, phase| {
                if id == NEW && stop == format!("{phase:?}") {
                    std::process::exit(73)
                }
            },
        )
        .unwrap();
        return;
    }
    let s = run(&storage, &recovery::pair(), &stop, &|id, _| {
        Ok(Some(doc(id)))
    });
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
        .stdout(std::process::Stdio::null())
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

#[test]
fn four_process_exit_points_two_reopens_and_sync() {
    for (point, expected) in [
        ("commit", (1, 0, 0, 0)),
        ("Readme", (1, 1, 0, 0)),
        ("Queue", (1, 1, 1, 0)),
        ("Classify", (1, 1, 1, 1)),
    ] {
        let db = new_lab();
        process(&db, "commit", 73);
        if point != "commit" {
            process(&db, point, 73);
        }
        assert_eq!(counts(&db), expected, "{point}");
        if expected.1 > 0 {
            db.sql(
                "CREATE TRIGGER refuse_rewrite BEFORE INSERT ON repo_readmes
            WHEN NEW.repo_id='1001:9' BEGIN SELECT RAISE(ABORT,'must not rewrite'); END;",
            );
        }
        if expected.2 > 0 {
            db.sql("UPDATE ai_jobs SET status='succeeded' WHERE target_id='1001:9'");
        }
        process(&db, "resume", 0);
        assert_eq!(counts(&db), (1, 1, 1, 1), "{point}");
        let w = work(&db, NEW);
        assert_eq!(
            (&w.readme, &w.queue, &w.classify),
            (&Step::Done, &Step::Done, &Step::Done)
        );
        db.sql("UPDATE ai_jobs SET status='succeeded' WHERE target_id='1001:9';
            CREATE TRIGGER forbid_redo BEFORE UPDATE ON jobs WHEN OLD.idempotency_key GLOB 'stars-follow:v1:*'
            BEGIN SELECT RAISE(ABORT,'finished work'); END;");
        process(&db, "resume", 0);
        process(&db, "sync", 0);
        assert_eq!(counts(&db), (1, 1, 1, 1));
        assert_eq!(work(&db, NEW), w);
        recovery::complete(&db, recovery::OTHER);
    }
}

fn resume(db: &Lab, fetch: crate::ReadmeFetcher<'_>) {
    crate::durable_followups::startup::recover(
        &db.0,
        |_| Ok("stub".into()),
        |_, id, name| fetch(id, name),
        &|_, _| {},
    )
    .unwrap()
}

#[test]
fn paused_or_zero_budget_never_calls_model_even_during_older_full_scan() {
    use crate::jobs::{self, BudgetGate, ClaimCandidate, FullScanPeriod};
    let db = new_lab();
    db.step(&incoming());
    resume(&db, &|id, _| Ok(Some(doc(id))));
    let now = jobs::now_db_time();
    let period = FullScanPeriod {
        started_at: "2001-01-01T00:00:00.000Z".into(),
        finished_at: now.clone(),
    };
    let mut calls = 0;
    let mut attempt = |paused, unlimited, daily_budget_tokens| {
        let gate = BudgetGate {
            paused,
            unlimited,
            daily_budget_tokens,
            full_scan_periods: if unlimited {
                vec![period.clone()]
            } else {
                vec![]
            },
        };
        let types = [ClaimCandidate {
            job_type: "repo_card".into(),
            spends_tokens: true,
        }];
        if let Some(job) = jobs::claim_next(&mut db.conn(), &now, &types, &gate).unwrap() {
            assert_eq!(job.target_id, NEW);
            calls += 1;
        }
    };
    attempt(true, false, 100000);
    attempt(false, false, 0);
    attempt(false, true, 0);
    assert_eq!(calls, 0);
}

#[test]
fn switched_account_cannot_claim_prior_cards() {
    let db = new_lab();
    db.step(&incoming());
    resume(&db, &|id, _| Ok(Some(doc(id))));
    db.sql("UPDATE github_accounts SET updated_at='2031-01-01' WHERE id='2002'");
    let types = [crate::jobs::ClaimCandidate {
        job_type: "repo_card".into(),
        spends_tokens: true,
    }];
    let gate = crate::jobs::BudgetGate {
        paused: false,
        daily_budget_tokens: 100000,
        unlimited: false,
        full_scan_periods: vec![],
    };
    let claim = || {
        crate::jobs::claim_next(&mut db.conn(), &crate::jobs::now_db_time(), &types, &gate).unwrap()
    };
    assert!(claim().is_none());
    db.sql("UPDATE github_accounts SET updated_at='2032-01-01' WHERE id='1001'");
    let job = claim().unwrap();
    assert_eq!(job.target_id, NEW);
    assert_eq!(job.reserved, crate::jobs::CLAIM_RESERVE_TOKENS);
}
mod derived;
mod fairness;
mod item_progress;
mod recovery;
mod spending;
