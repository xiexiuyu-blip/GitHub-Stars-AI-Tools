use super::super::{
    evaluate,
    tests::{fixture_key, manifest, FIXTURE, FIXTURE_URL},
    Mode,
};
use super::*;
use serde_json::json;
use tauri::async_runtime::block_on;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const BUDGET: Duration = Duration::from_secs(3);

/// 真实套接字，只绑定回环。保留方法、路径、头与请求体；不运行安装器或 updater。
struct Stub {
    url: url::Url,
    address: SocketAddr,
    log: Arc<Mutex<Vec<String>>>,
    server: tokio::task::JoinHandle<()>,
}

impl Stub {
    async fn new(head: String, body: Vec<u8>, pause: Duration) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        // 不使用生产域名；.invalid 只能经显式固定的回环地址连通。
        let url = format!("http://notice.invalid:{}/", address.port())
            .parse()
            .unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&log);
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = Vec::new();
                let mut buf = [0; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = stream.read(&mut buf).await.unwrap();
                    assert!(n > 0 && request.len() < 8192);
                    request.extend_from_slice(&buf[..n]);
                }
                seen.lock()
                    .unwrap()
                    .push(String::from_utf8(request).unwrap());
                if !head.is_empty() && stream.write_all(head.as_bytes()).await.is_ok() {
                    tokio::time::sleep(pause).await;
                    let _ = stream.write_all(&body).await;
                }
            }
        });
        Self {
            url,
            address,
            log,
            server,
        }
    }

    async fn json(body: Vec<u8>) -> Self {
        Self::new(format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()),
                  body, Duration::ZERO).await
    }

    async fn read(&self, budget: Duration) -> Result<Vec<u8>, &'static str> {
        self.read_path(self.url.path(), budget).await
    }

    async fn read_path(&self, path: &str, budget: Duration) -> Result<Vec<u8>, &'static str> {
        // 仅在测试内替换传输的协议和主机；请求路径实际来自原生层核准的地址。
        let mut local = self.url.clone();
        local.set_path(path);
        read_resolved(
            &local,
            client_builder().https_only(false),
            async { Ok(vec![self.address]) },
            budget,
        )
        .await
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.server.abort();
    }
}

#[test]
fn loopback_records_one_anonymous_get_and_only_display_fields() {
    block_on(async {
        let stub = Stub::json(manifest().to_string().into_bytes()).await;
        let notice = evaluate(
            Mode::Check,
            "macos",
            "aarch64",
            "2.2.0-fox.9",
            FIXTURE,
            |approved| {
                let stub = &stub;
                async move {
                    assert_eq!(approved.as_str(), FIXTURE_URL);
                    stub.read_path(approved.path(), BUDGET).await
                }
            },
        )
        .await
        .unwrap();
        let result = serde_json::to_value(notice).unwrap();
        assert_eq!(
            result,
            json!({"status":"available","currentVersion":"2.2.0-fox.9",
            "architecture":"aarch64","sourceKey":fixture_key(),
            "release":{"version":"2.2.0-fox.10","date":"2026-12-18","summary":"改进离线查找。"}})
        );
        let log = stub.log.lock().unwrap();
        assert_eq!(log.len(), 1);
        let (head, body) = log[0].split_once("\r\n\r\n").unwrap();
        let mut lines = head.lines();
        let request_line = lines.next().unwrap();
        assert_eq!(request_line, "GET /xiexiuyu-blip/GitHub-Stars-AI-Tools/main/releases/friends-macos/notice.json HTTP/1.1");
        let headers: std::collections::BTreeMap<_, _> = lines
            .map(|line| {
                let (key, value) = line.split_once(':').unwrap();
                (key.to_ascii_lowercase(), value.trim().to_owned())
            })
            .collect();
        assert_eq!(
            headers.keys().map(String::as_str).collect::<Vec<_>>(),
            ["accept", "accept-encoding", "host"]
        );
        assert_eq!(
            headers["host"],
            format!("notice.invalid:{}", stub.address.port())
        );
        assert_eq!(headers["accept"], "application/json");
        assert_eq!(headers["accept-encoding"], "identity");
        assert!(body.is_empty());
        println!(
            "REL02_WIRE {}",
            json!({"requests":log.len(), "requestLine":request_line,
            "headers":headers,"bodyBytes":body.len(),"result":result})
        );
    });
}

#[test]
fn offline_rate_limit_and_redirect_are_not_current_or_retried() {
    block_on(async {
        for (head, expected) in [
            ("", NETWORK),
            (
                "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nConnection: close\r\n\r\n",
                RATE_LIMITED,
            ),
            (
                "HTTP/1.1 302 Found\r\nLocation: /skip\r\nConnection: close\r\n\r\n",
                UNAVAILABLE,
            ),
            (
                "HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n",
                UNAVAILABLE,
            ),
        ] {
            let stub = Stub::new(head.to_owned(), vec![], Duration::ZERO).await;
            assert_eq!(stub.read(BUDGET).await.unwrap_err(), expected);
            assert_eq!(stub.log.lock().unwrap().len(), 1);
        }
    });
}

