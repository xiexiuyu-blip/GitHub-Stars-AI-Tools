use super::*;
use crate::http_fixture::TlsFixture;
fn fixture(server: &TlsFixture, url: &Url) -> Result<Route, Failure> {
    let host = url.domain().unwrap();
    let client = server
        .trust(builder())
        .resolve(host, server.addr())
        .build()
        .unwrap();
    Ok(Route {
        host: host.to_owned(),
        client,
        at: Instant::now(),
        proxy: None,
        peers: vec![server.addr()],
    })
}

#[test]
fn proxy_never_pins_dns_and_direct_rejects_mixed_sets() {
    assert!(addresses(true, || panic!("代理不应本地解析"))
        .unwrap()
        .is_empty());
    let public = "140.82.112.3:443".parse().unwrap();
    assert_eq!(addresses(false, || Ok(vec![public])).unwrap(), vec![public]);
    for raw in [
        "127.0.0.1:443",
        "[::1]:443",
        "10.0.0.1:443",
        "140.82.112.3:80",
        "169.254.169.254:443",
    ] {
        assert!(addresses(false, || Ok(vec![public, raw.parse().unwrap()])).is_err());
    }
}

#[test]
fn bounded_tls_rejects_unrelated_hop_and_never_leaks_api_headers() {
    let start = Instant::now();
    let server = TlsFixture::new(|req| {
        if req.contains("private.png") {
            return b"HTTP/1.1 302 Found\r\nLocation: https://elsewhere.invalid/private.png\r\nContent-Length: 0\r\n\r\n".to_vec();
        }
        b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 4\r\n\r\nDATA".to_vec()
    });
    let api = Url::parse("https://api.github.com/repos/test/project").unwrap();
    let mut bound = fixture(&server, &api).unwrap();
    send(&bound, api.clone(), true, Some("fixture-only"), None).unwrap();
    bound.peers.clear();
    assert!(send(&bound, api, true, None, None).is_err());
    for path in ["preview.png", "private.png"] {
        let url = Url::parse(&format!(
            "https://raw.githubusercontent.com/test/project/trunk/{path}"
        ))
        .unwrap();
        let response = image_with(url, |u| fixture(&server, u));
        assert_eq!(response.is_ok(), path == "preview.png");
    }
    let requests = server.requests();
    assert_eq!(requests.len(), 4);
    assert!(requests[0]
        .to_ascii_lowercase()
        .contains("authorization: bearer fixture-only"));
    for request in &requests[2..] {
        use reqwest::header::{AUTHORIZATION, COOKIE, REFERER};
        for field in [AUTHORIZATION, REFERER, COOKIE] {
            assert!(!request
                .to_ascii_lowercase()
                .contains(&format!("{}:", field.as_str())));
        }
    }
    println!(
        "reading TLS connections={} requests={} elapsed={:?}",
        requests.len(),
        requests.len(),
        start.elapsed()
    );
}
