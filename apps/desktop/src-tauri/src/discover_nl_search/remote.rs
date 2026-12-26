//! 有界内存缓存不记录搜索句，按身份、资源路径（含参数）和账号代际隔离。
use super::{live, Project};
use crate::{
    reading::{
        digest, generation,
        network::{header, Failure, Github, PublicApi, Resource},
        now,
        source::public_repo,
    },
    web_fetch::HttpResponse,
};
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    sync::Mutex,
};
pub(crate) trait Api: PublicApi {
    fn identity(&self) -> &str;
    fn remaining(&self, r: Resource) -> Option<u32>;
    fn authenticated(&self) -> bool;
    fn auto(&self, path: &str, etag: Option<&str>) -> Result<HttpResponse, Failure> {
        self.fetch(path, etag)
    }
}
impl Api for Github {
    fn identity(&self) -> &str {
        self.identity()
    }
    fn remaining(&self, r: Resource) -> Option<u32> {
        self.remaining(r)
    }
    fn authenticated(&self) -> bool {
        self.authenticated()
    }
    fn auto(&self, path: &str, etag: Option<&str>) -> Result<HttpResponse, Failure> {
        self.with_floor(path, etag, 100)
    }
}
pub const LOW: &str =
    "GitHub 接口剩余配额较少，已暂停自动批量核验附件（把配额留给同步与手动点开查看）。";
pub const FAILED: &str = "搜索条件已保留，暂时没能从 GitHub 取回结果。";
pub const LIMITED: &str = "GitHub 暂时限制了请求，请稍后再试。";
#[derive(Clone)]
struct Entry {
    key: String,
    at: i64,
    etag: Option<String>,
    body: String,
    status: u16,
}
static CACHE: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());
pub(super) fn clear() {
    if let Ok(mut q) = CACHE.lock() {
        q.clear()
    }
}
fn decode(e: &Entry) -> Result<(Value, i64), String> {
    if e.status == 404 {
        return Ok((Value::Null, e.at));
    }
    Ok((serde_json::from_str(&e.body).map_err(|_| FAILED)?, e.at))
}

pub(super) fn get(
    api: &dyn Api,
    path: &str,
    ttl: i64,
    automatic: bool,
    refresh: bool,
) -> Result<(Value, i64), String> {
    let version = super::public_version();
    let epoch = generation();
    let key = digest(format!("{epoch}:{}:{path}", api.identity()));
    let at = now();
    let old = CACHE
        .lock()
        .map_err(|_| FAILED)?
        .iter()
        .find(|e| e.key == key)
        .cloned();
    if let Some(e) = &old {
        let age = at - e.at;
        if !refresh && age >= 0 && age < if e.status == 404 { 45 } else { ttl } {
            return decode(e);
        }
    }
    let etag = old.as_ref().and_then(|e| e.etag.as_deref());
    let result = if automatic {
        api.auto(path, etag)
    } else {
        api.fetch(path, etag)
    };
    let res=result.map_err(|e|match e{
    Failure::Wait(s) if s==LOW=>s,
    Failure::Wait(s)=>s.split(' ').find_map(|p|p.parse::<u64>().ok()).map(|seconds|format!("GitHub 接口暂时限流，预计 {seconds} 秒后恢复；下方已为你保留本机可用结果与刚才查到的候选。")).unwrap_or_else(||LIMITED.into()),
    _=>FAILED.into()
 })?;
    if generation() != epoch {
        return Err(super::EXPIRED.into());
    }
    let entry = match res.status {
        200 | 404 => Entry {
            key,
            at,
            status: res.status,
            etag: header(&res, "etag")
                .filter(|e| e.len() < 256)
                .map(String::from),
            body: if res.status == 404 {
                String::new()
            } else {
                res.body
            },
        },
        304 => Entry {
            at,
            ..old.ok_or(FAILED)?
        },
        401 => return Err("GitHub 登录已失效，请重新连接。".into()),
        403 => return Err("当前账号无权查看这项 GitHub 内容。".into()),
        422 => return Err("GitHub 无法识别这组搜索条件，请精简后重试。".into()),
        429 => return Err(LIMITED.into()),
        _ => return Err(FAILED.into()),
    };
    let data = decode(&entry)?;
    let mut q = CACHE.lock().map_err(|_| FAILED)?;
    if generation() != epoch {
        return Err(super::EXPIRED.into());
    }
    // 发布方还会按当前库检查是否撤回。旧回包不能再写进跨请求缓存。
    if super::check_version(version).is_err() {
        return Ok(data);
    }
    q.retain(|x| x.key != entry.key);
    q.push_front(entry);
    while q.len() > 96 || q.iter().map(|e| e.body.len()).sum::<usize>() > 16_000_000 {
        q.pop_back();
    }
    Ok(data)
}
pub(super) fn string(v: &Value, max: usize) -> Option<String> {
    v.as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control))
        .map(String::from)
}
pub(crate) fn list(
    api: &dyn Api,
    q: &str,
    sort: &str,
    page: u8,
    refresh: bool,
) -> Result<Vec<Project>, String> {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("q", q)
        .finish();
    let sort = match sort {
        "stars" => "&sort=stars",
        "updated" => "&sort=updated",
        _ => "",
    };
    let path = format!("/search/repositories?{query}{sort}&per_page=30&page={page}");
    let (value, at) = get(api, &path, 300, false, refresh)?;
    let mut rows = vec![];
    for raw in value["items"].as_array().ok_or(FAILED)?.iter().take(30) {
        if raw["archived"] == true || raw["fork"] == true {
            continue;
        }
        let Some((id, name)) = public_repo(raw) else {
            continue;
        };
        let mut row = Project {
            repo_id: id,
            html_url: format!("https://github.com/{name}"),
            full_name: name,
            description: string(&raw["description"], 1600),
            language: string(&raw["language"], 64),
            stars_count: raw["stargazers_count"].as_u64().unwrap_or(0),
            pushed_at: string(&raw["pushed_at"], 40),
            topics: raw["topics"]
                .as_array()
                .into_iter()
                .flatten()
                .take(12)
                .filter_map(|v| string(v, 64))
                .collect(),
            license: string(&raw["license"]["spdx_id"], 40).filter(|s| s != "NOASSERTION"),
            fetched_at: at,
            checks: vec![],
        };
        if !row.pushed_at.as_ref().is_some_and(|v| {
            time::OffsetDateTime::parse(v, &time::format_description::well_known::Rfc3339).is_ok()
        }) {
            row.pushed_at = None
        }
        rows.push(row)
    }
    Ok(rows)
}
pub(super) fn search(
    api: &dyn Api,
    qs: Vec<String>,
    id: &str,
    epoch: u64,
) -> Result<(Vec<Project>, Option<String>), String> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    let two = api.authenticated()
        && api.remaining(Resource::Core).is_some()
        && api.remaining(Resource::Search).is_some_and(|n| n >= 2);
    let mut names = HashSet::new();
    for (i, q) in qs.iter().take(2).enumerate() {
        live(id, epoch)?;
        if i != 0 && (!two || api.remaining(Resource::Search).unwrap_or(0) == 0) {
            break;
        }
        match list(api, q, "", 1, false) {
            Ok(v) => {
                for row in v {
                    if seen.insert(row.repo_id.clone())
                        && names.insert(row.full_name.to_ascii_lowercase())
                    {
                        result.push(row)
                    }
                }
            }
            Err(e) if i > 0 => return Ok((result, Some(e))),
            Err(e) => return Err(e),
        }
    }
    Ok((result, None))
}
