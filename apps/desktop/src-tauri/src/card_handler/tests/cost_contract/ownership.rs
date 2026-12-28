//! OWNER-COST-00/01。确认前已按日额度认领的任务保持原归属，不把旧用量转入新批次。
use super::*;

fn setup(budget: u64) -> TempDb {
    let db = TempDb::new("cross-confirm");
    let c = db.open();
    for id in ["acct:91", "acct:92"] {
        insert_repo(&c, id, "active");
    }
    for n in 0..50 {
        c.execute("INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,input_tokens) VALUES(?1,'acct','repo_card','repository',?1,'succeeded',2000)",[format!("s{n}")]).unwrap();
    }
    jobs::set_daily_budget(&jobs::queue_control_path(db.path()), budget).unwrap();
    enqueue_new_stars(db.path(), &["acct:91".into()]).unwrap();
    db
}
fn confirm(db: &TempDb) -> String {
    let p = launch(db);
    assert_eq!(
        (p.count, p.estimate_tokens, p.stop_tokens),
        (2, 4000, 16000)
    );
    jobs::read_control(&jobs::queue_control_path(db.path()))
        .full_scan
        .unwrap()
        .started_at
}
fn check(db: &TempDb, start: &str, daily: i64, batch: i64) {
    let c = db.open();
    let now = jobs::now_db_time();
    let ctl = jobs::read_control(&jobs::queue_control_path(db.path()));
    let day = jobs::daily_tokens_used(&c, &ctl, &now).unwrap();
    let scan = authorization::scan_tokens(&c, start).unwrap();
    assert_eq!((day, scan), (daily, batch));
    assert_eq!(
        jobs::tokens_used_in_last_day(db.path(), &now).unwrap(),
        daily + batch
    );
}
fn settle(db: &TempDb, job: &JobRecord, amount: u64) -> bool {
    settle_at(db, job, amount, &jobs::now_db_time())
}
fn settle_at(db: &TempDb, job: &JobRecord, amount: u64, at: &str) -> bool {
    jobs::finish_job(
        db.path(),
        job,
        at,
        Ok(JobSuccess {
            estimated_tokens: 0,
            input_tokens: amount - 300,
            output_tokens: 300,
            provider: "fake".into(),
            model: "fake".into(),
            prompt_version: "p".into(),
            input_hash: "h".into(),
            skipped: false,
        }),
        0.0,
    )
    .unwrap()
}
fn retry(db: &TempDb, job: &JobRecord, extra: i64, spent: u64) -> Result<i64, String> {
    jobs::reserve_card_retry(
        db.path(),
        &job.id,
        job.attempts,
        job.reserved,
        extra,
        spent,
        12000,
    )
}

#[test]
fn owner_cost_00_confirm_then_claim() {
    let db = setup(0);
    let start = confirm(&db);
    let a = claim(&db).unwrap();
    assert_eq!(a.reserved, 12000);
    assert_eq!(
        cell_i64(
            &db.open(),
            "SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'spend-member:v1:*'"
        ),
        2
    );
    assert!(authorization::in_batch(&db.open(), &a.id, &start).unwrap());
    check(&db, &start, 0, 12000);
    assert!(claim(&db).is_none());
    authorization::before_request(db.path(), &a).unwrap();
    assert!(retry(&db, &a, 0, 4001).is_err());
    assert_eq!(retry(&db, &a, 0, 4000).unwrap(), 4000);
    assert!(retry(&db, &a, 4000, 4001).is_err());
    check(&db, &start, 0, 16000);
    assert!(settle(&db, &a, 12000));
    check(&db, &start, 0, 12000);
    assert!(claim(&db).is_none());
}

#[test]
fn owner_cost_01_claim_then_confirm_daily_does_not_move() {
    let db = setup(12000);
    let a = claim(&db).unwrap();
    assert_eq!((a.target_id.as_str(), a.reserved), ("acct:91", 12000));
    authorization::before_request(db.path(), &a).unwrap();
    let start = confirm(&db);
    check(&db, &start, 12000, 0);
    let b = claim(&db).unwrap();
    assert_eq!((b.target_id.as_str(), b.reserved), ("acct:92", 12000));
    assert!(authorization::in_batch(&db.open(), &b.id, &start).unwrap());
    for job in [&a, &b] {
        authorization::before_request(db.path(), job).unwrap();
    }
    check(&db, &start, 12000, 12000);
    assert!(settle(&db, &a, 12000));
    assert!(settle(&db, &b, 12000));
    check(&db, &start, 12000, 12000);
    assert!(!authorization::in_batch(&db.open(), &a.id, &start).unwrap());
    assert_eq!(
        cell_i64(
            &db.open(),
            "SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'spend-member:v1:*'"
        ),
        1
    );
    jobs::settle_full_scan(
        &db.open(),
        &jobs::queue_control_path(db.path()),
        &jobs::now_db_time(),
    )
    .unwrap();
    check(&db, &start, 12000, 12000);
}

