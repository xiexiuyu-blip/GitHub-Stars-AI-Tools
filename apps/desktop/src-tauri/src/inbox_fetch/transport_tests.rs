//! 传输契约：安全门取得公网 pin；只有测试适配层能把该 pin 换成回环套接字。
//! 请求构建、DNS 覆盖、TLS 验证、跳转策略和正文读取与生产共用，不向公网发包。

use super::*;
use crate::http_fixture::TlsFixture;
use flate2::{write::GzEncoder, Compression};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;

const A: &str = "1.1.1.1";
const B: &str = "8.8.8.8";
const V6: &str = "2606:4700:4700::1111";
const START: &str = "https://inbox.test/start";
const REDIRECT_CODES: [u16; 5] = [301, 302, 303, 307, 308];

fn ip(s: &str) -> IpAddr {
    s.parse().expect("合成 IP")
}

// 每跳必须恰好查一次预定主机；多查、少查或查错主机都会让用例失败。
struct Answers(RefCell<VecDeque<(&'static str, &'static [&'static str])>>);

impl Answers {
    fn new<const N: usize>(steps: [(&'static str, &'static [&'static str]); N]) -> Self {
        Self(RefCell::new(steps.into()))
    }

    fn exhausted(&self) {
        assert!(self.0.borrow().is_empty(), "有一跳没有重新解析");
    }
}

impl HostResolver for Answers {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, String> {
        let (expected, ips) = self.0.borrow_mut().pop_front().expect("不应再查 DNS");
        assert_eq!((host, port), (expected, 443));
        Ok(ips.iter().map(|s| ip(s)).collect())
    }
}

fn isolated() -> reqwest::blocking::ClientBuilder {
    // 即使传输的 resolve 回归，也不能因为测试中的域名去查真实 DNS。
    reqwest::blocking::Client::builder()
        .no_proxy()
        .tls_certs_only([])
        .dns_resolver(std::sync::Arc::new(NoFallbackDns))
}

fn wire(
    fixture: &TlsFixture,
    method: PageRequest,
    url: &str,
    address: IpAddr,
) -> Result<PageResponse, FetchProblem> {
    let (logical_url, public_socket) = pinned_target(url, address)?;
    assert_eq!(public_socket, SocketAddr::new(address, 443));
    assert!(fixture.addr().ip().is_loopback());
    method.send(
        fixture.trust(isolated()),
        &logical_url,
        fixture.addr(),
        method.timeout(),
    )
}

fn request_path(request: &str) -> &str {
    let target = request
        .lines()
        .next()
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .expect("应有 HTTP 请求目标");
    target.split_once('?').map_or(target, |(path, _)| path)
}

fn fields<'a>(request: &'a str, name: &str) -> Vec<&'a str> {
    request
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (field, value) = line.split_once(':')?;
            field.eq_ignore_ascii_case(name).then(|| value.trim())
        })
        .collect()
}

fn starts(f: &TlsFixture) -> Vec<String> {
    f.requests()
        .iter()
        .map(|r| r.lines().next().unwrap().to_owned())
        .collect()
}

fn gz(bytes: &[u8]) -> Vec<u8> {
    let mut z = GzEncoder::new(Vec::new(), Compression::fast());
    z.write_all(bytes).unwrap();
    z.finish().unwrap()
}

fn body_response(fields: &str, bytes: &[u8]) -> Vec<u8> {
    let mut response = format!(
        "HTTP/1.1 200 OK\r\n{fields}Content-Length: {}\r\n\r\n",
        bytes.len()
    )
    .into_bytes();
    response.extend_from_slice(bytes);
    response
}

fn redirect_response(code: u16, location: &str) -> Vec<u8> {
    format!("HTTP/1.1 {code} Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n")
        .into_bytes()
}

#[test]
fn twenty_sequential_captures_fetch_and_reopen_without_external_tools() {
    struct LoopbackPage<'a>(&'a TlsFixture);

    impl PageFetcher for LoopbackPage<'_> {
        fn get(&self, url: &str) -> Result<PageResponse, FetchProblem> {
            let dns = Answers::new([("inbox.test", &[A][..])]);
            let result = fetch_guarded(url, &dns, &|next, addr| {
                wire(self.0, PageRequest::Get, next, addr)
            });
            dns.exhausted();
            result
        }
    }

    let service = TlsFixture::new(|req| {
        let path = request_path(req);
        let html = format!("<html><title>合成文章 {path}</title><body><article><p>验证连续收集与正文保存 {path}</p></article></body></html>");
        body_response(
            "Content-Type: text/html; charset=utf-8\r\n",
            html.as_bytes(),
        )
    });
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("验收 资料库.sqlite3");
    crate::db::migrations::migrate_database(&db).unwrap();
    crate::db::migrations::insert_test_account(&db);
    for i in 0..20 {
        let path = format!("/article-{i:02}");
        let url = format!("https://inbox.test{path}");
        let receipt = crate::v2_ops::commit_capture(&db, &url, "合成推荐").unwrap();
        assert_eq!(receipt.created, 1, "{url}");
        let summary = fetch_pending(&db, &LoopbackPage(&service), None, 1).unwrap();
        assert_eq!(
            (
                summary.done,
                summary.failed,
                summary.skipped,
                summary.remaining
            ),
            (1, 0, 0, 0),
            "{url}"
        );
    }
    let conn = Connection::open(&db).unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT normalized_url, title, source_context FROM inbox_items ORDER BY normalized_url",
        )
        .unwrap();
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<Vec<(String, String, String)>, _>>()
        .unwrap();
    let requests = starts(&service);
    assert_eq!((rows.len(), requests.len()), (20, 20));
    for (i, (url, title, context)) in rows.iter().enumerate() {
        assert_eq!(url, &format!("https://inbox.test/article-{i:02}"));
        assert_eq!(title, &format!("合成文章 /article-{i:02}"));
        assert_eq!(context, "合成推荐");
        assert_eq!(requests[i], format!("GET /article-{i:02} HTTP/1.1"));
    }
}

