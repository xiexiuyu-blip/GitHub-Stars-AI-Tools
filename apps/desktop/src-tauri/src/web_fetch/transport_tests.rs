use super::*;
use crate::http_fixture::TlsFixture;
use reqwest::blocking::{Client, ClientBuilder};
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, OnceLock};

const API: &str = "api.github.com";
const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";

fn local_builder(fixture: &TlsFixture) -> ClientBuilder {
    let addr = fixture.addr();
    assert!(addr.ip().is_loopback());
    // 保留 URL、Host 和 TLS 主机名；所有夹具域名只连回环服务。
    fixture.trust(
        Client::builder()
            .resolve(API, addr)
            .resolve("inbox.test", addr)
            .resolve("localhost", addr),
    )
}

fn get(
    fixture: &TlsFixture,
    url: &str,
    headers: &[(&str, &str)],
) -> Result<HttpResponse, FetchError> {
    ReqwestFetcher::get_with_builder(local_builder(fixture), url, headers)
}

fn redirect(location: &str) -> Vec<u8> {
    format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_bytes()
}

fn check_redirect(target_authority: impl FnOnce(SocketAddr) -> String) {
    // 绑定随机端口后才能得知跨端口用例的目标地址。
    let authority = Arc::new(OnceLock::<String>::new());
    let destination = Arc::clone(&authority);
    let fixture = TlsFixture::new(move |request: &str| {
        if request.starts_with("GET /start?fixture-query ") {
            redirect(&format!(
                "https://{}/last",
                destination.get().expect("已绑定端口")
            ))
        } else {
            b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 3\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_vec()
        }
    });
    let target = target_authority(fixture.addr());
    authority.set(target.clone()).expect("唯一目标");

    let response = get(
        &fixture,
        "https://api.github.com/start?fixture-query",
        &[("aUtHoRiZaTiOn", "Bearer fixture-only")],
    )
    .expect("完成两次 HTTPS 请求");
    assert_eq!(response.status, 429);
    assert_eq!(response.body, "ok");
    assert!(response
        .headers
        .contains(&("retry-after".to_owned(), "3".to_owned())));
    assert!(response.headers.iter().all(|(name, _)| name != "location"));

    let requests = fixture.requests();
    assert_eq!(requests.len(), 2);
    let first = requests[0].to_ascii_lowercase();
    let last = requests[1].to_ascii_lowercase();
    assert!(first.starts_with("get /start?fixture-query "));
    assert!(first.lines().any(|line| line == "host: api.github.com"));
    assert!(first
        .lines()
        .any(|line| line == "authorization: bearer fixture-only"));
    assert!(last.starts_with("get /last "));
    let expected_host = format!("host: {target}");
    assert!(last.lines().any(|line| line == expected_host));
    assert!(!last.contains("\r\nauthorization:"));
    assert!(!last.contains("fixture-only"));
    assert!(!last.contains("fixture-query"));
}

#[test]
fn https_redirect_drops_auth_across_hosts() {
    check_redirect(|_| "localhost".to_owned());
}

#[test]
fn https_redirect_drops_auth_across_ports() {
    check_redirect(|addr| format!("api.github.com:{}", addr.port()));
}

#[test]
fn https_rejects_proxy_auth_wrong_origin_and_embedded_credentials() {
    const WITH_USERINFO: &str = "https://reader:example@inbox.test/blocked";
    let fixture = TlsFixture::new(|_| redirect(WITH_USERINFO));
    let other_port = format!("https://api.github.com:{}/", fixture.addr().port());
    let denied = "不允许向此地址发送认证信息";
    for (url, header, message) in [
        ("https://api.github.com/", "pRoXy-AuThOrIzAtIoN", denied),
        ("https://localhost/", "aUtHoRiZaTiOn", denied),
        (other_port.as_str(), "aUtHoRiZaTiOn", denied),
        (WITH_USERINFO, "Accept", "联网地址无效"),
    ] {
        let err = get(&fixture, url, &[(header, "fixture-only")]).expect_err("初始地址或头无效");
        assert_eq!(err, FetchError::other(message));
    }
    assert!(fixture.requests().is_empty());

    let err = get(&fixture, "https://inbox.test/start", &[]).expect_err("重定向地址不能带凭据");
    assert_eq!(err, FetchError::other("联网失败"));
    assert_eq!(fixture.requests().len(), 1, "不能连接带凭据的下一跳");
}

#[test]
fn https_follows_five_redirects_but_never_sends_the_sixth() {
    let fixture = TlsFixture::new(|request: &str| {
        let remaining = request
            .split_ascii_whitespace()
            .nth(1)
            .expect("请求目标")
            .strip_prefix('/')
            .expect("绝对路径")
            .parse::<u8>()
            .expect("剩余跳数");
        if remaining == 0 {
            OK.to_vec()
        } else {
            redirect(&format!("/{}", remaining - 1))
        }
    });
    assert_eq!(
        get(&fixture, "https://api.github.com/5", &[])
            .expect("正好五跳")
            .body,
        "ok"
    );
    assert_eq!(fixture.requests().len(), 6);
    let err = get(&fixture, "https://api.github.com/6", &[]).expect_err("超过五跳");
    assert_eq!(err, FetchError::other("联网失败"));
    let requests = fixture.requests();
    assert_eq!(requests.len(), 12);
    assert!(requests.last().expect("最后一跳").starts_with("GET /1 "));
}

#[test]
fn https_body_limit_utf8_and_short_read_keep_distinct_redacted_errors() {
    let fixture = TlsFixture::new(|request: &str| {
        if request.starts_with("GET /large ") {
            let mut bytes = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
            bytes.resize(bytes.len() + MAX_BODY_BYTES as usize + 1, b'a');
            bytes
        } else if request.starts_with("GET /encoding ") {
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=iso-8859-1\r\nContent-Length: 1\r\nConnection: close\r\n\r\n\xff".to_vec()
        } else {
            b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\nConnection: close\r\n\r\nshort".to_vec()
        }
    });
    for (path, expected) in [
        ("large", FetchError::other("响应内容过大")),
        ("encoding", FetchError::other("响应不是 UTF-8")),
        ("short", FetchError::network()),
    ] {
        let url = format!("https://api.github.com/{path}");
        let err = get(&fixture, &url, &[]).expect_err("拒绝异常正文");
        assert_eq!(err, expected);
    }
}

#[test]
fn refused_connection_is_network_without_url_or_headers() {
    let fixture = TlsFixture::new(|_: &str| OK.to_vec());
    let listener = TcpListener::bind("127.0.0.1:0").expect("本地端口");
    let builder = local_builder(&fixture).resolve(API, listener.local_addr().expect("本地地址"));
    drop(listener);
    let err = ReqwestFetcher::get_with_builder(
        builder,
        "https://api.github.com/private-path?fixture-query",
        &[("Authorization", "Bearer fixture-only")],
    )
    .expect_err("本地端口已关闭");
    assert_eq!(err, FetchError::network());
}
