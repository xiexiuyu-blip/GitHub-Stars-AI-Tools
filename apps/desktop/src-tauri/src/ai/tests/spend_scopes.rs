use super::*;

#[test]
fn r2_one_loopback_receipt_survives_failed_settlement_and_two_reopens() {
    use crate::spend_guard::{ledger, testing::Dir};
    let dir = Dir::new();
    dir.control(r#"{"onDemandDailyBudgetTokens":20000}"#);
    let db = rusqlite::Connection::open(dir.path()).unwrap();
    db.execute("DELETE FROM github_accounts", []).unwrap();
    db.execute_batch("CREATE TRIGGER fail_settlement BEFORE UPDATE OF settled_at ON ai_spend_requests BEGIN SELECT RAISE(ABORT,'fixture'); END").unwrap();
    let server = CountingServer::start(vec![Reply::Full(
        "200 OK",
        r#"{"choices":[{"message":{"content":"结果"}}],"usage":{"prompt_tokens":700,"completion_tokens":300}}"#,
    )]);
    {
        let _scope = dir.use_in_this_thread();
        assert!(complete_solve_rerank(
            &loopback_config(server.url.clone()),
            &prompt_of_1000_tokens()
        )
        .is_err());
    }
    assert_eq!(server.finish().len(), 1);
    assert_eq!(dir.row("SELECT 'original',count(*),sum(reserved_tokens) FROM ai_spend_requests WHERE sent_at IS NOT NULL"), ("original".into(), 1, 10000));
    assert!(ledger::recover(dir.path()).is_err());
    db.execute_batch("DROP TRIGGER fail_settlement").unwrap();
    drop(db);
    for _ in 0..2 {
        ledger::recover(dir.path()).unwrap();
        let snap = ledger::snapshot(dir.path()).unwrap();
        assert_eq!(
            (
                snap.on_demand_used,
                snap.on_demand_reserved,
                snap.total24h,
                snap.rerank_remaining
            ),
            (1000, 0, 1000, 9000)
        );
        assert_eq!(
            dir.row(
                "SELECT status,input_tokens,output_tokens FROM ai_spend_requests WHERE estimated=0"
            ),
            ("succeeded".into(), 700, 300)
        );
    }
}

#[test]
fn r1_physical_rerank_at_exact_input_and_last_slot() {
    use crate::spend_guard::{ledger, testing::Dir};
    let dir = Dir::new();
    dir.control(r#"{"paused":true,"dailyBudgetTokens":0,"onDemandDailyBudgetTokens":20000}"#);
    let barrier = std::sync::Barrier::new(2);
    let run = |input: usize| {
        let _scope = dir.use_in_this_thread();
        let server = CountingServer::start(vec![Reply::Full("200 OK", SPEND_REPLY)]);
        let result =
            complete_solve_rerank(&loopback_config(server.url.clone()), &"测".repeat(input));
        (result.is_ok(), server.finish().len())
    };
    for input in [5905, 6000] {
        assert_eq!(run(input), (false, 0));
    }
    let both = std::thread::scope(|s| {
        let compete = || {
            barrier.wait();
            run(5904)
        };
        let other = s.spawn(compete);
        [compete(), other.join().unwrap()]
    });
    assert_eq!(both.iter().filter(|r| **r == (true, 1)).count(), 1);
    assert_eq!(both.iter().filter(|r| **r == (false, 0)).count(), 1);
    assert_eq!(
        dir.row("SELECT status,reserved_tokens,input_tokens+output_tokens FROM ai_spend_requests"),
        ("succeeded".into(), 10000, 750)
    );
    assert_eq!(ledger::snapshot(dir.path()).unwrap().total24h, 750);
}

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