#[test]
fn pinned_get_uses_original_tls_name_and_host_not_proxy_or_credentials() {
    let body = gz(&encoding_rs::GBK.encode("合成正文").0);
    let encoding_headers = "Content-Type: text/html; charset=gbk\r\nContent-Encoding: gzip\r\n";
    let service = TlsFixture::new(move |_| body_response(encoding_headers, &body));
    let proxy = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    proxy.set_nonblocking(true).unwrap();
    let configured = service
        .trust(isolated())
        .proxy(reqwest::Proxy::all(format!("http://{}", proxy.local_addr().unwrap())).unwrap());
    let response = PageRequest::Get
        .send(
            configured,
            &gate_request(START).unwrap(),
            service.addr(),
            PageRequest::Get.timeout(),
        )
        .unwrap();
    assert_eq!(response.body, "合成正文");
    assert_eq!(response.final_url, START);
    assert_eq!(starts(&service), ["GET /start HTTP/1.1"]);
    let req = &service.requests()[0];
    assert_eq!(fields(req, "Host"), ["inbox.test"]);
    assert_eq!(fields(req, "User-Agent"), [UA_SAFARI]);
    assert_eq!(fields(req, "Accept-Encoding"), ["gzip, deflate"]);
    for name in ["Authorization", "Cookie", "Proxy-Authorization", "Referer"] {
        assert!(fields(req, name).is_empty(), "{name}");
    }
    assert_eq!(
        proxy.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );

    // 同一回环地址，错的域名或不受信的 CA 都不能发出 HTTP 请求。
    for (builder, url) in [
        (
            service.trust(isolated()),
            "https://wrong-name.invalid/secret?private=marker",
        ),
        (isolated(), START),
    ] {
        let err = PageRequest::Get
            .send(
                builder,
                &gate_request(url).unwrap(),
                service.addr(),
                PageRequest::Get.timeout(),
            )
            .unwrap_err();
        assert_eq!(err.kind, FetchProblemKind::Fail);
        assert!(!err.message.contains("marker") && !err.message.contains("127.0.0.1"));
    }
    assert_eq!(service.requests().len(), 1);
}

