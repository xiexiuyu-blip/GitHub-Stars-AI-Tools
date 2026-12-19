use super::{NoticeResult, INVALID_MANIFEST};
use reqwest::{header, Client, ClientBuilder, StatusCode};
use std::{
    future::Future,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use tokio::sync::OnceCell;
use url::Url;

#[cfg(test)]
mod tests;

const DEADLINE: Duration = Duration::from_secs(6);
const MAX_BYTES: usize = 16 * 1024;
const NETWORK: &str = "无法连接更新来源，请检查网络后重试。";
const TIMED_OUT: &str = "检查更新超时，请稍后再试。";
const RATE_LIMITED: &str = "检查过于频繁，请稍后再试。";
const UNAVAILABLE: &str = "更新来源暂不可用，请稍后再试。";

pub(super) type Pending = OnceCell<NoticeResult<Vec<u8>>>;

// 仅共享重叠的读取，不持久化成功或失败；手动重查不受上次结果影响。
#[derive(Default)]
pub(super) struct Flight(pub(super) Mutex<Weak<Pending>>);

impl Flight {
    pub(super) async fn run<F, Fut>(&self, fetch: F) -> NoticeResult<Vec<u8>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = NoticeResult<Vec<u8>>>,
    {
        let pending = {
            let mut slot = self.0.lock().map_err(|_| UNAVAILABLE)?;
            if let Some(active) = slot.upgrade() {
                active
            } else {
                let active = Arc::new(OnceCell::new());
                *slot = Arc::downgrade(&active);
                active
            }
        };
        pending.get_or_init(fetch).await.clone()
    }
}

pub(super) fn public_addresses(
    answers: impl Iterator<Item = SocketAddr>,
) -> NoticeResult<Vec<SocketAddr>> {
    let mut pinned = Vec::new();
    for address in answers {
        let ip = address.ip();
        // 收集器允许 fake-IP 代理；匿名更新检查只直连真实公网，不接受过渡或保留网段。
        let routable = match ip {
            IpAddr::V4(v4) => !matches!(v4.octets(), [198, 18 | 19, _, _]),
            IpAddr::V6(v6) => {
                let [a, b, ..] = v6.segments();
                a & 0xe000 == 0x2000
                    && !(a == 0x2001 && b < 0x200)
                    && a != 0x2002
                    && !(a == 0x3fff && b < 0x1000)
            }
        };
        if !routable
            || crate::capture::ip_is_blocked(ip)
            || address.port() != 443
            || pinned.len() >= 32
        {
            return Err(UNAVAILABLE);
        }
        pinned.push(address);
    }
    if pinned.is_empty() {
        Err(UNAVAILABLE)
    } else {
        Ok(pinned)
    }
}

fn client_builder() -> ClientBuilder {
    Client::builder()
        .https_only(true)
        .proxy(reqwest::Proxy::custom(|_| None::<Url>))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_gzip()
        .no_deflate()
        .no_brotli()
        .no_zstd()
}

fn network_error(err: reqwest::Error) -> &'static str {
    if err.is_timeout() {
        TIMED_OUT
    } else {
        NETWORK
    }
}

async fn read_resolved(
    url: &Url,
    builder: ClientBuilder,
    addresses: impl Future<Output = NoticeResult<Vec<SocketAddr>>>,
    budget: Duration,
) -> NoticeResult<Vec<u8>> {
    tokio::time::timeout(budget, async {
        let host = url.host_str().ok_or(UNAVAILABLE)?;
        let pinned = addresses.await?;
        // 域名仍参与 TLS 校验；连接只用此次已核准的地址，不再交给 DNS。
        let client = builder
            .resolve_to_addrs(host, &pinned)
            .build()
            .map_err(|_| UNAVAILABLE)?;
        let mut response = client
            .get(url.clone())
            .header(header::ACCEPT, "application/json")
            .header(header::ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(network_error)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::TOO_MANY_REQUESTS => return Err(RATE_LIMITED),
            _ => return Err(UNAVAILABLE),
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_BYTES as u64)
            || response
                .headers()
                .get_all(header::CONTENT_ENCODING)
                .iter()
                .any(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"))
        {
            return Err(INVALID_MANIFEST);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(network_error)? {
            if chunk.len() > MAX_BYTES - bytes.len() {
                return Err(INVALID_MANIFEST);
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    })
    .await
    .map_err(|_| TIMED_OUT)?
}

pub(super) async fn read(url: Url) -> NoticeResult<Vec<u8>> {
    static FLIGHT: Flight = Flight(Mutex::new(Weak::new()));
    FLIGHT
        .run(|| async {
            let host = url.host_str().ok_or(UNAVAILABLE)?;
            let addresses = async {
                let answers = tokio::net::lookup_host((host, 443))
                    .await
                    .map_err(|_| NETWORK)?;
                public_addresses(answers)
            };
            read_resolved(&url, client_builder(), addresses, DEADLINE).await
        })
        .await
}
