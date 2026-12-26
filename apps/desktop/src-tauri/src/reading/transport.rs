//! 固定 GitHub API 和公开图片各自建池，不携带默认凭据。系统代理用目标域名 CONNECT。
use super::{media, network::Failure};
use crate::{capture, web_fetch::HttpResponse};
use hyper_util::client::proxy::matcher::Matcher;
use reqwest::{
    blocking::{Client, ClientBuilder, Response},
    header, Proxy, Url,
};
use std::{
    io::Read,
    net::{SocketAddr, ToSocketAddrs},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

const MAX_JSON: u64 = 2_000_000;
#[derive(Clone)]
struct Route {
    host: String,
    proxy: Option<String>,
    peers: Vec<SocketAddr>,
    client: Client,
    at: Instant,
}
static CLIENTS: LazyLock<Mutex<Vec<Route>>> = LazyLock::new(Default::default);

fn check(url: &Url, api: bool) -> Result<&str, Failure> {
    if url.as_str().len() > 2048
        || url.scheme() != "https"
        || url.port_or_known_default() != Some(443)
        || url.fragment().is_some()
        || capture::url_is_safe(url.as_str()).is_err()
    {
        return Err(Failure::Invalid);
    }
    let host = url.domain().ok_or(Failure::Invalid)?;
    if if api {
        host != "api.github.com"
    } else {
        !media::allowed(url)
    } {
        return Err(Failure::Invalid);
    }
    Ok(host)
}

fn addresses(
    proxy: bool,
    resolve: impl FnOnce() -> Result<Vec<SocketAddr>, Failure>,
) -> Result<Vec<SocketAddr>, Failure> {
    if proxy {
        return Ok(vec![]);
    }
    let peers = resolve()?;
    if peers.is_empty()
        || peers.len() > 32
        || peers
            .iter()
            .any(|a| a.port() != 443 || capture::ip_is_blocked(a.ip()))
    {
        return Err(Failure::Invalid);
    }
    Ok(peers)
}

fn lookup(host: String) -> Result<Vec<SocketAddr>, Failure> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .spawn(move || {
            let _ = tx.send(
                (host.as_str(), 443)
                    .to_socket_addrs()
                    .map(|a| a.take(33).collect()),
            );
        })
        .map_err(|_| Failure::Offline)?;
    rx.recv_timeout(Duration::from_secs(3))
        .map_err(|_| Failure::Offline)?
        .map_err(|_| Failure::Offline)
}

fn builder() -> ClientBuilder {
    Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .referer(false)
        .user_agent("fox-stars-lab")
}

fn route(url: &Url, api: bool) -> Result<Route, Failure> {
    let host = check(url, api)?;
    let proxy = Matcher::from_system()
        .intercept(&url.as_str().parse().map_err(|_| Failure::Invalid)?)
        .map(|m| m.uri().to_string());
    let peers = addresses(proxy.is_some(), || lookup(host.to_owned()))?;
    let mut clients = CLIENTS.lock().map_err(|_| Failure::Invalid)?;
    if let Some(r) = clients.iter().find(|r| {
        r.host == host
            && r.proxy == proxy
            && r.peers == peers
            && r.at.elapsed() < Duration::from_secs(180)
    }) {
        return Ok(r.clone());
    }
    let builder = if let Some(p) = &proxy {
        builder().proxy(Proxy::https(p).map_err(|_| Failure::Invalid)?)
    } else {
        builder().no_proxy().resolve_to_addrs(host, &peers)
    };
    let client = builder.build().map_err(|_| Failure::Offline)?;
    clients.retain(|r| r.host != host);
    let result = Route {
        host: host.into(),
        client,
        proxy,
        peers,
        at: Instant::now(),
    };
    clients.push(result.clone());
    Ok(result)
}

fn send(
    r: &Route,
    url: Url,
    api: bool,
    token: Option<&str>,
    etag: Option<&str>,
) -> Result<Response, Failure> {
    if check(&url, api)? != r.host || !api && token.is_some() {
        return Err(Failure::Invalid);
    }
    let mut req = r.client.get(url);
    if api {
        req = req.header(header::ACCEPT, "application/vnd.github+json");
        if let Some(token) = token {
            req = req.bearer_auth(token);
        }
        if let Some(tag) = etag {
            req = req.header(header::IF_NONE_MATCH, tag);
        }
    }
    let res = req.send().map_err(|_| Failure::Offline)?;
    if r.proxy.is_none()
        && !res
            .remote_addr()
            .is_some_and(|peer| r.peers.contains(&peer))
    {
        return Err(Failure::Invalid);
    }
    Ok(res)
}

fn read(res: Response, cap: u64) -> Result<Vec<u8>, Failure> {
    if res.content_length().is_some_and(|n| n > cap)
        || res.headers().contains_key(header::CONTENT_ENCODING)
    {
        return Err(Failure::Invalid);
    }
    let mut result = vec![];
    res.take(cap + 1)
        .read_to_end(&mut result)
        .map_err(|_| Failure::Offline)?;
    if result.len() as u64 > cap {
        return Err(Failure::Invalid);
    }
    Ok(result)
}

pub(super) fn api(
    url: Url,
    token: Option<&str>,
    etag: Option<&str>,
) -> Result<HttpResponse, Failure> {
    let res = send(&route(&url, true)?, url, true, token, etag)?;
    let status = res.status().as_u16();
    if res.status().is_redirection() && status != 304 {
        return Err(Failure::Invalid);
    }
    let headers = res
        .headers()
        .iter()
        .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())))
        .collect();
    let body = String::from_utf8(read(res, MAX_JSON)?).map_err(|_| Failure::Invalid)?;
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

pub(super) fn image(url: Url) -> Result<Vec<u8>, Failure> {
    image_with(url, |url| route(url, false))
}
fn image_with(
    mut url: Url,
    connect: impl Fn(&Url) -> Result<Route, Failure>,
) -> Result<Vec<u8>, Failure> {
    for hop in 0..=2 {
        check(&url, false)?;
        let res = send(&connect(&url)?, url.clone(), false, None, None)?;
        if res.status().is_redirection() && hop < 2 {
            let location = res
                .headers()
                .get(header::LOCATION)
                .and_then(|a| a.to_str().ok())
                .ok_or(Failure::Invalid)?;
            let next = url.join(location).map_err(|_| Failure::Invalid)?;
            if next.path() != url.path() || next.host() != url.host() {
                return Err(Failure::Invalid);
            }
            url = next;
            continue;
        }
        if res.status().as_u16() != 200 {
            return Err(Failure::Invalid);
        }
        let mime = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|a| a.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("");
        if !matches!(
            mime,
            "image/png" | "image/jpeg" | "image/webp" | "application/octet-stream"
        ) {
            return Err(Failure::Invalid);
        }
        return read(res, media::MAX_BYTES);
    }
    Err(Failure::Invalid)
}

#[cfg(test)]
mod tests;
