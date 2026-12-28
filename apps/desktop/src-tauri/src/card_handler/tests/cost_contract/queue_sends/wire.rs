//! 通过本机 HTTP 在服务端读完 POST 后精确插入取消，覆盖真实解析、队列授权和重开。
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::Duration;

const CUT: &str = r#"{"choices":[{"message":{"content":""},"finish_reason":"length"}],"usage":{"prompt_tokens":700,"completion_tokens":300}}"#;

fn exercise(first_cut: bool, cancel: bool, status: u16) -> (u64, u64, String) {
    let (db, job) = daily(&format!("wire-{first_cut}-{cancel}-{status}"), 100000);
    seed_catalog(&db.open());
    insert_readme(&db.open(), "acct:90");
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let handler = RepoCardHandler::new(Arc::new(move || {
        Ok(AiRequestConfig {
            base_url: Some(url.clone()),
            api_key: String::new(),
            ..ok_config()
        })
    }));
    let path = db.path().to_owned();
    let id = job.id.clone();
    let sends = if first_cut { 2 } else { 1 };
    let receiver = std::thread::spawn(move || {
        server.set_nonblocking(true).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        for n in 1..=sends {
            let mut socket = loop {
                match server.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(2))
                    }
                    Err(e) => panic!("第 {n} 次请求未收到，{e}"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut lines = reader.by_ref().lines();
            assert!(lines.next().unwrap().unwrap().starts_with("POST "));
            let size = lines
                .map(Result::unwrap)
                .take_while(|s| !s.is_empty())
                .find_map(|s| {
                    s.to_ascii_lowercase()
                        .strip_prefix("content-length:")?
                        .trim()
                        .parse::<usize>()
                        .ok()
                })
                .unwrap();
            for line in reader.by_ref().lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            assert!((1..=1024 * 1024).contains(&size));
            let mut data = vec![0; size];
            reader.read_exact(&mut data).unwrap();
            assert!(serde_json::from_slice::<Value>(&data).unwrap()["messages"].is_array());
            if n == sends && cancel {
                let c = Connection::open(&path).unwrap();
                assert_eq!(c.execute("UPDATE ai_jobs SET status='cancelled',finished_at=updated_at WHERE id=?1 AND status='running'",[&id]).unwrap(),1);
            }
            let code = if n < sends { 200 } else { status };
            if code == 0 {
                continue;
            }
            let body = if code == 200 { CUT } else { "{}" };
            write!(socket,"HTTP/1.1 {code} Response\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let result = handler.run(&job, db.path());
    receiver.join().unwrap();
    assert!(result.is_err(), "{result:?}");
    let c = db.open();
    assert_eq!(cell_i64(&c,"SELECT json_extract(payload_json,'$.seq') FROM jobs WHERE idempotency_key GLOB 'spend-claim:v1:*'"),sends);
    let now = jobs::now_db_time();
    let last_estimate=cell_i64(&c,"SELECT json_extract(payload_json,'$.estimate') FROM jobs WHERE idempotency_key GLOB 'spend-claim:v1:*'") as u64;
    let result_again = result.clone();
    assert_eq!(
        jobs::finish_job(db.path(), &job, &now, result, 0.).unwrap(),
        !cancel
    );
    assert!(!jobs::finish_job(db.path(), &job, &now, result_again, 0.).unwrap());
    let snapshot = || {
        let s = crate::spend_guard::ledger::snapshot(db.path()).unwrap();
        assert_eq!(s.background_reserved, 0);
        let state = c
            .query_row("SELECT status FROM ai_jobs WHERE id=?1", [&job.id], |r| {
                r.get::<_, String>(0)
            })
            .unwrap();
        (s.background_used, s.background_pending, state)
    };
    let current = snapshot();
    println!("cut={first_cut} cancel={cancel} code={status} sends={sends} snapshot={current:?} last={last_estimate}");
    if matches!(status, 0 | 408 | 503) {
        assert_eq!(current.1, last_estimate.max(12000 - current.0));
        assert!(claim(&db).is_none());
    }
    for _ in 0..2 {
        jobs::recover_running_jobs(&db.open(), &now).unwrap();
        crate::spend_guard::ledger::recover(db.path()).unwrap();
        assert_eq!(snapshot(), current);
    }
    current
}

#[test]
fn v231_wire_truncated_charges_are_known_even_if_the_second_call_fails() {
    let lost = exercise(true, false, 0);
    assert_eq!((lost.0, lost.2), (1000, "failed".into()));
    assert_eq!(exercise(true, false, 200), (2000, 0, "failed".into()));
    for code in [400, 401, 429] {
        let result = exercise(true, false, code);
        assert_eq!((result.0, result.1), (1000, 0));
    }
}
#[test]
fn v231_wire_cancel_only_releases_conclusive_rejection() {
    for cut in [false, true] {
        let expected = if cut { 1000 } else { 0 };
        for code in [0, 408, 503] {
            let lost = exercise(cut, true, code);
            assert_eq!((lost.0, lost.2), (expected, "cancelled".into()));
            assert!(lost.1 > 0);
        }
        for code in [429, 401, 403, 400, 402, 404, 422] {
            assert_eq!(exercise(cut, true, code), (expected, 0, "cancelled".into()));
        }
    }
}
