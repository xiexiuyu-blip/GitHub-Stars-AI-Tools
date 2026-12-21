use super::*;
use crate::http_fixture::TlsFixture;
use reqwest::header::{AUTHORIZATION, COOKIE, PROXY_AUTHORIZATION, REFERER};

#[test]
fn prepared_raw_get_has_no_authentication_or_api_headers() {
    let url = "https://gist.githubusercontent.com:443/fixture/0000/raw/snapshot.json";
    let request = raw_request(url).unwrap().build().unwrap();
    assert_eq!(request.method(), reqwest::Method::GET);
    assert_eq!(request.url().host_str(), Some("gist.githubusercontent.com"));
    assert_eq!(request.url().port_or_known_default(), Some(443));
    assert_eq!(request.url().path(), "/fixture/0000/raw/snapshot.json");
    for header in [AUTHORIZATION, PROXY_AUTHORIZATION, COOKIE, REFERER] {
        assert!(!request.headers().contains_key(header));
    }
    assert!(!request.headers().contains_key("x-github-api-version"));
    assert!(request.body().is_none());
}

#[test]
fn raw_request_refuses_other_origins_and_embedded_credentials_without_echoing_input() {
    for url in [
        "http://gist.githubusercontent.com/fixture-private",
        "https://gist.githubusercontent.com:444/fixture-private",
        "https://gist.githubusercontent.com.example.invalid/fixture-private",
        "https://api.github.com/fixture-private",
        "https://fixture-private@gist.githubusercontent.com/file",
        "https://gist.githubusercontent.com/file?fixture-private",
        "https://gist.githubusercontent.com/file#fixture-private",
        "fixture-private",
    ] {
        let err = raw_request(url).err().expect("应在构建请求前拒绝");
        assert!(!err.contains("fixture-private"));
    }
}

#[test]
fn raw_client_does_not_follow_redirects_or_return_redirect_bodies() {
    let fixture = TlsFixture::new(|_| {
        b"HTTP/1.1 302 Found\r\nLocation: /second\r\nContent-Length: 7\r\nConnection: close\r\n\r\nprivate".to_vec()
    });
    let addr = fixture.addr();
    assert!(addr.ip().is_loopback());
    let client = raw_client(fixture.trust(Client::builder().resolve("localhost", addr))).unwrap();
    // 单验生产客户端的跳转策略，不把回环加入 raw 地址白名单。
    let response = client.get("https://localhost/first").send().unwrap();
    let error = read_response(response).unwrap_err();
    assert!(error.contains("302"));
    assert!(!error.contains("private"));
    let requests = fixture.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("GET /first "));
    // 请求构造断言之外，也检查客户端最终发出的头（含客户端默认头）。
    let head = requests[0].to_ascii_lowercase();
    for header in [
        "authorization:",
        "proxy-authorization:",
        "cookie:",
        "referer:",
    ] {
        assert!(!head.lines().any(|line| line.starts_with(header)));
    }
}

#[test]
fn successful_raw_response_preserves_text_without_content_length() {
    let fixture = TlsFixture::new(|_| {
        "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"合成\":true}\n"
            .as_bytes()
            .to_vec()
    });
    let addr = fixture.addr();
    assert!(addr.ip().is_loopback());
    let client = raw_client(fixture.trust(Client::builder().resolve("localhost", addr))).unwrap();
    let response = client.get("https://localhost/file").send().unwrap();
    assert_eq!(read_response(response).unwrap(), "{\"合成\":true}\n");
}

#[test]
fn raw_body_is_complete_bounded_utf8_even_without_a_length_header() {
    assert_eq!(read_text("原文".as_bytes(), 6).unwrap(), "原文");
    assert!(read_text("原文".as_bytes(), 5).is_err());
    assert!(read_text(&[0xff][..], 1).is_err());
}