#[test]
fn pinned_socket_receives_original_dns_sni_in_client_hello() {
    // HTTP Host 看不到握手名，因此让独立的回环对端记录 ClientHello；不需要证书或解密。
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let client = thread::spawn(move || {
        PageRequest::Head.send(
            isolated(),
            &gate_request(START).unwrap(),
            addr,
            Duration::from_secs(3),
        )
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(4);
    let mut peer = loop {
        match listener.accept() {
            Ok((peer, _)) => break peer,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    && !client.is_finished()
                    && std::time::Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(5));
            }
            Err(_) => panic!("没有连接固定的回环套接字"),
        }
    };
    peer.set_nonblocking(false).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut record = [0; 5];
    peer.read_exact(&mut record).unwrap();
    assert_eq!(record[0], 22, "应是 TLS 握手记录");
    let mut hello = vec![0; u16::from_be_bytes([record[3], record[4]]) as usize];
    peer.read_exact(&mut hello).unwrap();
    drop(peer);
    assert!(
        client.join().unwrap().is_err(),
        "对端没发证书，握手不能成功"
    );
    assert_eq!(hello.first(), Some(&1), "应是 ClientHello");
    // server_name 扩展：类型 0、15 字节内容、13 字节列表、host_name、10 字节域名。
    let sni = b"\x00\x00\x00\x0f\x00\x0d\x00\x00\x0ainbox.test";
    assert!(hello.windows(sni.len()).any(|part| part == sni));
}

#[test]
fn get_re_resolves_and_pins_each_of_three_redirects_to_its_own_socket() {
    let first = TlsFixture::new(|r| {
        if r.starts_with("GET /start ") {
            b"HTTP/1.1 302 Found\r\nLocation: /two\r\nSet-Cookie: sample=marker\r\nContent-Length: 0\r\n\r\n".to_vec()
        } else {
            redirect_response(307, "four")
        }
    });
    let second = TlsFixture::new(|r| {
        if r.starts_with("GET /two ") {
            redirect_response(303, "/three")
        } else {
            body_response("Content-Type: text/plain\r\n", b"done")
        }
    });
    let resolver = Answers::new([
        ("inbox.test", &[V6, A]),
        ("inbox.test", &[B]),
        ("inbox.test", &[A]),
        ("inbox.test", &[B]),
    ]);
    let response = fetch_guarded(START, &resolver, &|url, address| {
        // 对照安全门选择的实际公网地址分流；请求序列由两个独立监听端口记录。
        let fixture = if address == ip(A) {
            &first
        } else {
            assert_eq!(address, ip(B));
            &second
        };
        wire(fixture, PageRequest::Get, url, address)
    })
    .unwrap();
    resolver.exhausted();
    assert_eq!(response.final_url, "https://inbox.test/four");
    assert_eq!(response.body, "done");
    assert_eq!(
        starts(&first),
        ["GET /start HTTP/1.1", "GET /three HTTP/1.1"]
    );
    assert_eq!(starts(&second), ["GET /two HTTP/1.1", "GET /four HTTP/1.1"]);
    for req in first.requests().iter().chain(second.requests().iter()) {
        assert!(fields(req, "Cookie").is_empty());
        assert!(fields(req, "Referer").is_empty());
    }
}

