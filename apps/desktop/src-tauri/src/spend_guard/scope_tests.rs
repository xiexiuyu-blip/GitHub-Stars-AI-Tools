use super::{ledger, policy, testing::Dir};
use crate::jobs;
use rusqlite::Connection;
use std::sync::{Arc, Barrier};

#[test]
fn exact_shared_and_rerank_balances_are_device_scoped_and_atomic() {
    let d = Dir::new();
    Connection::open(d.path())
        .unwrap()
        .execute("DELETE FROM github_accounts", [])
        .unwrap();
    d.control(r#"{"paused":true,"dailyBudgetTokens":0,"onDemandDailyBudgetTokens":20000}"#);
    let now = jobs::now_db_time();
    let id = ledger::reserve(d.path(), &now, "read", 10000).unwrap();
    ledger::send(d.path(), &id, &now).unwrap();
    ledger::finish(d.path(), &id, &now, 7000, 3000, true, false).unwrap();
    let start = Arc::new(Barrier::new(2));
    let ids = std::thread::scope(|s| {
        ["solve-rerank", "search"]
            .map(|scope| {
                let start = start.clone();
                let now = &now;
                let d = &d;
                s.spawn(move || {
                    start.wait();
                    ledger::reserve(d.path(), now, scope, 10000)
                })
            })
            .map(|h| h.join().unwrap())
    });
    assert_eq!(ids.iter().filter(|v| v.is_ok()).count(), 1);
    let snapshot = ledger::snapshot(d.path()).unwrap();
    assert_eq!(
        (
            snapshot.on_demand_used,
            snapshot.on_demand_reserved,
            snapshot.on_demand_remaining
        ),
        (10000, 10000, 0)
    );
    assert_eq!(
        (
            snapshot.total24h,
            snapshot.background_limit,
            snapshot.queued
        ),
        (10000, 0, 0)
    );
    let open = ids.into_iter().find_map(Result::ok).unwrap();
    jobs::set_all_paid_paused(&jobs::queue_control_path(d.path()), true).unwrap();
    assert_eq!(
        ledger::send(d.path(), &open, &now).unwrap_err(),
        policy::GLOBAL
    );
    ledger::finish(d.path(), &open, &now, 0, 0, false, false).unwrap();
    assert_eq!(ledger::snapshot(d.path()).unwrap().on_demand_reserved, 0);
    assert_eq!(
        ledger::reserve(d.path(), &now, "probe", 33).unwrap_err(),
        policy::GLOBAL_PROBE
    );
}

#[test]
fn cancelled_late_and_duplicate_receipts_replace_only_their_own_estimate() {
    let d = Dir::new();
    let now = "2026-01-02T00:00:00.000Z";
    d.control(r#"{"onDemandDailyBudgetTokens":50000}"#);
    let id = ledger::reserve(d.path(), now, "solve-rerank", 10000).unwrap();
    ledger::send(d.path(), &id, now).unwrap();
    ledger::finish(d.path(), &id, now, 10000, 0, false, true).unwrap();
    ledger::finish(d.path(), &id, now, 700, 300, true, false).unwrap();
    ledger::finish(d.path(), &id, now, 1200, 1, true, false).unwrap();
    assert_eq!(
        d.row("SELECT status,input_tokens,output_tokens FROM ai_spend_requests"),
        ("cancelled".into(), 700, 300)
    );
    let c = Connection::open(d.path()).unwrap();
    for (seconds, expected) in [(86340, 1000), (86400, 0), (86460, 0)] {
        let time = jobs::shift_db_time(now, seconds).unwrap();
        assert_eq!(
            ledger::usage(
                &c,
                &jobs::shift_db_time(&time, -jobs::DAY_SECS).unwrap(),
                ""
            )
            .unwrap()
            .used,
            expected
        );
    }
    assert!(ledger::finish(Dir::new().path(), &id, now, 1, 1, true, false).is_err());
}

#[test]
fn startup_releases_unsent_but_keeps_unknown_sent_and_rejects_another_send() {
    let d = Dir::new();
    d.control(r#"{"onDemandDailyBudgetTokens":50000}"#);
    let now = jobs::now_db_time();
    let pending = ledger::reserve(d.path(), &now, "search", 4000).unwrap();
    let sent = ledger::reserve(d.path(), &now, "read", 5000).unwrap();
    ledger::send(d.path(), &sent, &now).unwrap();
    let c = Connection::open(d.path()).unwrap();
    c.execute_batch("CREATE TRIGGER fail_settle BEFORE UPDATE OF settled_at ON ai_spend_requests BEGIN SELECT raise(ABORT,'test'); END").unwrap();
    assert!(ledger::finish(d.path(), &sent, &now, 700, 300, true, false).is_err());
    assert_eq!(ledger::snapshot(d.path()).unwrap().on_demand_reserved, 9000);
    c.execute_batch("DROP TRIGGER fail_settle").unwrap();
    ledger::recover(d.path()).unwrap();
    ledger::recover(d.path()).unwrap();
    assert!(ledger::send(d.path(), &pending, &now).is_err());
    assert!(ledger::send(d.path(), &sent, &now).is_err());
    let summary = ledger::snapshot(d.path()).unwrap();
    assert_eq!(
        (summary.on_demand_used, summary.on_demand_reserved),
        (5000, 0)
    );
    ledger::finish(d.path(), &sent, &now, 700, 300, true, false).unwrap();
    assert_eq!(ledger::snapshot(d.path()).unwrap().total24h, 1000);
}

#[test]
fn control_budget_boundaries_and_corruption_are_fail_closed() {
    let dir = Dir::new();
    let path = jobs::queue_control_path(dir.path());
    dir.control(r#"{"dailyBudgetTokens":600000,"paused":true,"unknown":{"keep":1}}"#);
    let read = || ledger::snapshot(dir.path()).unwrap();
    assert_eq!(read().on_demand_limit, 0);
    for invalid in [1, 3999, 2_000_001, u64::MAX] {
        assert!(jobs::set_on_demand_budget(&path, invalid).is_err());
        assert_eq!(read().on_demand_limit, 0);
    }
    for valid in [4000, 50000, 200000, 600000, 2000000, 0] {
        jobs::set_on_demand_budget(&path, valid).unwrap();
        let snap = read();
        assert_eq!(
            (snap.on_demand_limit, snap.background_limit, snap.paused),
            (valid, 600000, true)
        );
        assert_eq!(snap.rerank_limit, (valid / 2).min(300000));
    }
    let content: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(content["unknown"]["keep"], 1);
    for bad in [
        "",
        "{",
        "[]",
        r#"{"pauseAllPaidAi":0}"#,
        r#"{"onDemandDailyBudgetTokens":3999}"#,
        r#"{"dailyBudgetTokens":"600000"}"#,
    ] {
        dir.control(bad);
        assert_eq!(
            ledger::reserve(dir.path(), &jobs::now_db_time(), "probe", 32).unwrap_err(),
            policy::UNCERTAIN
        );
        assert!(ledger::snapshot(dir.path()).is_err());
    }
}

#[test]
fn old_rerank_debits_two_limits_but_appears_once_in_total() {
    let dir = Dir::new();
    dir.control(r#"{"dailyBudgetTokens":50000,"onDemandDailyBudgetTokens":50000}"#);
    let now = jobs::now_db_time();
    super::record_at_tagged(
        dir.path(),
        &now,
        "old",
        "test",
        24000,
        1000,
        super::SOLVE_RERANK_TAG,
    )
    .unwrap();
    let snap = ledger::snapshot(dir.path()).unwrap();
    assert_eq!(
        (
            snap.legacy24h,
            snap.total24h,
            snap.rerank_remaining,
            snap.on_demand_remaining,
            snap.background_remaining
        ),
        (25000, 25000, 0, 25000, 25000)
    );
    assert!(ledger::reserve(dir.path(), &now, "solve-rerank", 1).is_err());
    assert!(ledger::reserve(dir.path(), &now, "search", 25000).is_ok());
}
