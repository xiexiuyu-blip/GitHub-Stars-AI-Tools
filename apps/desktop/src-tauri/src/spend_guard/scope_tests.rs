use super::{ledger, policy, testing::Dir};
use crate::jobs;
use rusqlite::Connection;
use std::sync::{Arc, Barrier};

#[test]
fn r2_unknown_is_neither_paid_nor_in_flight_and_late_receipt_is_first_writer_wins() {
    let d = Dir::new();
    d.control(r#"{"onDemandDailyBudgetTokens":20000}"#);
    let now = jobs::now_db_time();
    let id = ledger::reserve(d.path(), &now, "solve-rerank", 10000).unwrap();
    ledger::send(d.path(), &id, &now).unwrap();
    let probe = ledger::reserve(d.path(), &now, "probe", 37).unwrap();
    ledger::send(d.path(), &probe, &now).unwrap();
    let snapshot = || serde_json::to_value(ledger::snapshot(d.path()).unwrap()).unwrap();
    let s = snapshot();
    assert_eq!(
        (
            s["onDemandReserved"].as_u64(),
            s["rerankReserved"].as_u64(),
            s["probeReserved"].as_u64()
        ),
        (Some(10000), Some(10000), Some(37))
    );
    ledger::finish(d.path(), &id, &now, 10000, 0, false, true).unwrap();
    ledger::recover(d.path()).unwrap();
    for (scope, amount) in [("onDemand", 10000), ("rerank", 10000), ("probe", 37)] {
        let s = snapshot();
        assert_eq!(s[format!("{scope}Reserved")], 0);
        assert_eq!(s[format!("{scope}Pending")], amount);
    }
    assert_eq!(snapshot()["total24h"], 0);
    assert_eq!(snapshot()["onDemandRemaining"], 10000);
    assert!(ledger::reserve(d.path(), &now, "solve-rerank", 1).is_err());
    jobs::set_on_demand_budget(&jobs::queue_control_path(d.path()), 0).unwrap();
    assert_eq!(snapshot()["onDemandPending"], 10000);
    ledger::finish(d.path(), &id, &now, 700, 300, true, false).unwrap();
    ledger::finish(d.path(), &id, &now, 999, 999, true, false).unwrap();
    assert_eq!(snapshot()["onDemandPending"], 0);
    assert_eq!(snapshot()["total24h"], 1000);
    assert_eq!(d.row("SELECT status,input_tokens,output_tokens FROM ai_spend_requests WHERE usage_scope='solve-rerank'"),("cancelled".into(),700,300));
}

#[test]
fn r2_full_storage_write_failure_preserves_original_unknown_instead_of_inventing_receipt() {
    let d = Dir::new();
    d.control(r#"{"onDemandDailyBudgetTokens":20000}"#);
    let now = jobs::now_db_time();
    let id = ledger::reserve(d.path(), &now, "solve-rerank", 10000).unwrap();
    ledger::send(d.path(), &id, &now).unwrap();
    let db = Connection::open(d.path()).unwrap();
    db.execute_batch("CREATE TRIGGER no_writes BEFORE UPDATE ON ai_spend_requests BEGIN SELECT RAISE(ABORT,'fixture'); END").unwrap();
    assert!(ledger::finish(d.path(), &id, &now, 700, 300, true, false).is_err());
    assert!(ledger::recover(d.path()).is_err());
    db.execute_batch("DROP TRIGGER no_writes").unwrap();
    ledger::recover(d.path()).unwrap();
    assert_eq!(
        d.row("SELECT status,input_tokens,estimated FROM ai_spend_requests"),
        ("cancelled".into(), 10000, 1)
    );
    assert_eq!(ledger::snapshot(d.path()).unwrap().total24h, 0);
}

#[test]
fn r2_unknown_outlives_window_but_late_old_receipt_is_not_today_paid() {
    let d = Dir::new();
    d.control(r#"{"onDemandDailyBudgetTokens":20000}"#);
    let old = "2020-01-01T12:00:00.000Z";
    let id = ledger::reserve(d.path(), old, "solve-rerank", 10000).unwrap();
    ledger::send(d.path(), &id, old).unwrap();
    ledger::finish(d.path(), &id, old, 10000, 0, false, true).unwrap();
    let s = ledger::snapshot(d.path()).unwrap();
    assert_eq!(
        (
            s.on_demand_used,
            s.on_demand_pending,
            s.rerank_remaining,
            s.total24h
        ),
        (0, 10000, 0, 0)
    );
    assert!(ledger::reserve(d.path(), &jobs::now_db_time(), "solve-rerank", 1).is_err());
    ledger::finish(d.path(), &id, &jobs::now_db_time(), 700, 300, true, false).unwrap();
    let s = ledger::snapshot(d.path()).unwrap();
    assert_eq!(
        (s.on_demand_pending, s.rerank_remaining, s.total24h),
        (0, 10000, 0)
    );
}

#[test]
fn r2_unsent_legacy_release_is_free_sent_drop_is_only_pending() {
    let d = Dir::new();
    d.control(r#"{"dailyBudgetTokens":20000}"#);
    let _scope = d.use_in_this_thread();
    for sent in [false, true] {
        let p = super::check_before_request(&"测".repeat(37)).unwrap();
        if sent {
            super::before_send().unwrap();
        }
        drop(p);
        let s = ledger::snapshot(d.path()).unwrap();
        assert_eq!(
            (s.background_used, s.background_reserved, s.total24h),
            (0, 0, 0)
        );
        assert_eq!(s.background_pending, if sent { 37 } else { 0 });
    }
}

#[test]
fn r2_recovery_respects_callers_transaction() {
    let d = Dir::new();
    let now = jobs::now_db_time();
    let id = ledger::reserve(d.path(), &now, "probe", 37).unwrap();
    ledger::send(d.path(), &id, &now).unwrap();
    let mut c = Connection::open(d.path()).unwrap();
    c.execute_batch("BEGIN IMMEDIATE").unwrap();
    ledger::recover_in_connection(&mut c).unwrap();
    assert_eq!(
        c.query_row("SELECT estimated FROM ai_spend_requests", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    c.execute_batch("ROLLBACK").unwrap();
    let s = ledger::snapshot(d.path()).unwrap();
    assert_eq!((s.probe_reserved, s.probe_pending, s.total24h), (37, 0, 0));
}

#[test]
fn r2_legacy_real_receipt_replays_without_promoting_earlier_estimates() {
    let d = Dir::new();
    d.control(r#"{"dailyBudgetTokens":100000}"#);
    let _scope = d.use_in_this_thread();
    let db = Connection::open(d.path()).unwrap();
    let permit = super::check_before_request(&"字".repeat(500)).unwrap();
    super::before_send().unwrap();
    super::account_failed_attempt();
    super::before_send().unwrap();
    db.execute_batch("CREATE TRIGGER no_charge BEFORE UPDATE OF input_tokens ON ai_jobs BEGIN SELECT RAISE(ABORT,'fixture'); END").unwrap();
    assert!(super::record_after_request("fixture", "fixture", "p", "c", Some((700, 300))).is_err());
    drop(permit);
    db.execute_batch("DROP TRIGGER no_charge").unwrap();
    for _ in 0..2 {
        jobs::recover_running_jobs(&db, &jobs::now_db_time()).unwrap();
        let s = ledger::snapshot(d.path()).unwrap();
        assert_eq!(
            (
                s.background_used,
                s.background_reserved,
                s.background_pending,
                s.total24h
            ),
            (1000, 0, 500, 1000)
        );
    }
    assert_eq!(
        d.row("SELECT status,input_tokens,output_tokens FROM ai_jobs"),
        ("succeeded".into(), 1200, 300)
    );
}

#[test]
fn r2_rolling_window_for_background_and_legacy_rerank_matches_interactive() {
    let d = Dir::new();
    d.control(r#"{"dailyBudgetTokens":20000,"onDemandDailyBudgetTokens":20000}"#);
    let initial = "2026-01-01T12:00:00.000Z";
    super::record_at_tagged(
        d.path(),
        initial,
        "old",
        "test",
        3000,
        0,
        super::SOLVE_RERANK_TAG,
    )
    .unwrap();
    let id = ledger::reserve(d.path(), initial, "read", 10000).unwrap();
    ledger::send(d.path(), &id, initial).unwrap();
    ledger::finish(d.path(), &id, initial, 700, 300, true, false).unwrap();
    let c = Connection::open(d.path()).unwrap();
    let ctl = jobs::read_control(&jobs::queue_control_path(d.path()));
    let probe = ledger::reserve(d.path(), initial, "probe", 37).unwrap();
    ledger::send(d.path(), &probe, initial).unwrap();
    ledger::finish(d.path(), &probe, initial, 37, 0, false, true).unwrap();
    for (age, legacy, new) in [(86340, 3000, 1000), (86400, 0, 0), (86460, 0, 0)] {
        let now = jobs::shift_db_time(initial, age).unwrap();
        let cutoff = jobs::shift_db_time(&now, -jobs::DAY_SECS).unwrap();
        assert_eq!(jobs::daily_tokens_used(&c, &ctl, &now).unwrap(), legacy);
        assert_eq!(jobs::tokens_used_since(&c, &cutoff).unwrap(), legacy);
        assert_eq!(
            super::rerank_tokens_used_since(&c, &cutoff).unwrap(),
            legacy
        );
        assert_eq!(ledger::usage(&c, &cutoff, "").unwrap().used, new);
        let snap = ledger::snapshot_with_clock(d.path(), || now.clone()).unwrap();
        assert_eq!(
            (snap.legacy24h, snap.on_demand_used, snap.total24h),
            (legacy as u64, new, legacy as u64 + new)
        );
        assert_eq!(snap.on_demand_remaining, 20000 - legacy as u64 - new);
        assert_eq!(snap.background_remaining, 20000 - legacy as u64);
        assert_eq!(snap.rerank_remaining, 10000 - legacy as u64);
        let attempt = ledger::reserve(d.path(), &now, "search", 20000);
        assert_eq!(
            (snap.probe_pending, snap.probe24h, snap.probe_reserved),
            (37, 0, 0)
        );
        assert_eq!(attempt.is_ok(), age >= 86400);
        if let Ok(id) = attempt {
            ledger::finish(d.path(), &id, &now, 0, 0, false, false).unwrap();
        }
    }
}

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
    let pending_snap = ledger::snapshot(d.path()).unwrap();
    assert_eq!(
        (
            pending_snap.on_demand_reserved,
            pending_snap.on_demand_pending,
            pending_snap.total24h
        ),
        (4000, 5000, 0)
    );
    c.execute_batch("DROP TRIGGER fail_settle").unwrap();
    ledger::recover(d.path()).unwrap();
    ledger::recover(d.path()).unwrap();
    assert!(ledger::send(d.path(), &pending, &now).is_err());
    assert!(ledger::send(d.path(), &sent, &now).is_err());
    let summary = ledger::snapshot(d.path()).unwrap();
    assert_eq!(
        (
            summary.on_demand_used,
            summary.on_demand_reserved,
            summary.on_demand_pending
        ),
        (1000, 0, 0)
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
    for invalid in [1, 3999, 4000, 19999, 2_000_001, u64::MAX] {
        assert!(jobs::set_on_demand_budget(&path, invalid).is_err());
        assert_eq!(read().on_demand_limit, 0);
    }
    for valid in [
        20000, 20001, 50000, 100000, 200000, 300000, 600000, 1000000, 2000000, 0,
    ] {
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
