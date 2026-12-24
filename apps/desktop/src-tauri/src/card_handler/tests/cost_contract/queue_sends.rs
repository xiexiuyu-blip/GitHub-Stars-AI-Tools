use super::*;

fn daily(label: &str, budget: u64) -> (TempDb, JobRecord) {
    let db = TempDb::new(label);
    insert_repo(&db.open(), "acct:90", "active");
    enqueue_new_stars(db.path(), &["acct:90".into()]).unwrap();
    jobs::set_daily_budget(&jobs::queue_control_path(db.path()), budget).unwrap();
    let job = claim(&db).unwrap();
    (db, job)
}
fn breakdown(c: &Connection, scope: &str) -> (i64, i64) {
    c.query_row(
        "SELECT coalesce(sum(input_tokens+output_tokens-reserved_tokens),0),
        coalesce(sum(reserved_tokens),0) FROM ai_jobs WHERE spend_scope=?1",
        [scope],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}
fn receipt() -> JobSuccess {
    JobSuccess {
        input_tokens: 700,
        output_tokens: 300,
        provider: "fake".into(),
        model: "test".into(),
        prompt_version: "v1".into(),
        input_hash: "h".into(),
        skipped: false,
    }
}

#[test]
fn on_demand_alone_and_global_pause_cannot_claim_even_an_authorized_card() {
    let db = TempDb::new("claim-gate");
    insert_repo(&db.open(), "acct:90", "active");
    enqueue_new_stars(db.path(), &["acct:90".into()]).unwrap();
    let ctl = jobs::queue_control_path(db.path());
    jobs::set_on_demand_budget(&ctl, 200_000).unwrap();
    let handler = RepoCardHandler::new(Arc::new(|| panic!("不应读取配置")));
    let handlers: Vec<Arc<dyn JobHandler>> = vec![Arc::new(handler)];
    assert!(jobs::claim_for_worker(db.path(), &handlers)
        .unwrap()
        .is_none());
    launch(&db);
    jobs::set_all_paid_paused(&ctl, true).unwrap();
    assert!(jobs::claim_for_worker(db.path(), &handlers)
        .unwrap()
        .is_none());
    assert_eq!(breakdown(&db.open(), "full-scan"), (0, 0));
}

#[test]
fn admit_counts_every_send_and_rechecks_after_pause_without_an_interactive_row() {
    let (db, j) = daily("physical", 15_000);
    let c = db.open();
    assert_eq!(breakdown(&c, "background"), (0, 12_000));
    assert!(jobs::admit_card_send(db.path(), &j, 1, 0, 15_001).is_err());
    assert_eq!(
        jobs::admit_card_send(db.path(), &j, 1, 0, 12_000).unwrap(),
        0
    );
    assert!(jobs::admit_card_send(db.path(), &j, 1, 0, 12_000).is_err());
    assert_eq!(
        jobs::admit_card_send(db.path(), &j, 2, 700, 14_300).unwrap(),
        3_000
    );
    assert_eq!(breakdown(&c, "background"), (700, 14_300));
    let ctl = jobs::queue_control_path(db.path());
    jobs::set_all_paid_paused(&ctl, true).unwrap();
    assert!(jobs::admit_card_send(db.path(), &j, 3, 1000, 2000).is_err());
    assert!(
        jobs::reserve_card_retry(db.path(), &j.id, j.attempts, j.reserved, 3000, 1000, 2000)
            .is_err()
    );
    assert_eq!(cell_i64(&c, "SELECT count(*) FROM ai_spend_requests"), 0);
    c.execute(
        "UPDATE ai_jobs SET status='cancelled',finished_at=updated_at WHERE id=?1",
        [&j.id],
    )
    .unwrap();
    for _ in 0..2 {
        assert!(!jobs::finish_job(db.path(), &j, &jobs::now_db_time(), Ok(receipt()), 0.).unwrap());
        assert_eq!(breakdown(&c, "background"), (1000, 0));
    }
}

#[test]
fn changed_claim_nonce_and_bad_control_cannot_authorize_or_settle_another_claim() {
    let (db, j) = daily("stale-receipt", 20_000);
    let mut stale = j.clone();
    stale.claim_nonce = Some("old-claim".into());
    assert!(jobs::admit_card_send(db.path(), &stale, 1, 0, 1000).is_err());
    assert!(!jobs::finish_job(db.path(), &stale, &jobs::now_db_time(), Ok(receipt()), 0.).unwrap());
    assert_eq!(breakdown(&db.open(), "background"), (0, 12_000));
    fs::write(jobs::queue_control_path(db.path()), b"{").unwrap();
    assert!(jobs::admit_card_send(db.path(), &j, 1, 0, 1000).is_err());
    assert_eq!(breakdown(&db.open(), "background"), (0, 12_000));
}