#[test]
fn get_stops_before_mixed_rebinding_or_fourth_redirect() {
    let service = TlsFixture::new(|_| redirect_response(301, "/again"));
    let hop = |url: &str, address| wire(&service, PageRequest::Get, url, address);
    let rebind = Answers::new([
        ("inbox.test", &[A]),
        ("inbox.test", &[A, "::ffff:127.0.0.1"]),
    ]);
    assert_eq!(
        fetch_guarded(START, &rebind, &hop).unwrap_err(),
        FetchProblem::fail(BLOCKED_IP_REASON)
    );
    rebind.exhausted();
    assert_eq!(service.requests().len(), 1);

    let loop_dns = Answers::new([("inbox.test", &[A][..]); 4]);
    assert_eq!(
        fetch_guarded(START, &loop_dns, &hop).unwrap_err(),
        FetchProblem::fail("重定向超过 3 跳")
    );
    loop_dns.exhausted();
    assert_eq!(service.requests().len(), 1 + 4);
}

#[test]
fn all_redirect_codes_keep_get_and_head_on_the_next_request() {
    let origin = TlsFixture::new(|request| {
        let path = request_path(request);
        if path == "/next" {
            return if request.starts_with("HEAD ") {
                redirect_response(302, "https://destination.test/end")
            } else {
                body_response("Content-Type: text/plain\r\n", b"done")
            };
        }
        let code = path.trim_start_matches('/').parse().expect("合成状态码");
        redirect_response(code, "/next")
    });
    let mut expected = Vec::new();
    for code in REDIRECT_CODES {
        let start = format!("https://t.co/{code}");
        let get_dns = Answers::new([("t.co", &[A]), ("t.co", &[B])]);
        let page = fetch_guarded(&start, &get_dns, &|url, pin| {
            wire(&origin, PageRequest::Get, url, pin)
        })
        .unwrap();
        get_dns.exhausted();
        assert_eq!(page.final_url, "https://t.co/next");
        assert_eq!(page.body, "done");
        let head_dns = Answers::new([("t.co", &[A]), ("t.co", &[B]), ("destination.test", &[A])]);
        let next = resolve_short_url_guarded(&start, &head_dns, &|url, pin| {
            wire(&origin, PageRequest::Head, url, pin)
        });
        head_dns.exhausted();
        assert_eq!(next.as_deref(), Some("https://destination.test/end"));
        expected.extend([
            format!("GET /{code} HTTP/1.1"),
            "GET /next HTTP/1.1".into(),
            format!("HEAD /{code} HTTP/1.1"),
            "HEAD /next HTTP/1.1".into(),
        ]);
    }
    assert_eq!(starts(&origin), expected);
}

#[test]
fn refused_redirects_never_connect_to_the_destination_socket() {
    // 将第二个域名在传输层也指到独立的回环监听端口：即使绕过手动跳转，也不会访问真实目标。
    let sink = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    sink.set_nonblocking(true).unwrap();
    let sink_addr = sink.local_addr().unwrap();
    assert_ne!(sink_addr.port(), 443);
    for (location, expected_error, needs_dns) in [
        (
            "http://denied.test/end".to_owned(),
            FetchProblem::skip("只读取 https 链接"),
            false,
        ),
        (
            format!("https://denied.test:{}/end", sink_addr.port()),
            FetchProblem::skip("不读取非常规端口"),
            false,
        ),
        (
            "https://denied.test/end".to_owned(),
            FetchProblem::fail(BLOCKED_IP_REASON),
            true,
        ),
    ] {
        let origin = TlsFixture::new(move |request| {
            let code = request_path(request)
                .trim_start_matches('/')
                .parse()
                .expect("合成状态码");
            redirect_response(code, &location)
        });
        let mut expected_requests = Vec::new();
        for code in REDIRECT_CODES {
            let start = format!("https://t.co/{code}");
            for method in [PageRequest::Get, PageRequest::Head] {
                let dns = if needs_dns {
                    Answers::new([("t.co", &[A]), ("denied.test", &[B, "10.0.0.1"])])
                } else {
                    Answers::new([("t.co", &[A])])
                };
                let hop = |url: &str, pin| {
                    assert_eq!(url, start, "被拒的目标不得进入传输层");
                    assert_eq!(pin, ip(A));
                    let (url, _) = pinned_target(url, pin)?;
                    let response = method
                        .send(
                            origin.trust(isolated()).resolve("denied.test", sink_addr),
                            &url,
                            origin.addr(),
                            Duration::from_secs(3),
                        )
                        .expect("必须先收到起点的响应");
                    assert_eq!(response.status, code);
                    Ok(response)
                };
                match method {
                    PageRequest::Get => {
                        assert_eq!(
                            fetch_guarded(&start, &dns, &hop).unwrap_err(),
                            expected_error
                        );
                        expected_requests.push(format!("GET /{code} HTTP/1.1"));
                    }
                    PageRequest::Head => {
                        assert_eq!(resolve_short_url_guarded(&start, &dns, &hop), None);
                        expected_requests.push(format!("HEAD /{code} HTTP/1.1"));
                    }
                }
                dns.exhausted();
            }
        }
        assert_eq!(starts(&origin), expected_requests);
        assert_eq!(
            sink.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock,
            "目标不应收到 TCP 连接"
        );
    }
}

