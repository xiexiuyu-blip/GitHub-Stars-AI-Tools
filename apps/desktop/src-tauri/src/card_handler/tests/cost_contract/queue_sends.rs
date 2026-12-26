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
        estimated_tokens: 0,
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
fn r2_stale_queue_claim_cannot_write_after_generation_turnover_even_with_identical_row() {
    let (db, j) = daily("stale-library", 30_000);
    let mut switch = crate::storage::LibrarySwitch::begin(db.path(), false).unwrap();
    switch.installing().unwrap();
    switch.restored();
    drop(switch);
    assert!(jobs::admit_card_send(db.path(), &j, 1, 0, 12_000).is_err());
    assert!(jobs::finish_job(db.path(), &j, &jobs::now_db_time(), Ok(receipt()), 0.).is_err());
    assert_eq!(breakdown(&db.open(), "background"), (0, 12_000));
    assert_eq!(
        cell_i64(
            &db.open(),
            "SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'spend-due:v1:*'"
        ),
        0
    );
}

#[test]
fn r2_interrupted_queue_releases_unsent_but_never_resends_an_unknown_attempt() {
    for sent in [false, true] {
        let (db, j) = daily("interrupted-claim", 30_000);
        if sent {
            jobs::admit_card_send(db.path(), &j, 1, 0, 12000).unwrap();
            jobs::admit_card_send(db.path(), &j, 2, 700, 14300).unwrap();
        }
        let c = db.open();
        for _ in 0..2 {
            jobs::recover_running_jobs(&c, &jobs::now_db_time()).unwrap();
        }
        let s = crate::spend_guard::ledger::snapshot(db.path()).unwrap();
        if sent {
            assert_eq!(
                (
                    s.background_used,
                    s.background_pending,
                    s.total24h,
                    s.background_remaining
                ),
                (700, 14300, 700, 15000)
            );
            assert!(claim(&db).is_none());
            assert!(
                !jobs::finish_job(db.path(), &j, &jobs::now_db_time(), Ok(receipt()), 0.).unwrap()
            );
            assert_eq!(
                crate::spend_guard::ledger::snapshot(db.path())
                    .unwrap()
                    .background_used,
                1000
            );
        } else {
            assert_eq!(
                (
                    s.background_used,
                    s.background_reserved,
                    s.background_pending,
                    s.background_remaining
                ),
                (0, 0, 0, 30000)
            );
        }
    }
}

