use super::*;
use crate::jobs::{BudgetGate, ClaimCandidate, ErrorKind, JobFailure, JobRecord};

fn claim(c: &mut Connection, at: &str) -> JobRecord {
    jobs::claim_next(
        c,
        at,
        &[ClaimCandidate {
            job_type: "repo_card".into(),
            spends_tokens: true,
        }],
        &BudgetGate {
            paused: false,
            daily_budget_tokens: 60000,
            unlimited: false,
            full_scan_periods: vec![],
        },
    )
    .unwrap()
    .unwrap()
}
fn queue(c: &Connection) {
    c.execute(
        "INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status)
         VALUES('j','acct','repo_card','repository','r','queued')",
        [],
    )
    .unwrap();
}

fn state(c: &Connection) -> String {
    c.query_row(
        "SELECT json_array(status,attempts,input_tokens,output_tokens,reserved_tokens,
        not_before,started_at,finished_at,updated_at,spend_authorized_until,error_message)
        FROM ai_jobs WHERE id='j'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

fn confirm(d: &Dir, c: &Connection, time: &str, known: u64, unknown: u64) {
    let p = d.path();
    jobs::set_paused(&jobs::queue_control_path(p), true).unwrap();
    demand(d, OLD);
    let original = state(c);
    let r = review(p, None, false);
    println!(
        "prior={original} disposable={:?} eligible={:?}",
        disposable(c),
        r.as_ref().map(|x| (&x.background, &x.on_demand))
    );
    assert_eq!(disposable(c), Ok(false));
    let r = r.unwrap();
    assert_eq!((r.on_demand.len(), r.background.len()), (1, 1));
    let item = &r.background[0];
    assert_eq!(
        (item.known, item.reserved, item.requested_at),
        (
            known,
            unknown,
            jobs::parse_db_time(time).unwrap().unix_timestamp()
        )
    );
    assert_eq!(state(c), original);
    let before = ledger::snapshot(p).unwrap();
    assert_eq!(before.background_pending, unknown);
    review(p, r.preview_id, true).unwrap();
    assert_eq!(disposable(c), Ok(true));
    assert_eq!(state(c), original);
    let after = ledger::snapshot(p).unwrap();
    assert!(after.paused);
    assert_eq!(after.background_pending, 0);
    assert_eq!(
        after.background_carried,
        if item.within_window { unknown } else { 0 }
    );
    assert_eq!(
        c.query_row("SELECT count(*) FROM ai_spend_requests", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn b070_retry_before_review_keeps_other_pool_and_late_receipt_replaces_once() {
    let d = fixture();
    let mut c = Connection::open(d.path()).unwrap();
    queue(&c);
    let now = jobs::now_db_time();
    let j = claim(&mut c, &now);
    jobs::admit_card_send(d.path(), &j, 1, 0, 12000).unwrap();
    jobs::finish_job(
        d.path(),
        &j,
        &now,
        Err(JobFailure::UnknownReceipt {
            spent_tokens: 700,
            estimated_tokens: 11300,
            message: "无完整回执".into(),
        }),
        0.,
    )
    .unwrap();
    assert_eq!(
        crate::v2_ops::retry_failed_row(&c, "j", &jobs::day_ago_db_time()).unwrap(),
        1
    );
    confirm(&d, &c, &now, 700, 11300);
    for n in [900, 8000] {
        assert!(jobs::estimates::reconcile_amount(&c, &jobs::estimates::key(&j), n, 100).unwrap());
        ledger::recover(d.path()).unwrap();
        let s = ledger::snapshot(d.path()).unwrap();
        assert_eq!(
            (
                s.background_used,
                s.background_pending,
                s.background_carried
            ),
            (1000, 0, 0)
        );
        assert!(state(&c).starts_with("[\"queued\",0,900,100,0,"));
    }
}

#[test]
fn b070_auto_retry_and_legacy_interruption_when_paused() {
    for interrupted in [false, true] {
        let d = fixture();
        let mut c = Connection::open(d.path()).unwrap();
        queue(&c);
        let now = jobs::now_db_time();
        let j = claim(&mut c, &now);
        let amount = if interrupted {
            // 老版本运行中丢失进程，没有新版认领收据。启动保留原预留并重排。
            c.execute(
                "DELETE FROM jobs WHERE idempotency_key='spend-claim:v1:j'",
                [],
            )
            .unwrap();
            assert_eq!(jobs::recover_running_jobs(&c, &now).unwrap(), 1);
            12000
        } else {
            jobs::finish_job(
                d.path(),
                &j,
                &jobs::shift_db_time(&now, 10).unwrap(),
                Err(JobFailure::Retryable {
                    kind: ErrorKind::Other,
                    message: "临时错误".into(),
                    retry_after_secs: None,
                }),
                0.,
            )
            .unwrap();
            jobs::FAILED_ATTEMPT_TOKEN_ESTIMATE as u64
        };
        assert_eq!(jobs::recover_running_jobs(&c, &now).unwrap(), 0);
        assert!(state(&c).starts_with("[\"queued\",1,"));
        confirm(&d, &c, &now, 0, amount);
    }
}

#[test]
fn b070_recovery_distinguishes_unsent_from_sent_then_manual_retry() {
    for sent in [false, true] {
        let d = fixture();
        let mut c = Connection::open(d.path()).unwrap();
        queue(&c);
        let now = jobs::now_db_time();
        let j = claim(&mut c, &now);
        if sent {
            jobs::admit_card_send(d.path(), &j, 1, 0, 10000).unwrap();
        }
        jobs::recover_running_jobs(&c, &now).unwrap();
        if sent {
            assert!(state(&c).starts_with("[\"failed\",1,12000,"));
            assert_eq!(
                crate::v2_ops::retry_failed_row(&c, "j", &jobs::day_ago_db_time()).unwrap(),
                1
            );
            confirm(&d, &c, &now, 0, 12000);
        } else {
            assert!(state(&c).starts_with("[\"queued\",1,0,0,0,"));
            assert!(review(d.path(), None, false).unwrap().preview_id.is_none());
            assert_eq!(disposable(&c), Ok(true));
        }
    }
}

#[test]
fn b070_original_046_retry_uses_preserved_cost_time_only() {
    for start in [true, false] {
        let d = fixture();
        let c = Connection::open(d.path()).unwrap();
        background(&d, OLD);
        if !start {
            c.execute("UPDATE ai_jobs SET started_at=NULL", []).unwrap();
        }
        assert_eq!(
            crate::v2_ops::retry_failed_row(&c, "j", &jobs::day_ago_db_time()).unwrap(),
            1
        );
        confirm(&d, &c, OLD, 700, 11300);
        assert_eq!(
            ledger::snapshot(d.path()).unwrap().background_remaining,
            60000
        );
    }
}

#[test]
fn b070_incomplete_carry_and_unproved_timestamp_remain_blocked() {
    for change in [
        "UPDATE jobs SET payload_json=json_remove(payload_json,'$.carriedAt')",
        "UPDATE jobs SET payload_json=json_remove(payload_json,'$.carriedAt','$.carriedKnown')",
        "UPDATE jobs SET payload_json=json_remove(payload_json,'$.carriedAt','$.carriedTokens')",
        "UPDATE jobs SET payload_json=json_set(payload_json,'$.requestedAt',NULL)",
        "UPDATE ai_jobs SET started_at=NULL,attempts=2,error_kind=NULL,not_before=NULL",
        "UPDATE ai_jobs SET started_at=NULL,updated_at='2026-01-01'",
        "UPDATE ai_jobs SET started_at=NULL,updated_at='2999-01-01T00:00:00.000Z'",
        "UPDATE ai_jobs SET status='failed',started_at=NULL",
        "UPDATE ai_jobs SET reserved_tokens=1",
        "INSERT INTO jobs(id,account_id,type,idempotency_key,payload_json) VALUES('f','acct','summarize','spend-claim:v1:j','{\"closed\":0}')",
    ] {
        let d=fixture(); background(&d,OLD);
        let c=Connection::open(d.path()).unwrap();
        if change.contains("carried"){review(d.path(),Some(preview(&d)),true).unwrap();}
        crate::v2_ops::retry_failed_row(&c,"j",&jobs::day_ago_db_time()).unwrap();
        c.execute_batch(change).unwrap();
        assert!(review(d.path(),None,false).is_err(),"{change}");
        assert!(disposable(&c).is_err(),"{change}");
    }
}

#[test]
fn b070_reclaim_or_late_receipt_invalidates_prior_preview() {
    for reclaim in [true, false] {
        let d = fixture();
        let now = jobs::now_db_time();
        background(&d, &now);
        let mut c = Connection::open(d.path()).unwrap();
        crate::v2_ops::retry_failed_row(&c, "j", &jobs::day_ago_db_time()).unwrap();
        let key = preview(&d);
        if reclaim {
            let _job = claim(&mut c, &now);
            assert!(review(d.path(), None, false).is_err());
            assert!(disposable(&c).is_err());
        } else {
            assert!(jobs::estimates::reconcile_amount(&c, "old", 700, 300).unwrap());
        }
        assert!(review(d.path(), Some(key), true).is_err());
        assert_eq!(ledger::snapshot(d.path()).unwrap().background_carried, 0);
    }
}

#[test]
fn b070_old_auto_retry_prefers_matching_claim_to_later_requeue_time() {
    // 046 自动重排时 started_at 已被清空。上次尝试跨过了 24 小时边界，
    // 有同一认领凭据时应用其时间，不能改按结束时刻占用今天的额度。
    for with_claim in [true, false] {
        let d = fixture();
        let mut c = Connection::open(d.path()).unwrap();
        queue(&c);
        let now = jobs::now_db_time();
        let started = jobs::shift_db_time(&now, -jobs::DAY_SECS - 30).unwrap();
        let finished = jobs::shift_db_time(&now, -jobs::DAY_SECS + 30).unwrap();
        let j = claim(&mut c, &started);
        jobs::admit_card_send(d.path(), &j, 1, 0, 12000).unwrap();
        jobs::finish_job(
            d.path(),
            &j,
            &finished,
            Err(JobFailure::Retryable {
                kind: ErrorKind::Timeout,
                message: "等待回包超时".into(),
                retry_after_secs: None,
            }),
            0.,
        )
        .unwrap();
        let n = c
            .execute(
                "UPDATE jobs SET payload_json=json_remove(payload_json,'$.requestedAt')
                     WHERE idempotency_key GLOB 'spend-estimate:v1:*'",
                [],
            )
            .unwrap();
        assert_eq!(n, 1);
        if with_claim {
            // 仅改掉原始凭据的一部分，不得串用其他尝试的认领时间或退回更新时间。
            let original: String = c.query_row("UPDATE jobs SET payload_json=json_set(payload_json,'$.nonce','later') WHERE idempotency_key='spend-claim:v1:j' RETURNING id",[],|r|r.get(0)).unwrap();
            assert!(review(d.path(), None, false).is_err());
            assert!(disposable(&c).is_err());
            c.execute(
                "UPDATE jobs SET payload_json=json_set(payload_json,'$.nonce',?1) WHERE id=?2",
                rusqlite::params![j.claim_nonce, original],
            )
            .unwrap();
        } else {
            c.execute(
                "DELETE FROM jobs WHERE idempotency_key='spend-claim:v1:j'",
                [],
            )
            .unwrap();
        }
        confirm(
            &d,
            &c,
            if with_claim { &started } else { &finished },
            0,
            jobs::TIMEOUT_ATTEMPT_TOKEN_ESTIMATE as u64,
        );
    }
}

mod history;