#[test]
fn short_chain_stays_head_ignores_body_and_only_resolves_final_destination() {
    let service = TlsFixture::new(|r| {
        let target = if r.starts_with("HEAD /one ") {
            "/two"
        } else if r.starts_with("HEAD /two ") {
            "/three"
        } else {
            "https://destination.test/end"
        };
        format!("HTTP/1.1 303 See Other\r\nLocation: {target}\r\nContent-Length: 99999999\r\nContent-Encoding: br\r\n\r\n").into_bytes()
    });
    let run = |resolver: &Answers| {
        resolve_short_url_guarded("https://t.co/one", resolver, &|url, address| {
            wire(&service, PageRequest::Head, url, address)
        })
    };
    for (final_ips, expected) in [
        (&[B][..], Some("https://destination.test/end")),
        (&[B, "10.0.0.1"][..], None),
    ] {
        let resolver = Answers::new([
            ("t.co", &[A]),
            ("t.co", &[B]),
            ("t.co", &[A]),
            ("destination.test", final_ips),
        ]);
        assert_eq!(run(&resolver).as_deref(), expected);
        resolver.exhausted();
    }
    let hops = [
        "HEAD /one HTTP/1.1",
        "HEAD /two HTTP/1.1",
        "HEAD /three HTTP/1.1",
    ];
    assert_eq!(starts(&service), hops.repeat(2));
    for r in service.requests() {
        assert_eq!(fields(&r, "Host"), ["t.co"]);
        assert!(fields(&r, "Accept-Encoding").is_empty());
        assert!(fields(&r, "Authorization").is_empty());
    }
}

#[test]
fn head_caps_redirects_and_headers_without_reading_a_page() {
    let service = TlsFixture::new(|r| {
        if r.starts_with("HEAD /large-header ") {
            format!(
                "HTTP/1.1 302 Found\r\nLocation: /next\r\nX-Padding: {}\r\n\r\n",
                "x".repeat(65_536)
            )
            .into_bytes()
        } else {
            b"HTTP/1.1 308 Permanent Redirect\r\nLocation: /again\r\n\r\n".to_vec()
        }
    });
    let resolver = Answers::new([("t.co", &[A][..]); 3]);
    assert_eq!(
        resolve_short_url_guarded("https://t.co/loop", &resolver, &|url, address| wire(
            &service,
            PageRequest::Head,
            url,
            address
        )),
        None
    );
    resolver.exhausted();
    assert_eq!(service.requests().len(), 3);
    let err = wire(
        &service,
        PageRequest::Head,
        "https://t.co/large-header",
        ip(A),
    )
    .unwrap_err();
    assert_eq!(err, FetchProblem::fail("响应头过长"));
}

