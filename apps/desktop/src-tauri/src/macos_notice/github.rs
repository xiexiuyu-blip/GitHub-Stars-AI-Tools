//! 更新仅访问固定仓库。列表缓存与网页回退完全分开。
use super::{
    manifest::{calendar_date, version, Release},
    transport::Flight,
    Mode, Notice, NoticeResult, Status,
};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{Mutex, Weak},
    time::Duration,
};
use tauri::Manager;
use url::Url;
mod network;
#[cfg(test)]
mod tests;

const API: &str =
    "https://api.github.com/repos/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases?per_page=5";
const ROOT: &str = "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases";
const ERROR: &str = "暂时无法检查更新";
const LIMIT: usize = 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Pick {
    tag: String,
    date: String,
}
#[derive(Serialize, Deserialize)]
struct Cache {
    source: String,
    platform: String,
    etag: String,
    pick: Option<Pick>,
}
fn stable(tag: &str) -> Option<&str> {
    let v = tag.strip_prefix('v').unwrap_or(tag);
    if v.contains('-') {
        return None;
    }
    version(v)?;
    Some(v)
}
fn filename(platform: &str, tag: &str) -> Option<String> {
    let v = stable(tag)?;
    let suffix = match platform {
        "macos/aarch64" => "aarch64.dmg",
        "windows/x86_64" => "x64-setup.exe",
        _ => return None,
    };
    Some(format!("Fox-Stars-Lab_{v}_{suffix}"))
}
fn select(bytes: &[u8], platform: &str) -> NoticeResult<Option<Pick>> {
    let rows: Vec<serde_json::Value> = serde_json::from_slice(bytes).map_err(|_| ERROR)?;
    Ok(rows
        .iter()
        .take(5)
        .filter_map(|row| {
            if row["draft"] != false || row["prerelease"] != false {
                return None;
            }
            let tag = row["tag_name"].as_str()?;
            let name = filename(platform, tag)?;
            let date = row["published_at"].as_str()?.get(..10)?;
            calendar_date(date)?;
            row["assets"]
                .as_array()?
                .iter()
                .any(|a| {
                    a["state"] == "uploaded"
                        && a["size"].as_u64().is_some_and(|n| n > 0)
                        && a["name"] == name
                })
                .then(|| Pick {
                    tag: tag.into(),
                    date: date.into(),
                })
        })
        .max_by_key(|p| stable(&p.tag).and_then(version)))
}
fn valid_etag(s: &str) -> bool {
    let value = s.strip_prefix("W/").unwrap_or(s);
    s.len() <= 256
        && value.len() >= 2
        && value.starts_with('"')
        && value.ends_with('"')
        && value[1..value.len() - 1]
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'"')
}
fn load(path: &Path, platform: &str) -> Option<Cache> {
    if path.metadata().ok()?.len() > 4096 {
        return None;
    }
    let cache: Cache = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    if cache.source != API || cache.platform != platform || !valid_etag(&cache.etag) {
        return None;
    }
    if let Some(p) = &cache.pick {
        filename(platform, &p.tag)?;
        calendar_date(&p.date)?;
    }
    Some(cache)
}
#[derive(Default)]
struct Reply {
    code: u16,
    location: String,
    etag: String,
    size: Option<u64>,
    media: String,
    range: String,
    body: Vec<u8>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    List,
    Latest,
    Head,
    Byte,
}
struct Query {
    url: Url,
    kind: Kind,
    etag: Option<String>,
}
fn query(url: &str, kind: Kind) -> NoticeResult<Query> {
    if url.len() > 8192
        || url.contains(['\\', '#'])
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
        || url.split('/').nth(2).is_some_and(|s| s.contains('@'))
    {
        return Err(ERROR);
    }
    let url = Url::parse(url).map_err(|_| ERROR)?;
    if url.scheme() != "https"
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(ERROR);
    }
    Ok(Query {
        url,
        kind,
        etag: None,
    })
}
async fn fallback<F, T>(platform: &str, get: &F) -> NoticeResult<Option<Pick>>
where
    F: Fn(Query) -> T,
    T: std::future::Future<Output = NoticeResult<Reply>>,
{
    let page = get(query(&format!("{ROOT}/latest"), Kind::Latest)?).await?;
    if page.code != 302 {
        return Err(ERROR);
    }
    let tag = page
        .location
        .strip_prefix(&format!("{ROOT}/tag/"))
        .ok_or(ERROR)?;
    let file = filename(platform, tag).ok_or(ERROR)?;
    let start = format!("{ROOT}/download/{tag}/{file}");
    for kind in [Kind::Head, Kind::Byte] {
        let mut q = query(&start, kind)?;
        for hop in 0..=3 {
            let r = get(q).await?;
            if r.code == 302 && hop < 3 {
                q = query(&r.location, kind)?;
                if !matches!(
                    q.url.domain(),
                    Some("objects.githubusercontent.com" | "release-assets.githubusercontent.com")
                ) {
                    return Err(ERROR);
                }
                continue;
            }
            if r.code == 404 {
                return Ok(None);
            }
            if kind == Kind::Head
                && (matches!(r.code, 405 | 501) || (r.code == 200 && r.size.is_none()))
            {
                break;
            }
            let media = r
                .media
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if !matches!(
                media.as_str(),
                "application/octet-stream"
                    | "application/x-apple-diskimage"
                    | "application/x-msdownload"
            ) {
                return Err(ERROR);
            }
            let valid = if kind == Kind::Head {
                r.code == 200 && r.size.is_some_and(|n| n > 0)
            } else {
                r.code == 206
                    && r.range
                        .strip_prefix("bytes 0-0/")
                        .and_then(|s| s.parse::<u64>().ok())
                        .is_some_and(|n| n > 0)
                    && r.body.len() == 1
            };
            if !valid {
                return Err(ERROR);
            }
            return Ok(Some(Pick {
                tag: tag.into(),
                date: time::OffsetDateTime::now_utc().date().to_string(),
            }));
        }
    }
    Err(ERROR)
}
async fn check<F, T>(path: &Path, platform: &str, get: F) -> NoticeResult<Option<Pick>>
where
    F: Fn(Query) -> T,
    T: std::future::Future<Output = NoticeResult<Reply>>,
{
    let cached = load(path, platform);
    let mut q = query(API, Kind::List)?;
    q.etag = cached.as_ref().map(|c| c.etag.clone());
    let mut r = get(q).await;
    if matches!(&r,Ok(reply) if reply.code==304) {
        if let Some(c) = cached {
            return Ok(c.pick);
        }
        r = get(query(API, Kind::List)?).await;
    }
    let Ok(reply) = r else {
        return fallback(platform, &get).await;
    };
    if reply.code != 200 {
        return fallback(platform, &get).await;
    }
    let pick = select(&reply.body, platform)?;
    if valid_etag(&reply.etag) {
        let cache = Cache {
            source: API.into(),
            platform: platform.into(),
            etag: reply.etag,
            pick: pick.clone(),
        };
        if let Ok(data) = serde_json::to_vec(&cache) {
            let temp = path.with_extension("part");
            if std::fs::write(&temp, data).is_ok() {
                let _ = std::fs::rename(temp, path);
            }
        }
    } else {
        let _ = std::fs::remove_file(path);
    }
    Ok(pick)
}
pub(super) async fn notice(app: &tauri::AppHandle, mode: Mode) -> NoticeResult<Notice> {
    let arch = std::env::consts::ARCH;
    let platform = format!("{}/{arch}", std::env::consts::OS);
    let current = app.package_info().version.to_string();
    let mut value = Notice {
        status: Status::Unsupported,
        current_version: current.clone(),
        architecture: arch.into(),
        source_key: None,
        release: None,
    };
    if platform != "macos/aarch64" {
        return Ok(value);
    }
    value.source_key = Some("github-releases-v1".into());
    value.status = Status::Configured;
    if mode == Mode::Config {
        return Ok(value);
    }
    let dir = app.path().app_cache_dir().map_err(|_| ERROR)?;
    std::fs::create_dir_all(&dir).map_err(|_| ERROR)?;
    let path = dir.join("github-releases-v1.json");
    static FLIGHT: Flight = Flight(Mutex::new(Weak::new()));
    let bytes = FLIGHT
        .run(|| async {
            let pick = tokio::time::timeout(
                Duration::from_secs(24),
                check(&path, &platform, network::send),
            )
            .await
            .map_err(|_| ERROR)??;
            serde_json::to_vec(&pick).map_err(|_| ERROR)
        })
        .await?;
    let pick: Option<Pick> = serde_json::from_slice(&bytes).map_err(|_| ERROR)?;
    if let Some(p) = pick {
        let v = stable(&p.tag).ok_or(ERROR)?;
        if version(v).ok_or(ERROR)? > version(&current).ok_or(ERROR)? {
            value.status = Status::Available;
            value.release = Some(Release {
                version: v.into(),
                date: p.date,
                summary: "已找到适合本机的安装包，请先备份资料再下载。".into(),
                tag: Some(p.tag),
            });
        } else {
            value.status = Status::Current;
        }
    } else {
        value.status = Status::Missing;
    }
    Ok(value)
}
