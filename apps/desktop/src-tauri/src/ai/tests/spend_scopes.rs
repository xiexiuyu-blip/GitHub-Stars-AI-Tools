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

#[test]
fn v231_demand_receipt_distinguishes_zero_partial_and_disconnect() {
    use crate::spend_guard::{ledger, testing::Dir, Demand};
    let mut actual = vec![];
    for reply in [
        Reply::Full(
            "200 OK",
            r#"{"choices":[{"message":{"content":"ok"}}],"usage":{"prompt_tokens":0,"completion_tokens":3}}"#,
        ),
        Reply::Full(
            "200 OK",
            r#"{"choices":[{"message":{"content":"ok"}}],"usage":{"completion_tokens":3}}"#,
        ),
        Reply::Full(
            "200 OK",
            r#"{"choices":[{"message":{"content":"ok"}}],"usage":{"prompt_tokens":0,"completion_tokens":0}}"#,
        ),
        Reply::Full("200 OK", r#"{"choices":[{"message":{"content":"ok"}}]}"#),
        Reply::HangUp,
        Reply::Truncated("200 OK", "{"),
        Reply::Full("401 Unauthorized", "{}"),
    ] {
        let d = Dir::new();
        let _scope = d.use_in_this_thread();
        d.control(r#"{"onDemandDailyBudgetTokens":20000}"#);
        let server = CountingServer::start(vec![reply]);
        let cfg = loopback_config(server.url.clone());
        let _ = on_demand::ask(&cfg, Demand::Read, "rules", "public", 4000, &|| Ok(()));
        assert_eq!(server.finish().len(), 1);
        let s = ledger::snapshot(d.path()).unwrap();
        assert_eq!(s.on_demand_reserved, 0);
        let (_, flag, count) = d.row("SELECT 'receipt',estimated,count(*) FROM ai_spend_requests");
        assert_eq!(count, 1);
        ledger::recover(d.path()).unwrap();
        let again = ledger::snapshot(d.path()).unwrap();
        assert_eq!(
            (s.on_demand_used, s.on_demand_pending),
            (again.on_demand_used, again.on_demand_pending)
        );
        actual.push((s.on_demand_used, s.on_demand_pending, flag));
    }
    println!("demand explicit, partial, zero, absent, hangup, truncated, rejected {actual:?}");
    assert_eq!(
        actual,
        [
            (3, 0, 0),
            (3, 9997, 1),
            (0, 0, 0),
            (0, 10000, 1),
            (0, 10000, 1),
            (0, 10000, 1),
            (0, 0, 0)
        ]
    );
}

#[test]
fn v231_demand_zero_and_single_sided_usage_survive_the_second_write_failing() {
    use crate::spend_guard::{ledger, testing::Dir, Demand};
    for (anthropic, text, known, pending) in [
        (
            false,
            r#"{"choices":[{"message":{"content":"a"}}],"usage":{"prompt_tokens":0,"completion_tokens":0}}"#,
            0,
            0,
        ),
        (
            true,
            r#"{"content":[{"text":"b","type":"text"}],"usage":{"input_tokens":0,"output_tokens":0}}"#,
            0,
            0,
        ),
        (
            true,
            r#"{"content":[{"text":"c","type":"text"}],"usage":{"output_tokens":3}}"#,
            3,
            9997,
        ),
        (
            true,
            r#"{"content":[{"text":"d","type":"text"}],"usage":{"input_tokens":0,"output_tokens":3}}"#,
            3,
            0,
        ),
        (
            false,
            r#"{"choices":[],"usage":{"prompt_tokens":-3,"completion_tokens":4}}"#,
            4,
            9996,
        ),
    ] {
        let d = Dir::new();
        let _scope = d.use_in_this_thread();
        d.control(r#"{"onDemandDailyBudgetTokens":20000}"#);
        let c = rusqlite::Connection::open(d.path()).unwrap();
        c.execute_batch("CREATE TRIGGER fail_second BEFORE UPDATE OF settled_at ON ai_spend_requests BEGIN SELECT RAISE(ABORT,'blocked');END").unwrap();
        let server = CountingServer::start(vec![Reply::Full("200 OK", text)]);
        let cfg = if anthropic {
            anthropic_loopback_config(server.url.clone())
        } else {
            loopback_config(server.url.clone())
        };
        assert!(on_demand::ask(&cfg, Demand::Search, "rules", "public", 4000, &|| Ok(())).is_err());
        assert_eq!(server.finish().len(), 1);
        assert!(crate::spend_guard::review::review(d.path(), None, false).is_err());
        c.execute_batch("DROP TRIGGER fail_second").unwrap();
        for _ in 0..2 {
            ledger::recover(d.path()).unwrap();
            let s = ledger::snapshot(d.path()).unwrap();
            assert_eq!(
                (s.on_demand_used, s.on_demand_pending, s.on_demand_reserved),
                (known, pending, 0)
            );
        }
    }
}

#[test]
fn v231_final_stream_usage_distinguishes_zero_and_incomplete_summary() {
    for (anthropic,text,paid,held) in [
        (false,"data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: {\"choices\":[],\"usage\":{\"prompt_tokens\":0,\"completion_tokens\":0}}\n\n",0,0),
        (true,"data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":3,\"output_tokens\":0}}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"ok\"}}\n\n",3,3997),
        (true,"data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":3}}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"ok\"}}\n\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":8}}\n\n",11,0),
    ]{
        let d=crate::spend_guard::testing::Dir::new();
        d.control(SPEND_BUDGET);let _scope=d.use_in_this_thread();
        let server=CountingServer::start(vec![Reply::Full("200 OK",text)]);
        let got=if anthropic{request_anthropic_streaming(&anthropic_loopback_config(server.url.clone()),&prompt_of_1000_tokens(),1024,"test",&mut |_,_,_,_,_|{})}else{ask_streaming(server.url.clone())};
        assert_eq!(got.unwrap(),"ok");assert_eq!(server.finish().len(),1);
        let s=crate::spend_guard::ledger::snapshot(d.path()).unwrap();
        assert_eq!((s.background_used,s.background_pending),(paid,held));
    }
}