#[test]
fn public_literals_match_the_checked_pin_and_credentials_never_reach_dns() {
    let no_dns = Answers::new([]);
    for (url, address) in [
        ("https://1.1.1.1/a", A),
        ("https://[2606:4700:4700::1111]/a", V6),
    ] {
        let result = fetch_guarded(url, &no_dns, &|logical, checked| {
            assert_eq!(checked, ip(address));
            assert_eq!(
                pinned_target(logical, checked)?.1,
                SocketAddr::new(checked, 443)
            );
            Err(FetchProblem::skip("只查 pin，不建连"))
        });
        assert_eq!(result.unwrap_err(), FetchProblem::skip("只查 pin，不建连"));
        assert!(pinned_target(url, ip(B)).is_err());
    }
    for unsafe_url in [
        "https://name:marker@inbox.test/path",
        "https://[::1]/path",
        "https://[::ffff:127.0.0.1]/path",
        "http://inbox.test/path",
        "https://inbox.test:444/path",
    ] {
        let err = fetch_guarded(unsafe_url, &no_dns, &|_, _| panic!("不应联网")).unwrap_err();
        assert!(!err.message.contains("marker") && !err.message.contains("/path"));
    }

    let service =
        TlsFixture::new(|_| redirect_response(302, "https://name:marker@inbox.test/private"));
    let resolver = Answers::new([("inbox.test", &[A])]);
    let err = fetch_guarded(START, &resolver, &|url, a| {
        wire(&service, PageRequest::Get, url, a)
    })
    .unwrap_err();
    resolver.exhausted();
    assert_eq!(err, FetchProblem::fail("链接不能带账号密码"));
    assert_eq!(service.requests().len(), 1);
}

#[test]
fn wire_size_limits_skip_declared_streamed_and_inflated_overflow() {
    let service = TlsFixture::new(|r| {
        if r.starts_with("GET /declared ") {
            return format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n",
                MAX_BODY_BYTES + 1
            )
            .into_bytes();
        }
        if r.starts_with("GET /inflated ") {
            return body_response(
                "Content-Type: text/plain\r\nContent-Encoding: gzip\r\n",
                &gz(&vec![b'a'; MAX_DECODED_BYTES + 1]),
            );
        }
        let n = MAX_BODY_BYTES + usize::from(r.starts_with("GET /overflow "));
        let mut response = format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n{n:x}\r\n").into_bytes();
        response.resize(response.len() + n, b'a');
        response.extend_from_slice(b"\r\n0\r\n\r\n");
        response
    });
    for route in ["declared", "overflow", "inflated", "exact"] {
        let resolver = Answers::new([("inbox.test", &[A])]);
        let result = fetch_guarded(
            &format!("https://inbox.test/{route}"),
            &resolver,
            &|url, a| wire(&service, PageRequest::Get, url, a),
        );
        if route == "exact" {
            assert_eq!(result.unwrap().body.len(), MAX_BODY_BYTES);
        } else {
            assert_eq!(result.unwrap_err(), too_big_problem(), "{route}");
        }
    }
}

