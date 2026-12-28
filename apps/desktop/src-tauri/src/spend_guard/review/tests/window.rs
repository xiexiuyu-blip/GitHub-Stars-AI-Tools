use super::*;

fn single(d: &Dir, scope: &str, at: &str, receipt: Receipt) -> String {
    let id = ledger::reserve(d.path(), at, scope, 10000).unwrap();
    ledger::send(d.path(), &id, at).unwrap();
    ledger::partial(
        d.path(),
        &id,
        &jobs::shift_db_time(at, 30).unwrap(),
        receipt,
        10000,
    )
    .unwrap();
    id
}

#[test]
fn b070_partial_window_never_converts_known_back_to_unknown() {
    for scope in ["read", "search", "solve-rerank", "probe"] {
        for receipt in [
            Receipt::new(Some(9500), None),
            Receipt::new(None, Some(9500)),
        ] {
            let d = fixture();
            let at = jobs::shift_db_time(&jobs::now_db_time(), -90000).unwrap();
            let id = single(&d, scope, &at, receipt);
            let clock = |age| {
                ledger::snapshot_with_clock(d.path(), || jobs::shift_db_time(&at, age).unwrap())
                    .unwrap()
            };
            for _ in 0..2 {
                ledger::recover(d.path()).unwrap();
                let r = review(d.path(), None, false).unwrap();
                let e = &r.on_demand[0];
                assert_eq!((e.known, e.reserved, e.within_window), (9500, 500, false));
                for age in [86399, 86400, 86401] {
                    let s = clock(age);
                    let used = if age < 86400 { 9500 } else { 0 };
                    println!("scope={scope} age={age} total={} used={} pending={} remaining={} probe={}/{}",s.total24h,s.on_demand_used,s.on_demand_pending,s.on_demand_remaining,s.probe24h,s.probe_pending);
                    assert_eq!(s.total24h, used);
                    if scope == "probe" {
                        assert_eq!(
                            (
                                s.probe24h,
                                s.probe_pending,
                                s.on_demand_remaining,
                                s.on_demand_pending
                            ),
                            (used, 500, 60000, 0)
                        );
                    } else {
                        assert_eq!(
                            (s.on_demand_used, s.on_demand_pending, s.on_demand_remaining),
                            (used, 500, 59500 - used)
                        );
                    }
                    if scope == "solve-rerank" {
                        assert_eq!(
                            (s.rerank_used, s.rerank_pending, s.rerank_remaining),
                            (used, 500, 29500 - used)
                        );
                    }
                }
            }
            review(d.path(), Some(preview(&d)), true).unwrap();
            let s = clock(86400);
            assert_eq!(
                (
                    s.total24h,
                    s.on_demand_pending,
                    s.on_demand_carried,
                    s.probe_pending,
                    s.on_demand_remaining
                ),
                (0, 0, 0, 0, 60000)
            );
            for n in [9700, 1] {
                ledger::finish(d.path(), &id, &jobs::now_db_time(), n, 2, true, false).unwrap();
                assert_eq!(clock(86399).total24h, 9702);
                assert_eq!(clock(86400).total24h, 0);
            }
            let db = Connection::open(d.path()).unwrap();
            let original: u64 = db
                .query_row("SELECT reserved_tokens FROM ai_spend_requests", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(original, 10000);
        }
    }
}

#[test]
fn b070_pre_send_authorization_uses_the_same_remaining_balance() {
    for (scope, headroom) in [("search", 59500), ("read", 59500), ("solve-rerank", 29500)] {
        let d = fixture();
        single(&d, scope, OLD, Receipt::new(Some(9500), None));
        let boundary = jobs::shift_db_time(OLD, 86400).unwrap();
        let before = jobs::shift_db_time(OLD, 86399).unwrap();
        assert!(ledger::reserve(d.path(), &before, scope, headroom).is_err());
        assert!(ledger::reserve(d.path(), &boundary, scope, headroom + 1).is_err());
        let id = ledger::reserve(d.path(), &boundary, scope, headroom).unwrap();
        // 预留后的额度调整仍要在发前生效，拒绝时不能把原预留标为已发送。
        d.control(r#"{"dailyBudgetTokens":60000,"onDemandDailyBudgetTokens":40000}"#);
        assert!(ledger::send(d.path(), &id, &boundary).is_err());
        d.control(r#"{"dailyBudgetTokens":60000,"onDemandDailyBudgetTokens":60000}"#);
        ledger::send(d.path(), &id, &boundary).unwrap();
        assert!(ledger::reserve(d.path(), &boundary, scope, 1).is_err());
    }
}

#[test]
fn b070_missing_or_malformed_times_and_staged_receipts_never_free_credit() {
    for change in [
        "sent_at=NULL",
        "sent_at='2026-01-01'",
        "sent_at='2026-02-30T00:00:00.000Z'",
        "reserved_at='!'",
        "input_tokens=9900",
        "settled_at='bad'",
        "settled_at=NULL",
        "settled_at=reserved_at,sent_at='2026-01-02T00:00:00.000Z'",
    ] {
        let d = fixture();
        single(&d, "read", OLD, Receipt::new(Some(9500), None));
        let c = Connection::open(d.path()).unwrap();
        c.execute_batch(&format!("UPDATE ai_spend_requests SET {change}"))
            .unwrap();
        let s = ledger::snapshot(d.path()).unwrap();
        assert_eq!(s.on_demand_remaining, 50000, "{change}");
        assert_eq!(s.on_demand_pending, 10000, "{change}");
        assert!(review(d.path(), None, false).is_err(), "{change}");
        assert!(disposable(&c).is_err(), "{change}");
    }
}

#[test]
fn b070_no_receipt_double_zero_and_uncarried_late_actual_are_distinct() {
    let d = fixture();
    for (amount, estimated) in [(10000, true), (0, false)] {
        let id = ledger::reserve(d.path(), OLD, "search", 10000).unwrap();
        ledger::send(d.path(), &id, OLD).unwrap();
        ledger::finish(d.path(), &id, OLD, amount, 0, true, estimated).unwrap();
    }
    let id = single(&d, "read", OLD, Receipt::new(None, Some(9500)));
    ledger::recover(d.path()).unwrap();
    let s = ledger::snapshot(d.path()).unwrap();
    assert_eq!((s.on_demand_used, s.on_demand_pending), (0, 10500));
    let r = review(d.path(), None, false).unwrap();
    assert_eq!(r.on_demand.len(), 2);
    for n in [9600, 9900] {
        ledger::finish(d.path(), &id, &jobs::now_db_time(), n, 1, true, false).unwrap();
        let s = ledger::snapshot(d.path()).unwrap();
        assert_eq!(
            (s.on_demand_used, s.on_demand_pending, s.on_demand_remaining),
            (0, 10000, 50000)
        );
    }
    assert!(review(d.path(), r.preview_id, true).is_err());
    assert_eq!(
        Connection::open(d.path())
            .unwrap()
            .query_row(
                "SELECT input_tokens FROM ai_spend_requests WHERE request_id=?1",
                [id],
                |r| r.get::<_, u64>(0)
            )
            .unwrap(),
        9600
    );
}