#[test]
fn deadline_includes_dns_and_body_and_https_is_required_in_production() {
    block_on(async {
        let stub = Stub::new(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n".into(),
            b"{}".to_vec(),
            Duration::from_secs(20),
        )
        .await;
        let timeout = Duration::from_millis(250);
        assert_eq!(
            read_resolved(&stub.url, client_builder(), std::future::pending(), timeout)
                .await
                .unwrap_err(),
            TIMED_OUT
        );
        assert!(read_resolved(
            &stub.url,
            client_builder(),
            async { Ok(vec![stub.address]) },
            BUDGET
        )
        .await
        .is_err());
        assert!(stub.log.lock().unwrap().is_empty());
        assert_eq!(stub.read(timeout).await.unwrap_err(), TIMED_OUT);
        assert_eq!(stub.log.lock().unwrap().len(), 1);
    });
}

#[test]
fn declared_chunked_and_encoded_body_limits() {
    block_on(async {
        let too_big = MAX_BYTES + 1;
        for (headers, body) in [
            (format!("Content-Length: {too_big}"), Vec::new()),
            (
                "Transfer-Encoding: chunked".to_owned(),
                format!("{too_big:x}\r\n{}\r\n0\r\n\r\n", "x".repeat(too_big)).into_bytes(),
            ),
            (
                "Content-Encoding: gzip\r\nContent-Length: 4".to_owned(),
                vec![0; 4],
            ),
        ] {
            let head = format!("HTTP/1.1 200 OK\r\n{headers}\r\nConnection: close\r\n\r\n");
            let stub = Stub::new(head, body, Duration::ZERO).await;
            assert_eq!(stub.read(BUDGET).await.unwrap_err(), INVALID_MANIFEST);
        }
        assert_eq!(
            Stub::json(vec![0; MAX_BYTES])
                .await
                .read(BUDGET)
                .await
                .unwrap()
                .len(),
            MAX_BYTES
        );
        let broken = Stub::json(vec![0xff, b'{']).await;
        assert_eq!(
            evaluate(
                Mode::Check,
                "macos",
                "aarch64",
                "2.2.0-fox.9",
                FIXTURE,
                |_| broken.read(BUDGET)
            )
            .await
            .unwrap_err(),
            INVALID_MANIFEST
        );
    });
}

#[test]
fn all_dns_answers_must_be_public_before_pinning() {
    let v4: SocketAddr = "8.8.8.8:443".parse().unwrap();
    let v6: SocketAddr = "[2606:4700:4700::1111]:443".parse().unwrap();
    assert_eq!(
        public_addresses([v4, v6].into_iter()).unwrap(),
        vec![v4, v6]
    );
    assert!(public_addresses([].into_iter()).is_err());
    for invalid in [
        "127.0.0.1:443",
        "[::1]:443",
        "192.168.1.1:443",
        "198.18.1.1:443",
        "169.254.1.2:443",
        "[fc00::1]:443",
        "[::ffff:198.18.1.1]:443",
        "[2001:db8::1]:443",
        "[2002:7f00:1::]:443",
        "[3fff::1]:443",
        "8.8.8.8:80",
    ] {
        assert!(
            public_addresses([v4, invalid.parse().unwrap()].into_iter()).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn concurrent_checks_share_a_read_and_next_manual_check_retries() {
    block_on(async {
        let flight = Arc::new(Flight::default());
        let (started, ready) = tokio::sync::oneshot::channel();
        let (resume, wait) = tokio::sync::oneshot::channel();
        let first = Arc::clone(&flight);
        let task = tokio::spawn(async move {
            first
                .run(|| async {
                    started.send(()).unwrap();
                    wait.await.unwrap();
                    Err(NETWORK)
                })
                .await
        });
        ready.await.unwrap();
        let mut second = Box::pin(flight.run(|| async { panic!("并发请求不能重复读取") }));
        // 先轮询第二次调用，确认它已在等待，而不是依赖任务调度顺序。
        assert!(tokio::time::timeout(Duration::from_millis(10), &mut second)
            .await
            .is_err());
        resume.send(()).unwrap();
        assert_eq!(task.await.unwrap().unwrap_err(), NETWORK);
        assert_eq!(second.await.unwrap_err(), NETWORK);
        assert_eq!(flight.run(|| async { Ok(vec![1]) }).await.unwrap(), [1]);
    });
}