#[test]
fn wire_coding_type_status_and_broken_stream_keep_distinct_results() {
    let service = TlsFixture::new(|r| {
        match request_path(r) {
        "/duplicate" => body_response("Content-Encoding: gzip\r\nContent-Encoding: identity\r\n", &gz(b"ok")),
        "/corrupt" => body_response("Content-Encoding: gzip\r\n", b"not gzip"),
        "/binary" => body_response("Content-Type: image/png\r\n", b"a"),
        "/truncated" => b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\na".to_vec(),
        "/status" => b"HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nContent-Length: 7\r\n\r\nmissing".to_vec(),
        _ => b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n".to_vec(),
    }
    });
    let get = |path| {
        fetch_guarded(
            &format!("https://inbox.test/{path}?sample=marker"),
            &Answers::new([("inbox.test", &[A])]),
            &|url, a| wire(&service, PageRequest::Get, url, a),
        )
    };
    assert_eq!(
        get("duplicate").unwrap_err(),
        FetchProblem::fail(BAD_ENCODING_REASON)
    );
    assert_eq!(
        get("corrupt").unwrap_err(),
        FetchProblem::fail(CORRUPT_BODY_REASON)
    );
    assert_eq!(get("binary").unwrap_err(), FetchProblem::skip("不是网页"));
    assert_eq!(
        get("truncated").unwrap_err(),
        FetchProblem::fail("网络连不上")
    );
    assert_eq!(get("status").unwrap().status, 404);
    assert_eq!(
        starts(&service),
        ["duplicate", "corrupt", "binary", "truncated", "status"]
            .map(|path| format!("GET /{path}?sample=marker HTTP/1.1"))
    );
}

#[test]
fn timeout_before_headers_is_not_a_size_or_encoding_failure() {
    let service = TlsFixture::new(|_| {
        thread::sleep(Duration::from_millis(900));
        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec()
    });
    assert_eq!(PageRequest::Get.timeout(), Duration::from_secs(10));
    assert_eq!(PageRequest::Head.timeout(), Duration::from_secs(6));
    let err = PageRequest::Get
        .send(
            service.trust(isolated()),
            &gate_request(START).unwrap(),
            service.addr(),
            Duration::from_millis(350),
        )
        .unwrap_err();
    assert_eq!(err, FetchProblem::fail("联网超时"));
    assert_eq!(
        service.requests().len(),
        1,
        "请求已经到达，等待响应头时超时"
    );
}

#[test]
fn read_timeout_after_headers_and_partial_body_is_still_a_timeout() {
    // 专测 reqwest::blocking::Response 的 Read 错误链：响应头已经到达，正文迟迟不完整。
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let (release, hold) = mpsc::channel::<()>();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut lines = BufReader::new(&stream).lines();
        for line in &mut lines {
            if line.unwrap().is_empty() {
                break;
            }
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 8\r\n\r\na")
            .unwrap();
        let _ = hold.recv_timeout(Duration::from_secs(3));
    });
    let url = url::Url::parse(&format!("http://{addr}/partial")).unwrap();
    let response = PageRequest::Get
        .start_request(
            &isolated().build().unwrap(),
            &url,
            Duration::from_millis(400),
        )
        .expect("已经读到响应头");
    let err = read_page_response(response, PageRequest::Get).unwrap_err();
    drop(release);
    server.join().unwrap();
    assert_eq!(err, FetchProblem::fail("联网超时"));
}

#[test]
fn body_progress_does_not_reset_the_request_deadline() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        stream.set_nodelay(true).unwrap();
        for line in BufReader::new(&stream).lines() {
            if line.unwrap().is_empty() {
                break;
            }
        }
        // 响应头约等 450 ms，正文的 15 次间隔合计至少 750 ms。两段各自都不到 1 秒，
        // 若收到响应头或每个字节后重新计时，本应超时的请求就会成功。
        thread::sleep(Duration::from_millis(450));
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 16\r\n\r\n")
            .unwrap();
        for _ in 0..16 {
            if stream.write_all(b"x").is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
    });
    let url = url::Url::parse(&format!("http://{addr}/progress")).unwrap();
    let mut response = PageRequest::Get
        .start_request(&isolated().build().unwrap(), &url, Duration::from_secs(1))
        .expect("已经收到响应头");
    let mut prefix = [0; 3];
    response
        .read_exact(&mut prefix)
        .expect("在截止前有连续的正文进展");
    assert_eq!(&prefix, b"xxx");
    let result = read_page_response(response, PageRequest::Get);
    server.join().unwrap();
    assert_eq!(result.unwrap_err(), FetchProblem::fail("联网超时"));
}