#[test]
fn owner_cost_retry_across_confirmation_and_late_actuals_are_not_capped() {
    let db = setup(15000);
    let a = claim(&db).unwrap();
    assert_eq!(retry(&db, &a, 0, 1000).unwrap(), 1000);
    let start = confirm(&db);
    check(&db, &start, 13000, 0);
    assert_eq!(retry(&db, &a, 1000, 3000).unwrap(), 3000);
    assert!(retry(&db, &a, 3000, 3001).is_err());
    let b = claim(&db).unwrap();
    assert_eq!(retry(&db, &b, 0, 700).unwrap(), 700);
    check(&db, &start, 15000, 12700);
    let ctl = jobs::queue_control_path(db.path());
    jobs::stop_full_scan(&db.open(), &ctl, &jobs::now_db_time()).unwrap();
    db.open()
        .execute(
            "UPDATE ai_jobs SET status='cancelled',finished_at=updated_at WHERE id IN (?1,?2)",
            params![a.id, b.id],
        )
        .unwrap();
    // 结束时间明确晚于关闭时刻，覆盖时间精度相同时容易漏掉的情况。
    let late = jobs::shift_db_time(
        &jobs::read_control(&ctl).last_full_scan.unwrap().finished_at,
        1,
    )
    .unwrap();
    for _ in 0..2 {
        assert!(!settle_at(&db, &a, 17234, &late));
        assert!(!settle_at(&db, &b, 18234, &late));
        check(&db, &start, 17234, 18234);
        assert_eq!(
            cell_i64(
                &db.open(),
                "SELECT count(*) FROM ai_jobs WHERE id GLOB 'card-retry-reserve:*'"
            ),
            0
        );
        assert_eq!(
            cell_i64(
                &db.open(),
                "SELECT count(*) FROM ai_jobs WHERE status='cancelled'"
            ),
            2
        );
    }
}

#[test]
fn owner_cost_claim_binding_survives_stale_control_and_stopped_scan() {
    let db = setup(12000);
    let start = confirm(&db);
    // 旧控制文件先于确认读出，SQLite 认领事务在确认后才获得写锁。
    let a = jobs::claim_next(
        &mut db.open(),
        &jobs::now_db_time(),
        &[jobs::ClaimCandidate {
            job_type: "repo_card".into(),
            spends_tokens: true,
        }],
        &jobs::BudgetGate {
            paused: false,
            daily_budget_tokens: 12000,
            unlimited: false,
            full_scan_periods: vec![],
        },
    )
    .unwrap()
    .unwrap();
    check(&db, &start, 12000, 0);
    assert!(retry(&db, &a, 0, 1).is_err());
    let b = claim(&db).unwrap();
    check(&db, &start, 12000, 12000);
    let path = jobs::queue_control_path(db.path());
    jobs::stop_full_scan(&db.open(), &path, &jobs::now_db_time()).unwrap();
    jobs::set_daily_budget(&path, 100000).unwrap();
    assert!(authorization::before_request(db.path(), &b).is_err());
    assert!(retry(&db, &b, 0, 1).is_err());
    assert!(authorization::before_request(db.path(), &a).is_ok());
    assert!(
        jobs::reserve_card_retry(db.path(), &a.id, a.attempts + 1, a.reserved, 0, 1, 12000)
            .is_err()
    );
}

#[test]
fn owner_cost_claim_between_preview_and_confirmation_requires_a_fresh_preview() {
    let db = setup(12000);
    let p = automation_status(db.path(), &fs_settings())
        .unwrap()
        .spend_preview
        .unwrap();
    claim(&db).unwrap();
    assert!(confirm_scan(db.path(), &fs_settings(), true, Some(&p.preview_id)).is_err());
    assert_eq!(
        cell_i64(
            &db.open(),
            "SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'spend-batch:v1:*'"
        ),
        0
    );
}

#[test]
fn owner_cost_recorded_failure_keeps_all_known_tokens() {
    let db = setup(12000);
    let a = claim(&db).unwrap();
    let start = confirm(&db);
    jobs::add_charge(db.path(), &a.id, a.reserved, 5_000_001).unwrap();
    check(&db, &start, 5_012_001, 0);
    jobs::finish_job(
        db.path(),
        &a,
        &jobs::now_db_time(),
        Err(jobs::JobFailure::Fatal {
            kind: jobs::ErrorKind::Recorded,
            message: "已知用量".to_owned(),
        }),
        0.0,
    )
    .unwrap();
    check(&db, &start, 5_000_001, 0);
}
