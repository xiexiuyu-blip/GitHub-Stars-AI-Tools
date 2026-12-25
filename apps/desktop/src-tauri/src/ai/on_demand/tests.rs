use super::*;
use crate::{
    jobs,
    spend_guard::{ledger, testing::Dir},
};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
};

#[test]
fn read_guard_rechecks_before_send_one_charge_even_after_cancel_or_malformed_reply() {
    let d = Dir::new();
    let _scope = d.use_in_this_thread();
    let control = jobs::queue_control_path(d.path());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let config = AiRequestConfig {
        provider: "openai-compatible".into(),
        model: "local".into(),
        api_key: String::new(),
        base_url: Some(format!("http://{}/v1", listener.local_addr().unwrap())),
    };
    let call = |check: &dyn Fn() -> Result<(), String>| {
        ask(&config, Demand::Read, "rules", "public", 4000, check)
    };
    assert!(call(&|| Ok(())).is_err());
    jobs::set_on_demand_budget(&control, 20_000).unwrap();
    let checks = AtomicUsize::new(0);
    assert!(call(&|| if checks.fetch_add(1, SeqCst) > 0 {
        Err("暂停".into())
    } else {
        Ok(())
    })
    .is_err());
    assert_eq!(ledger::snapshot(d.path()).unwrap().on_demand_reserved, 0);
    assert!(spend_guard::solve_rerank(|| call(&|| Ok(()))).is_err());
    let listen = std::thread::spawn(move || {
        for text in ["ok", ""] {
            let (mut io, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            let mut req = String::new();
            while !req.contains("public") {
                let n = io.read(&mut buf).unwrap();
                assert!(n > 0);
                req.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
            assert!(req.contains("rules") && req.contains("4000"));
            let body=serde_json::json!({"choices":[{"message":{"content":text}}],"usage":{"prompt_tokens":200,"completion_tokens":301}}).to_string();
            write!(io,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
    });
    assert_eq!(call(&|| Ok(())).unwrap(), "ok");
    assert!(call(&|| Ok(())).is_err());
    listen.join().unwrap();
    let s = ledger::snapshot(d.path()).unwrap();
    assert_eq!(s.on_demand_used, 1002);
    assert_eq!(s.on_demand_reserved, 0);
    assert_eq!(s.rerank_used, 0);
    let conn = crate::v2_ops::open_db(d.path()).unwrap();
    assert_eq!(conn.query_row("SELECT count(*) FROM ai_spend_requests WHERE usage_scope='read' AND sent_at IS NOT NULL AND settled_at IS NOT NULL",[],|row|row.get::<_,usize>(0)).unwrap(),2);
    assert!(spend_guard::on_demand(&"中".repeat(20_000), Demand::Read, 4000).is_err());
}

#[test]
fn search_guard_rechecks_before_send_one_charge_even_after_cancel_or_malformed_reply() {
    let d = Dir::new();
    let _scope = d.use_in_this_thread();
    let control = jobs::queue_control_path(d.path());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let config = AiRequestConfig {
        provider: "openai-compatible".into(),
        model: "local".into(),
        api_key: String::new(),
        base_url: Some(format!("http://{}/v1", listener.local_addr().unwrap())),
    };
    let call = |check: &dyn Fn() -> Result<(), String>| {
        ask(&config, Demand::Search, "rules", "public", 4000, check)
    };
    assert!(call(&|| Ok(())).is_err());
    jobs::set_on_demand_budget(&control, 20_000).unwrap();
    let checks = AtomicUsize::new(0);
    assert!(call(&|| if checks.fetch_add(1, SeqCst) > 0 {
        Err("暂停".into())
    } else {
        Ok(())
    })
    .is_err());
    assert_eq!(ledger::snapshot(d.path()).unwrap().on_demand_reserved, 0);
    assert!(spend_guard::solve_rerank(|| call(&|| Ok(()))).is_err());
    let listen = std::thread::spawn(move || {
        for text in ["ok", ""] {
            let (mut io, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            let mut req = String::new();
            while !req.contains("public") {
                let n = io.read(&mut buf).unwrap();
                assert!(n > 0);
                req.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
            assert!(req.contains("rules") && req.contains("4000"));
            let body=serde_json::json!({"choices":[{"message":{"content":text}}],"usage":{"prompt_tokens":200,"completion_tokens":301}}).to_string();
            write!(io,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
    });
    assert_eq!(call(&|| Ok(())).unwrap(), "ok");
    assert!(call(&|| Ok(())).is_err());
    listen.join().unwrap();
    let s = ledger::snapshot(d.path()).unwrap();
    assert_eq!(s.on_demand_used, 1002);
    assert_eq!(s.on_demand_reserved, 0);
    assert_eq!(s.rerank_used, 0);
    let conn = crate::v2_ops::open_db(d.path()).unwrap();
    assert_eq!(conn.query_row("SELECT count(*) FROM ai_spend_requests WHERE usage_scope='search' AND sent_at IS NOT NULL AND settled_at IS NOT NULL",[],|row|row.get::<_,usize>(0)).unwrap(),2);
    assert!(spend_guard::on_demand(&"中".repeat(20_000), Demand::Search, 4000).is_err());
}