#[test]
fn v231_queued_malformed_content_preserves_structured_receipt_not_error_text() {
    for (anthropic, body, input, output, truncated) in [
        (
            false,
            r#"{"choices":[{"finish_reason":"length"}],"usage":{"prompt_tokens":70,"completion_tokens":12}}"#,
            Some(70),
            Some(12),
            true,
        ),
        (
            false,
            r#"{"choices":[{"finish_reason":"length"}],"usage":{"completion_tokens":3}}"#,
            None,
            Some(3),
            true,
        ),
        (
            true,
            r#"{"content":[],"usage":{"input_tokens":70,"output_tokens":0}}"#,
            Some(70),
            Some(0),
            false,
        ),
        (
            false,
            r#"{"choices":[{"finish_reason":"stop 结束原因 length 这次输出了 400 token"}],"usage":{"completion_tokens":0}}"#,
            None,
            Some(0),
            false,
        ),
    ] {
        let server = CountingServer::start(vec![Reply::Full("200 OK", body)]);
        let cfg = if anthropic {
            anthropic_loopback_config(server.url.clone())
        } else {
            loopback_config(server.url.clone())
        };
        let error = card_chat::chat_json(&cfg, "s", "u", 4096, &|| Ok(())).unwrap_err();
        assert_eq!(server.finish().len(), 1);
        assert_eq!(
            error.kind,
            card_chat::ChatErrorKind::Received {
                usage: Receipt::new(input, output),
                truncated
            }
        );
    }
}

#[test]
fn v231_reopen_broken_stream_keeps_every_observed_receipt_once() {
    use crate::spend_guard::{ledger, testing::Dir};
    macro_rules! frames {
        ($($event:literal),+) => {{
            const GOOD: &str=concat!($("data: ",$event,"\n\n",)+);
            const BAD: &str=concat!($("data: ",$event,"\n\n",)+ "data: {bad}\n\n");
            [Reply::Full("200 OK",BAD),Reply::Truncated("200 OK",GOOD)]
        }};
    }
    let mut results = vec![];
    for (anthropic, replies, paid, pending) in [
        (
            true,
            frames!(
                r#"{"type":"message_start","message":{"usage":{"input_tokens":3,"output_tokens":0}}}"#
            ),
            3,
            3997,
        ),
        (
            true,
            frames!(
                r#"{"type":"message_start","message":{"usage":{"input_tokens":3}}}"#,
                r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":8}}"#
            ),
            11,
            0,
        ),
        (
            false,
            frames!(r#"{"choices":[],"usage":{"prompt_tokens":3}}"#),
            3,
            3997,
        ),
        (
            false,
            frames!(r#"{"choices":[],"usage":{"prompt_tokens":3,"completion_tokens":8}}"#),
            11,
            0,
        ),
        (
            false,
            frames!(r#"{"choices":[],"usage":{"prompt_tokens":0,"completion_tokens":0}}"#),
            0,
            0,
        ),
    ] {
        for reply in replies {
            let truncated = matches!(reply, Reply::Truncated(..));
            let d = Dir::new();
            d.control(SPEND_BUDGET);
            let scope = d.use_in_this_thread();
            let server = CountingServer::start(vec![reply]);
            let got = if anthropic {
                request_anthropic_streaming(
                    &anthropic_loopback_config(server.url.clone()),
                    &prompt_of_1000_tokens(),
                    1024,
                    "test",
                    &mut |_, _, _, _, _| {},
                )
            } else {
                ask_streaming(server.url.clone())
            };
            let message = got.unwrap_err();
            assert!(
                message.contains(if truncated {
                    "读取失败"
                } else {
                    "解析失败"
                }),
                "{message}"
            );
            assert_eq!(server.finish().len(), 1);
            drop(scope);
            let snapshot = || {
                let s = ledger::snapshot(d.path()).unwrap();
                (
                    s.background_used,
                    s.background_pending,
                    s.background_reserved,
                    s.total24h,
                )
            };
            let actual = snapshot();
            for _ in 0..2 {
                ledger::recover(d.path()).unwrap();
                assert_eq!(snapshot(), actual);
            }
            println!("broken stream anthropic={anthropic} truncated={truncated} totals={actual:?}");
            results.push((actual, (paid, pending, 0, paid)));
        }
    }
    for (actual, expected) in results {
        assert_eq!(actual, expected);
    }
}