#[test]
fn r2_real_receipt_supersedes_pending_estimate_while_settlement_is_still_blocked() {
    let (db, job) = daily("pending-receipt-upgrade", 30_000);
    let c = db.open();
    let at = jobs::now_db_time();
    jobs::admit_card_send(db.path(), &job, 1, 0, 12_000).unwrap();
    c.execute(
        "UPDATE ai_jobs SET status='cancelled' WHERE id=?1",
        [&job.id],
    )
    .unwrap();
    c.execute_batch(
        "CREATE TRIGGER reject_close BEFORE UPDATE OF input_tokens ON ai_jobs
        BEGIN SELECT raise(ABORT,'fixture'); END",
    )
    .unwrap();
    assert!(jobs::finish_job(
        db.path(),
        &job,
        &at,
        Err(JobFailure::UnknownReceipt {
            spent_tokens: 0,
            estimated_tokens: 12000,
            message: "等待回执".into()
        }),
        0.
    )
    .is_err());
    assert!(jobs::finish_job(db.path(), &job, &at, Ok(receipt()), 0.).is_err());
    let mut duplicate = receipt();
    duplicate.input_tokens = 999;
    assert!(jobs::finish_job(db.path(), &job, &at, Ok(duplicate), 0.).is_err());
    c.execute_batch("DROP TRIGGER reject_close").unwrap();
    for _ in 0..2 {
        jobs::recover_running_jobs(&c, &at).unwrap();
        let snapshot = crate::spend_guard::ledger::snapshot(db.path()).unwrap();
        assert_eq!(
            (
                snapshot.background_used,
                snapshot.background_pending,
                snapshot.total24h
            ),
            (1000, 0, 1000)
        );
        assert_eq!(
            c.query_row("SELECT status FROM ai_jobs WHERE id=?1", [&job.id], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "cancelled"
        );
    }
}

#[test]
fn r2_partial_receipt_and_unknown_attempt_replay_without_resending() {
    for reject in [false, true] {
        let (db, j) = daily("partial-receipt", 30_000);
        let c = db.open();
        let now = jobs::now_db_time();
        jobs::admit_card_send(db.path(), &j, 1, 0, 12_000).unwrap();
        jobs::admit_card_send(db.path(), &j, 2, 700, 14_300).unwrap();
        c.execute(
            "UPDATE ai_jobs SET status='cancelled',finished_at=updated_at WHERE id=?1",
            [&j.id],
        )
        .unwrap();
        if reject {
            c.execute_batch("CREATE TRIGGER reject_close BEFORE UPDATE OF input_tokens ON ai_jobs BEGIN SELECT raise(ABORT,'fixture'); END").unwrap();
        }
        let result = jobs::finish_job(
            db.path(),
            &j,
            &now,
            Err(JobFailure::UnknownReceipt {
                spent_tokens: 700,
                estimated_tokens: 14300,
                message: "回执未到".into(),
            }),
            0.,
        );
        assert_eq!(result.is_err(), reject);
        if reject {
            c.execute_batch("DROP TRIGGER reject_close").unwrap();
        }
        for _ in 0..2 {
            jobs::recover_running_jobs(&db.open(), &now).unwrap();
        }
        let s = crate::spend_guard::ledger::snapshot(db.path()).unwrap();
        assert_eq!(
            (
                s.background_used,
                s.background_reserved,
                s.background_pending,
                s.background_remaining,
                s.total24h
            ),
            (700, 0, 14300, 15000, 700)
        );
        assert_eq!(cell_i64(&c, "SELECT count(*) FROM ai_spend_requests"), 0);
        for _ in 0..2 {
            // JobSuccess 是整次认领的累计回执：首次 700，末次 300。
            assert!(!jobs::finish_job(db.path(), &j, &now, Ok(receipt()), 0.).unwrap());
            let s = crate::spend_guard::ledger::snapshot(db.path()).unwrap();
            assert_eq!(
                (s.background_used, s.background_pending, s.total24h),
                (1000, 0, 1000)
            );
            assert_eq!(
                c.query_row("SELECT status FROM ai_jobs WHERE id=?1", [&j.id], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap(),
                "cancelled"
            );
        }
    }
}

#[test]
fn r2_queue_timeout_estimate_stays_out_of_paid_before_and_after_a_new_claim() {
    let (db, j) = daily("unknown-retry", 30_000);
    let c = db.open();
    let now = jobs::now_db_time();
    jobs::admit_card_send(db.path(), &j, 1, 0, 12_000).unwrap();
    jobs::finish_job(
        db.path(),
        &j,
        &now,
        Err(JobFailure::Retryable {
            kind: ErrorKind::Timeout,
            message: "未返回用量".into(),
            retry_after_secs: Some(5),
        }),
        0.,
    )
    .unwrap();
    let snapshot =
        || serde_json::to_value(crate::spend_guard::ledger::snapshot(db.path()).unwrap()).unwrap();
    assert_eq!(snapshot()["backgroundPending"], 10_000);
    assert_eq!(snapshot()["backgroundUsed"], 0);
    assert_eq!(snapshot()["backgroundRemaining"], 20_000);
    c.execute("UPDATE ai_jobs SET not_before=NULL WHERE id=?1", [&j.id])
        .unwrap();
    let next = claim(&db).unwrap();
    assert_eq!(snapshot()["backgroundPending"], 10_000);
    assert_eq!(snapshot()["backgroundReserved"], 12_000);
    assert_eq!(snapshot()["backgroundRemaining"], 8_000);
    jobs::admit_card_send(db.path(), &next, 1, 0, 12000).unwrap();
    jobs::finish_job(db.path(), &next, &now, Ok(receipt()), 0.).unwrap();
    assert_eq!(snapshot()["backgroundUsed"], 1_000);
    assert_eq!(snapshot()["backgroundPending"], 10_000);
    assert_eq!(snapshot()["total24h"], 1_000);
    assert_eq!(snapshot()["backgroundRemaining"], 19_000);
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

#[test]
fn v231_queued_partial_receipts_are_not_paid_or_retried() {
    for (index, (input, output, known, pending)) in [
        (Some(0), Some(0), 0, false),
        (Some(0), Some(3), 3, false),
        (None, Some(3), 3, true),
        (Some(700), None, 700, true),
        (None, None, 0, true),
    ]
    .into_iter()
    .enumerate()
    {
        let (db, j) = daily(&format!("usage-{index}"), 60000);
        seed_catalog(&db.open());
        insert_readme(&db.open(), "acct:90");
        let mut response = reply(&valid_json(), "test", 0, 0).unwrap();
        response.input_tokens = input;
        response.output_tokens = output;
        let (handler, calls) = scripted(Ok(ok_config()), vec![Ok(response)]);
        let result = handler.run(&j, db.path());
        assert!(result.is_ok(), "{result:?}");
        let c = db.open();
        if index == 3 {
            c.execute_batch("CREATE TRIGGER deny_write BEFORE UPDATE OF input_tokens ON ai_jobs BEGIN SELECT RAISE(ABORT,'retry');END").unwrap();
        }
        assert_eq!(
            jobs::finish_job(db.path(), &j, &jobs::now_db_time(), result, 0.).is_err(),
            index == 3
        );
        if index == 3 {
            c.execute_batch("DROP TRIGGER deny_write").unwrap();
        }
        for _ in 0..2 {
            jobs::recover_running_jobs(&db.open(), &jobs::now_db_time()).unwrap();
        }
        let status = crate::spend_guard::ledger::snapshot(db.path()).unwrap();
        println!(
            "queue in={input:?} out={output:?} paid={} pending={} reserved={}",
            status.background_used, status.background_pending, status.background_reserved
        );
        assert_eq!(status.background_used, known);
        assert_eq!(status.background_reserved, 0);
        if pending {
            assert!(
                status.background_pending + known >= j.reserved as u64
                    && status.background_pending > 0
            );
        } else {
            assert_eq!(status.background_pending, 0);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(claim(&db).is_none());
        if pending {
            for _ in 0..2 {
                assert!(
                    !jobs::finish_job(db.path(), &j, &jobs::now_db_time(), Ok(receipt()), 0.)
                        .unwrap()
                );
            }
            let after = crate::spend_guard::ledger::snapshot(db.path()).unwrap();
            assert_eq!((after.background_used, after.background_pending), (1000, 0));
        }
    }
}

#[test]
fn v231_reopen_sent_claim_protects_unused_reservation_until_real_receipt() {
    use crate::spend_guard::{ledger, review::review};
    for (seq, prior, last) in [(1, 0, 10000), (2, 700, 1000)] {
        let (db, job) = daily(&format!("interrupted-v231-{seq}"), 22_000);
        assert_eq!(job.reserved, 12_000);
        if seq > 1 {
            jobs::admit_card_send(db.path(), &job, 1, 0, 11_000).unwrap();
        }
        jobs::admit_card_send(db.path(), &job, seq, prior, last).unwrap();
        insert_repo(&db.open(), "acct:91", "active");
        enqueue_new_stars(db.path(), &["acct:91".into()]).unwrap();
        let now = jobs::now_db_time();
        let pending = 12_000 - prior;
        let reopen = || {
            jobs::recover_running_jobs(&db.open(), &now).unwrap();
            ledger::recover(db.path()).unwrap();
            let s = ledger::snapshot(db.path()).unwrap();
            (
                s.background_used,
                s.background_pending,
                s.background_carried,
                s.background_remaining,
            )
        };
        for _ in 0..2 {
            let state = reopen();
            let blocked = claim(&db).is_none();
            println!(
                "after restart seq={seq} last={last} snapshot={state:?} second_blocked={blocked}"
            );
            assert_eq!((state, blocked), ((prior, pending, 0, 10000), true));
            assert!(jobs::admit_card_send(db.path(), &job, seq + 1, prior, 100).is_err());
        }
        let preview = serde_json::to_value(review(db.path(), None, false).unwrap()).unwrap();
        assert_eq!(preview["background"].as_array().unwrap().len(), 1);
        assert_eq!(preview["background"][0]["reserved"], pending);
        assert_eq!(preview["background"][0]["known"], prior);
        let id = preview["previewId"].as_str().unwrap().to_owned();
        review(db.path(), Some(id.clone()), true).unwrap();
        assert!(review(db.path(), Some(id), true).is_err());
        for _ in 0..2 {
            assert_eq!(reopen(), (prior, 0, pending, 10000));
            assert!(claim(&db).is_none());
        }
        for _ in 0..2 {
            assert!(!jobs::finish_job(db.path(), &job, &now, Ok(receipt()), 0.).unwrap());
            assert_eq!(reopen(), (1000, 0, 0, 21000));
        }
        assert_eq!(claim(&db).unwrap().target_id, "acct:91");
        assert!(claim(&db).is_none());
    }
}

mod wire;
