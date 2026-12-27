use super::*;
use crate::{ai::receipt::Receipt, spend_guard::testing::Dir};

const OLD: &str = "2026-01-01T02:04:05.000Z";
fn fixture() -> Dir {
    let d = Dir::new();
    d.control(r#"{"dailyBudgetTokens":60000,"onDemandDailyBudgetTokens":60000}"#);
    d
}
fn demand(d: &Dir, at: &str) -> String {
    let id = ledger::reserve(d.path(), at, "read", 10000).unwrap();
    ledger::send(d.path(), &id, at).unwrap();
    ledger::partial(d.path(), &id, at, Receipt::new(None, Some(3)), 10000).unwrap();
    id
}
fn background(d: &Dir, at: &str) {
    let db = Connection::open(d.path()).unwrap();
    db.execute("INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,input_tokens,spend_scope,started_at,finished_at,updated_at)
        VALUES('j','acct','repo_card','repository','r','failed',12000,'background',?1,?1,?1)",[at]).unwrap();
    // 旧版 046 估算不带结转字段，包含已有前次回执的认领。
    db.execute("INSERT INTO jobs(id,account_id,type,payload_json,status,idempotency_key)
        VALUES('est','acct','summarize',json_object('owner','j','tokens',11300,'known',700),'succeeded','spend-estimate:v1:old')",[]).unwrap();
}
fn preview(d: &Dir) -> String {
    review(d.path(), None, false).unwrap().preview_id.unwrap()
}

#[test]
fn v231_review_two_pools_roll_at_original_request_and_replace_once() {
    let d = fixture();
    let start = jobs::shift_db_time(&jobs::now_db_time(), -60).unwrap();
    let id = demand(&d, &start);
    background(&d, &start);
    let at_boundary = jobs::shift_db_time(&start, jobs::DAY_SECS).unwrap();
    let clock = |at: &str| ledger::snapshot_with_clock(d.path(), || at.into()).unwrap();
    let r = review(d.path(), None, false).unwrap();
    assert_eq!((r.on_demand.len(), r.background.len()), (1, 1));
    assert_eq!(
        (
            r.on_demand[0].known,
            r.on_demand[0].reserved,
            r.background[0].known,
            r.background[0].reserved
        ),
        (3, 9997, 700, 11300)
    );
    assert!(r.on_demand[0].within_window && r.background[0].within_window);
    let before = clock(&at_boundary);
    assert_eq!(
        (
            before.on_demand_used,
            before.on_demand_pending,
            before.background_pending
        ),
        (0, 9997, 11300)
    );
    let c = Connection::open(d.path()).unwrap();
    assert!(!disposable(&c).unwrap());
    assert!(review(d.path(), r.preview_id.clone(), false).is_err());
    assert!(review(d.path(), None, true).is_err());
    let ack = review(d.path(), r.preview_id.clone(), true).unwrap();
    assert!(ack.preview_id.is_none());
    assert!(review(d.path(), r.preview_id, true).is_err());
    assert!(disposable(&c).unwrap());
    for _ in 0..2 {
        ledger::recover(d.path()).unwrap();
        let s = clock(&jobs::shift_db_time(&at_boundary, -1).unwrap());
        assert_eq!(
            (
                s.total24h,
                s.on_demand_carried,
                s.background_carried,
                s.on_demand_remaining,
                s.background_remaining
            ),
            (703, 9997, 11300, 50000, 48000)
        );
        let expired = clock(&at_boundary);
        assert_eq!(
            (
                expired.total24h,
                expired.on_demand_carried,
                expired.background_carried,
                expired.on_demand_remaining,
                expired.background_remaining
            ),
            (0, 0, 0, 60000, 60000)
        );
    }
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM event_outbox WHERE delivered_at IS NULL",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert_eq!(
        c.query_row("SELECT sum(estimated) FROM ai_spend_requests", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    for n in [700, 8999] {
        ledger::finish(d.path(), &id, &at_boundary, n, 90, true, false).unwrap();
        assert!(jobs::estimates::reconcile_amount(&c, "old", n, 50).unwrap());
        let current = clock(&start);
        assert_eq!(
            (
                current.total24h,
                current.background_used,
                current.on_demand_used,
                current.on_demand_carried,
                current.background_carried
            ),
            (1540, 750, 790, 0, 0)
        );
        assert_eq!(clock(&at_boundary).total24h, 0);
    }
}

#[test]
fn v231_preview_not_transferable_across_library_age_receipt_or_new_record() {
    let d = fixture();
    let other = fixture();
    let id = demand(&d, OLD);
    let _ = demand(&other, OLD);
    let first = preview(&d);
    assert!(review(other.path(), Some(first), true).is_err());
    let expired = preview(&d);
    PREVIEWS.lock().unwrap().get_mut(&expired).unwrap().issued -= LIFETIME;
    assert!(review(d.path(), Some(expired), true).is_err());
    let stale = preview(&d);
    background(&d, OLD);
    assert!(review(d.path(), Some(stale), true).is_err());
    let stale = preview(&d);
    ledger::finish(d.path(), &id, &jobs::now_db_time(), 4, 2, true, false).unwrap();
    assert!(review(d.path(), Some(stale), true).is_err());
    let s = ledger::snapshot(d.path()).unwrap();
    assert_eq!(
        (s.on_demand_pending, s.background_pending, s.total24h),
        (0, 11300, 0)
    );
    let r = review(d.path(), None, false).unwrap();
    assert!(!r.background[0].within_window);
    review(d.path(), r.preview_id, true).unwrap();
    assert_eq!(ledger::snapshot(d.path()).unwrap().background_pending, 0);
}

#[test]
fn v231_abort_is_atomic_and_open_or_ambiguous_charges_are_never_eligible() {
    let d = fixture();
    demand(&d, OLD);
    background(&d, OLD);
    let c = Connection::open(d.path()).unwrap();
    c.execute_batch(
        "CREATE TRIGGER stop BEFORE UPDATE ON jobs BEGIN SELECT RAISE(ABORT,'interrupted');END;",
    )
    .unwrap();
    let key = preview(&d);
    assert!(review(d.path(), Some(key.clone()), true).is_err());
    c.execute_batch("DROP TRIGGER stop").unwrap();
    assert!(review(d.path(), Some(key), true).is_err());
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM event_outbox WHERE event_type='ai.carry.v1'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    for sql in [
        "UPDATE ai_spend_requests SET settled_at=NULL",
        "UPDATE ai_spend_requests SET status='sent'",
        "UPDATE ai_spend_requests SET sent_at=NULL",
        "UPDATE ai_jobs SET reserved_tokens=10",
        "UPDATE ai_jobs SET status='running'",
        "UPDATE ai_jobs SET prompt_version='accounting-unsettled'",
        "UPDATE jobs SET payload_json=json_set(payload_json,'$.tokens',40000)",
        "UPDATE jobs SET payload_json=json_set(payload_json,'$.owner','absent')",
        "UPDATE jobs SET payload_json=json_remove(payload_json,'$.tokens')",
        "UPDATE jobs SET account_id='old'",
        "INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json) VALUES('due','acct','summarize','pending','spend-due:v1:j','{}')",
    ]{
        let d=fixture();demand(&d,OLD);background(&d,OLD);
        let key=preview(&d);let db=Connection::open(d.path()).unwrap();db.execute_batch(sql).unwrap();
        assert!(review(d.path(),Some(key),true).is_err(),"{sql}");
        assert!(review(d.path(),None,false).is_err(),"{sql}");
        assert!(!disposable(&db).unwrap_or(false));
    }
}

#[test]
fn v231_parallel_confirmation_and_late_receipt_never_duplicate_or_revive_estimate() {
    let d = fixture();
    let now = jobs::now_db_time();
    let id = demand(&d, &now);
    let key = preview(&d);
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|s| {
        let confirm = s.spawn(|| {
            start.wait();
            review(d.path(), Some(key), true)
        });
        start.wait();
        ledger::finish(d.path(), &id, &now, 2, 7, true, false).unwrap();
        let result = confirm.join().unwrap();
        assert!(result.is_ok() || result.unwrap_err() == STALE);
    });
    ledger::recover(d.path()).unwrap();
    let s = ledger::snapshot(d.path()).unwrap();
    assert_eq!(
        (s.on_demand_used, s.on_demand_pending, s.on_demand_carried),
        (9, 0, 0)
    );
    assert!(review(d.path(), None, false).unwrap().preview_id.is_none());
}

#[test]
fn v231_legacy_partial_with_both_directions_replaced_once_after_restart() {
    use crate::spend_guard::{self, legacy_receipts};
    for receipt in [Receipt::new(None, Some(3)), Receipt::new(Some(3), None)] {
        let d = fixture();
        let _scope = d.use_in_this_thread();
        let permit = spend_guard::check_before_request("材料").unwrap();
        spend_guard::before_send().unwrap();
        let r = spend_guard::RESERVATION.with(|slot| slot.borrow().clone().unwrap());
        spend_guard::record_receipt("model", "model", "材料", "文字", receipt).unwrap();
        drop(permit);
        ledger::recover(d.path()).unwrap();
        let plan = review(d.path(), None, false).unwrap();
        assert_eq!(
            (plan.background[0].known, plan.background[0].reserved),
            (3, 2999)
        );
        review(d.path(), plan.preview_id, true).unwrap();
        for n in [10, 20] {
            assert!(
                legacy_receipts::settle(&r, &jobs::now_db_time(), "model", "model", n, 1, 0)
                    .unwrap()
            );
            ledger::recover(d.path()).unwrap();
            let s = ledger::snapshot(d.path()).unwrap();
            assert_eq!(
                (
                    s.total24h,
                    s.background_used,
                    s.background_carried,
                    s.background_pending
                ),
                (11, 11, 0, 0)
            );
        }
    }
}

#[test]
fn v231_cancelled_request_late_partial_then_zero_is_idempotent() {
    let d = fixture();
    let at = jobs::now_db_time();
    let id = ledger::reserve(d.path(), &at, "read", 10000).unwrap();
    ledger::send(d.path(), &id, &at).unwrap();
    ledger::finish(d.path(), &id, &at, 11000, 0, false, true).unwrap();
    for n in [3, 70] {
        ledger::partial(d.path(), &id, &at, Receipt::new(None, Some(n)), 10000).unwrap();
        let s = ledger::snapshot(d.path()).unwrap();
        assert_eq!((s.on_demand_used, s.on_demand_pending), (3, 10997));
    }
    review(d.path(), Some(preview(&d)), true).unwrap();
    for n in [0, 45] {
        ledger::finish(d.path(), &id, &at, n, n, true, false).unwrap();
        ledger::recover(d.path()).unwrap();
        let s = ledger::snapshot(d.path()).unwrap();
        assert_eq!(
            (s.on_demand_used, s.on_demand_pending, s.on_demand_carried),
            (0, 0, 0)
        );
    }
}

#[test]
fn v231_requeued_after_carry_does_not_block_unrelated_estimates() {
    let d = fixture();
    let now = jobs::now_db_time();
    background(&d, &now);
    review(d.path(), Some(preview(&d)), true).unwrap();
    let c = Connection::open(d.path()).unwrap();
    assert_eq!(
        crate::v2_ops::retry_failed_row(&c, "j", &jobs::day_ago_db_time()).unwrap(),
        1
    );
    let b = ledger::snapshot(d.path()).unwrap();
    assert_eq!(
        (
            b.background_used,
            b.background_pending,
            b.background_carried,
            b.background_remaining
        ),
        (700, 0, 11300, 48000)
    );
    let initial = disposable(&c);
    demand(&d, &now);
    let batch = review(d.path(), None, false);
    println!(
        "requeued carried={} disposable={initial:?} new demand={batch:?}",
        b.background_carried
    );
    assert_eq!(initial, Ok(true));
    let batch = batch.unwrap();
    assert_eq!((batch.on_demand.len(), batch.background.len()), (1, 0));
    review(d.path(), batch.preview_id, true).unwrap();
    assert!(disposable(&c).unwrap());
    c.execute("UPDATE ai_jobs SET status='running' WHERE id='j'", [])
        .unwrap();
    assert!(review(d.path(), None, false).is_err());
    c.execute("UPDATE ai_jobs SET status='queued' WHERE id='j'", [])
        .unwrap();
    c.execute(
        "UPDATE jobs SET payload_json=json_set(payload_json,'$.carriedTokens',1) WHERE id='est'",
        [],
    )
    .unwrap();
    assert!(review(d.path(), None, false).is_err());
    assert!(disposable(&c).is_err());
}

#[test]
fn v231_requeued_unconfirmed_or_damaged_history_cannot_be_written_off() {
    for bad in ["missing", "time", "tokens", "known", "amount", "account"] {
        let d = fixture();
        background(&d, &jobs::now_db_time());
        let c = Connection::open(d.path()).unwrap();
        if bad != "missing" {
            review(d.path(), Some(preview(&d)), true).unwrap();
        }
        crate::v2_ops::retry_failed_row(&c, "j", &jobs::day_ago_db_time()).unwrap();
        if bad == "missing" {
            // 从未确认过的完整前次估算可以预览，但未经确认不能清空。
            assert_eq!(disposable(&c), Ok(false));
            let pending = review(d.path(), None, false).unwrap();
            assert_eq!(
                (pending.background[0].known, pending.background[0].reserved),
                (700, 11300)
            );
            review(d.path(), pending.preview_id, true).unwrap();
            assert_eq!(disposable(&c), Ok(true));
            continue;
        }
        let update=match bad {
            "time"=>"UPDATE jobs SET payload_json=json_set(payload_json,'$.carriedAt','bad') WHERE id='est'",
            "tokens"=>"UPDATE jobs SET payload_json=json_set(payload_json,'$.carriedTokens','11300') WHERE id='est'",
            "known"=>"UPDATE jobs SET payload_json=json_set(payload_json,'$.carriedKnown',0) WHERE id='est'",
            "account"=>"INSERT INTO github_accounts(id,login,token_ref,connection_status) VALUES('other','second','none','disconnected');
                UPDATE jobs SET account_id='other' WHERE id='est'",
            "amount"=>"UPDATE ai_jobs SET input_tokens=11999 WHERE id='j'",
            _=>unreachable!(),
        };
        c.execute_batch(update).unwrap();
        assert!(review(d.path(), None, false).is_err(), "{bad}");
        assert!(disposable(&c).is_err(), "{bad}");
    }
}

mod attempts;
mod window;
