use super::super::transport::public_addresses;
use super::*;
use hyper_util::client::proxy::matcher::Matcher;
use reqwest::{header, Client, Proxy};
use std::net::SocketAddr;

// 只有固定的更新域名兼容 TUN。先检查整批的端口和长度，再逐条筛选并固定连接地址。
fn direct_addresses(host: &str, mut answers: Vec<SocketAddr>) -> NoticeResult<Vec<SocketAddr>> {
    if !matches!(
        host,
        "api.github.com"
            | "github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
    ) || answers.len() > 32
        || answers.iter().any(|addr| addr.port() != 443)
    {
        return Err(ERROR);
    }
    answers.retain(|addr| {
        matches!(addr.ip(), std::net::IpAddr::V4(ip) if matches!(ip.octets(), [198, 18 | 19, _, _]))
            || public_addresses(std::iter::once(*addr)).is_ok()
    });
    if answers.is_empty() {
        return Err(ERROR);
    }
    Ok(answers)
}

async fn route<F, T>(host: &str, proxy: Option<String>, resolve: F) -> NoticeResult<Client>
where
    F: FnOnce() -> T,
    T: std::future::Future<Output = NoticeResult<Vec<SocketAddr>>>,
{
    let mut builder = Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(6))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_gzip()
        .no_deflate()
        .no_brotli()
        .no_zstd();
    if let Some(proxy) = proxy {
        builder = builder.proxy(Proxy::https(proxy).map_err(|_| ERROR)?);
    } else {
        let answers = direct_addresses(host, resolve().await?)?;
        builder = builder
            .proxy(Proxy::custom(|_| None::<Url>))
            .resolve_to_addrs(host, &answers);
    }
    builder.build().map_err(|_| ERROR)
}

fn system_proxy(url: &Url) -> NoticeResult<Option<String>> {
    let dst = url.as_str().parse().map_err(|_| ERROR)?;
    // 保留访达的 SystemConfiguration 和 Windows 的 HKCU 静态代理；逐目标选路。
    Ok(Matcher::from_system()
        .intercept(&dst)
        .map(|p| p.uri().to_string()))
}

pub(super) async fn send(q: Query) -> NoticeResult<Reply> {
    send_with_lookup(q, |host| async move {
        Ok(tokio::net::lookup_host((host, 443))
            .await
            .map_err(|_| ERROR)?
            .take(33)
            .collect())
    })
    .await
}

async fn send_with_lookup<F, T>(q: Query, lookup: F) -> NoticeResult<Reply>
where
    F: FnOnce(String) -> T,
    T: Future<Output = NoticeResult<Vec<SocketAddr>>>,
{
    let host = q.url.domain().ok_or(ERROR)?;
    let proxy = system_proxy(&q.url)?;
    let client = tokio::time::timeout(
        Duration::from_secs(3),
        route(host, proxy, || lookup(host.to_owned())),
    )
    .await
    .map_err(|_| ERROR)??;
    let mut req = if q.kind == Kind::Head {
        client.head(q.url)
    } else {
        client.get(q.url)
    };
    if q.kind == Kind::Releases {
        // 用 GitHub 英文发布状态判断 Pre-release/Draft，不依赖用户系统语言。
        req = req
            .header(header::ACCEPT, "text/html")
            .header(header::ACCEPT_LANGUAGE, "en");
    }
    if let Some(tag) = q.etag {
        req = req.header(header::IF_NONE_MATCH, tag)
    }
    if q.kind == Kind::Byte {
        req = req.header(header::RANGE, "bytes=0-0")
    }
    let mut resp = req
        .header(header::USER_AGENT, "Fox-Stars-Lab")
        .header(header::ACCEPT_ENCODING, "identity")
        .send()
        .await
        .map_err(|_| ERROR)?;
    let code = resp.status().as_u16();
    let h = |name| {
        resp.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    };
    let mut r = Reply {
        code,
        location: h(header::LOCATION),
        etag: h(header::ETAG),
        size: h(header::CONTENT_LENGTH).parse().ok(),
        media: h(header::CONTENT_TYPE),
        range: h(header::CONTENT_RANGE),
        body: vec![],
    };
    if (200..300).contains(&code)
        && resp.headers().contains_key(header::CONTENT_ENCODING)
        && h(header::CONTENT_ENCODING) != "identity"
    {
        return Err(ERROR);
    }
    let limit = match (q.kind, code) {
        (Kind::List | Kind::Releases, 200) => q.body_limit,
        (Kind::Byte, 206) => 1,
        _ => return Ok(r),
    };
    if r.size.is_some_and(|n| n > limit as u64) {
        return Err(requests::INCOMPLETE_BODY);
    }
    while let Some(chunk) = resp.chunk().await.map_err(|_| requests::INCOMPLETE_BODY)? {
        if chunk.len() > limit - r.body.len() {
            return Err(requests::INCOMPLETE_BODY);
        }
        r.body.extend_from_slice(&chunk);
    }
    Ok(r)
}

#[test]
fn proxy_connect_uses_hostname_without_resolving_target() {
    #[cfg(all(windows, target_arch = "x86_64"))]
    if std::env::var_os("FSL_WIN01_PROXY_PHASE").is_some() {
        hosted_proxy::check_static_proxy();
    }
    use std::io::{Read, Write};
    for domain in [
        "api.github.com",
        "github.com",
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
    ] {
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", proxy.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let (mut conn, _) = proxy.accept().unwrap();
            let mut b = [0; 2048];
            let n = conn.read(&mut b).unwrap();
            conn.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
            String::from_utf8_lossy(&b[..n]).to_string()
        });
        tauri::async_runtime::block_on(async {
            let client = route(domain, Some(url), || async {
                panic!("代理路径不能查询目标地址")
            })
            .await
            .unwrap();
            assert!(client
                .get(format!("https://{domain}/"))
                .send()
                .await
                .is_err());
        });
        let req = worker.join().unwrap();
        assert!(req.starts_with(&format!("CONNECT {domain}:443 ")));
        assert!(!req.to_lowercase().contains("authorization"));
    }
}

#[test]
fn direct_and_tun_addresses() {
    tauri::async_runtime::block_on(async {
        for (ip, valid) in [
            ("198.18.1.2:443", true),
            ("198.19.1.2:443", true),
            ("1.1.1.1:443", true),
            ("127.0.0.1:443", false),
            ("10.0.0.1:443", false),
        ] {
            assert_eq!(
                route("github.com", None, || async {
                    Ok(vec![ip.parse().unwrap()])
                })
                .await
                .is_ok(),
                valid
            );
        }
    });
}

#[cfg(test)]
mod dual_stack;
#[cfg(test)]
#[cfg(all(windows, target_arch = "x86_64"))]
mod hosted_proxy;
