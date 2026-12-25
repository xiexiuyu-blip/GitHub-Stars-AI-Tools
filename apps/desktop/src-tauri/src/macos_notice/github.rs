//! 更新仅访问固定仓库。列表缓存与网页回退完全分开。
use super::{
    manifest::{calendar_date, version, Release},
    transport::Flight,
    Mode, Notice, NoticeResult, Status,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    future::Future,
    io::{Read, Write},
    path::Path,
    sync::{Mutex, Weak},
    time::Duration,
};
use tauri::Manager;
use url::Url;
mod followup;
mod network;
mod pages;
mod requests;
#[cfg(test)]
use pages::check;
use requests::Requests;
#[cfg(test)]
mod tests;
mod web;

const API: &str =
    "https://api.github.com/repos/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases?per_page=5";
const ROOT: &str = "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases";
const ERROR: &str = "暂时无法检查更新";
const LIMIT: usize = 1024 * 1024;
const RECENT: usize = 5;

#[derive(Clone, Copy)]
struct Target {
    key: &'static str,
    suffix: &'static str,
    cache_file: &'static str,
}
const TARGETS: [Target; 2] = [
    Target {
        key: "macos/aarch64",
        suffix: "aarch64.dmg",
        // 沿用原 Mac 缓存名，升级后仍能发条件请求。
        cache_file: "github-releases-v1.json",
    },
    Target {
        key: "windows/x86_64",
        suffix: "x64-setup.exe",
        cache_file: "github-releases-v1-windows-x86_64.json",
    },
];
fn target(platform: &str) -> Option<Target> {
    TARGETS.into_iter().find(|t| t.key == platform)
}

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
    #[serde(deserialize_with = "Option::deserialize")]
    pick: Option<Pick>,
    // 只在首页未命中时保存：满页须继续，短页才是已查完。历史空结果没有此证据。
    #[serde(skip_serializing_if = "Option::is_none")]
    more: Option<bool>,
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
    let suffix = target(platform)?.suffix;
    Some(format!("Fox-Stars-Lab_{v}_{suffix}"))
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
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(4097)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 4096 {
        return None;
    }
    let cache: Cache = serde_json::from_slice(&bytes).ok()?;
    if cache.source != API || cache.platform != platform || !valid_etag(&cache.etag) {
        return None;
    }
    match (&cache.pick, cache.more) {
        (Some(p), None) => {
            filename(platform, &p.tag)?;
            calendar_date(&p.date)?;
        }
        (None, Some(_)) => {}
        _ => return None,
    }
    Some(cache)
}
fn save(path: &Path, cache: &Cache) -> Option<()> {
    let data = serde_json::to_vec(cache).ok()?;
    let temp = path.with_extension(format!("{:016x}.part", getrandom::u64().ok()?));
    let mut file = File::options()
        .create_new(true)
        .write(true)
        .open(&temp)
        .ok()?;
    let written = file.write_all(&data);
    drop(file);
    // 同盘替换，不截断旧缓存；另一进程的临时文件不受本次失败影响。
    if written.and_then(|()| fs::rename(&temp, path)).is_err() {
        let _ = fs::remove_file(temp);
        return None;
    }
    Some(())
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
    Releases,
    Head,
    Byte,
}
struct Query {
    url: Url,
    kind: Kind,
    etag: Option<String>,
    body_limit: usize,
}
fn asset_cdn(host: Option<&str>) -> bool {
    matches!(
        host,
        Some("objects.githubusercontent.com" | "release-assets.githubusercontent.com")
    )
}
fn query(raw: &str, kind: Kind) -> NoticeResult<Query> {
    if !raw.starts_with("https://")
        || raw.len() > 8192
        || raw.contains(['\\', '#'])
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
        || raw.split('/').nth(2).is_some_and(|s| s.contains('@'))
    {
        return Err(ERROR);
    }
    let url = Url::parse(raw).map_err(|_| ERROR)?;
    let repo = raw.strip_prefix(ROOT);
    let allowed = match kind {
        Kind::List => raw == API,
        Kind::Latest => repo == Some("/latest"),
        Kind::Releases => raw == ROOT,
        Kind::Head | Kind::Byte => {
            asset_cdn(url.domain())
                || repo
                    .and_then(|s| s.strip_prefix("/download/"))
                    .and_then(|s| s.split_once('/'))
                    .is_some_and(|(tag, name)| {
                        TARGETS
                            .iter()
                            .any(|t| filename(t.key, tag).as_deref() == Some(name))
                    })
        }
    };
    if !allowed
        || url.scheme() != "https"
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
        body_limit: LIMIT,
    })
}

async fn for_host<F, T>(
    mode: Mode,
    os: &str,
    arch: &str,
    current: &str,
    read: F,
) -> NoticeResult<Notice>
where
    F: FnOnce(Target) -> T,
    T: Future<Output = NoticeResult<Option<Pick>>>,
{
    let mut value = Notice {
        partial: None,
        check_id: None,
        status: Status::Unsupported,
        current_version: current.into(),
        architecture: arch.into(),
        source_key: None,
        release: None,
    };
    let Some(target) = target(&format!("{os}/{arch}")) else {
        return Ok(value);
    };
    value.source_key = Some("github-releases-v1".into());
    value.status = Status::Configured;
    if mode == Mode::Config {
        return Ok(value);
    }
    resolved(value, read(target).await?)
}
fn resolved(mut value: Notice, pick: Option<Pick>) -> NoticeResult<Notice> {
    let current = &value.current_version;
    if let Some(p) = pick {
        let v = stable(&p.tag).ok_or(ERROR)?;
        if version(v).ok_or(ERROR)? > version(current).ok_or(ERROR)? {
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

pub(super) async fn notice(app: &tauri::AppHandle, mode: Mode) -> NoticeResult<Notice> {
    let mut meta = None;
    let current = app.package_info().version.to_string();
    let mut value = for_host(
        mode,
        std::env::consts::OS,
        std::env::consts::ARCH,
        &current,
        |target| {
            let out = &mut meta;
            let current = &current;
            async move {
                let dir = app.path().app_cache_dir().map_err(|_| ERROR)?;
                fs::create_dir_all(&dir).map_err(|_| ERROR)?;
                let path = dir.join(target.cache_file);
                static FLIGHT: Flight = Flight(Mutex::new(Weak::new()));
                let bytes = FLIGHT
                    .run(|| async {
                        let report = followup::ROUNDS
                            .start(
                                path,
                                target.key,
                                network::send,
                                followup::to_main(app.clone(), current.clone()),
                            )
                            .await?;
                        serde_json::to_vec(&report).map_err(|_| ERROR)
                    })
                    .await?;
                let report: followup::Selection =
                    serde_json::from_slice(&bytes).map_err(|_| ERROR)?;
                *out = Some((report.id, report.partial));
                Ok(report.pick)
            }
        },
    )
    .await?;
    if let Some((id, partial)) = meta {
        value.check_id = Some(id);
        value.partial = partial.then_some(true);
    }
    Ok(value)
}

#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn probe_progress(app: tauri::AppHandle) {
    // 隔离主窗口检查实际事件投递，不经过网络。
    use followup::Stage;
    let emit = followup::to_main(app, "2.2.2".into());
    for signal in [
        Stage::Started,
        Stage::Fallback,
        Stage::Patch(Pick {
            tag: "v2.3.0".into(),
            date: "2026-12-25".into(),
        }),
    ] {
        emit(71, signal);
    }
}
