use super::*;

#[test]
fn on_demand_and_probe_count_actual_sends_without_an_account() {
    let dir = crate::spend_guard::testing::Dir::new();
    let db = rusqlite::Connection::open(dir.path()).unwrap();
    db.execute("DELETE FROM github_accounts", []).unwrap();
    let _scope = dir.use_in_this_thread();
    for (state, allow_rerank, allow_probe) in [
        (r#"{"dailyBudgetTokens":600000}"#, false, true),
        (
            r#"{"dailyBudgetTokens":0,"onDemandDailyBudgetTokens":50000,"paused":true}"#,
            true,
            true,
        ),
        (
            r#"{"dailyBudgetTokens":600000,"onDemandDailyBudgetTokens":50000,"pauseAllPaidAi":true}"#,
            false,
            false,
        ),
        ("broken", false, false),
    ] {
        dir.control(state);
        for (probe, allowed) in [(false, allow_rerank), (true, allow_probe)] {
            let server = CountingServer::start(vec![Reply::Full("200 OK", SPEND_REPLY)]);
            let config = loopback_config(server.url.clone());
            let ok = if probe {
                crate::spend_guard::probe(|| connection_probe(&config)).is_ok()
            } else {
                complete_solve_rerank(&config, "fixture").is_ok()
            };
            let sends = server.finish().len();
            assert_eq!((ok, sends), (allowed, usize::from(allowed)));
        }
    }
    assert_eq!(dir.row("SELECT 'actual',count(*),sum(input_tokens+output_tokens) FROM ai_spend_requests WHERE account_id IS NULL AND status='succeeded'"),("actual".into(),3,2250));
    assert_eq!(
        db.query_row("SELECT count(*) FROM ai_jobs", [], |r| r.get::<_, u64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn sent_connection_probe_without_headers_keeps_one_bounded_estimate() {
    let dir = crate::spend_guard::testing::Dir::new();
    dir.control(r#"{"paused":true,"dailyBudgetTokens":0}"#);
    let _scope = dir.use_in_this_thread();
    let server = CountingServer::start(vec![Reply::Silent]);
    let cfg = loopback_config(server.url.clone());
    assert!(crate::spend_guard::probe(|| connection_probe(&cfg)).is_err());
    assert_eq!(server.finish().len(), 1);
    let (status,paid,held)=dir.row("SELECT status,input_tokens+output_tokens,reserved_tokens FROM ai_spend_requests WHERE usage_scope='probe' AND sent_at IS NOT NULL AND settled_at IS NOT NULL");
    assert_eq!(status, "cancelled");
    assert_eq!(
        held,
        crate::spend_guard::estimate_tokens("仅回复 OK。") as i64 + 32
    );
    assert_eq!(
        paid, held,
        "服务端已收到探测，未知实付不得按零结算，也不能借用精选的一万估值"
    );
    assert_eq!(
        dir.row("SELECT 'requests',count(*),sum(estimated) FROM ai_spend_requests"),
        ("requests".into(), 1, 1)
    );
}
