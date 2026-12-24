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
