//! 只保存短期公开候选和生效条件。每次补证绑定同一身份、候选和明确动作。
mod assets;
pub(crate) mod conditions;
mod evidence;
pub(crate) mod prompts;
pub(crate) mod remote;
use crate::reading::{digest, generation, network::Resource, now};
use conditions::{Conditions, INVALID};
use remote::Api;
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Project {
    pub repo_id: String,
    pub full_name: String,
    pub html_url: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub stars_count: u64,
    pub pushed_at: Option<String>,
    pub topics: Vec<String>,
    pub license: Option<String>,
    pub fetched_at: i64,
    pub checks: Vec<Check>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Check {
    pub key: String,
    pub state: String,
    pub line: String,
    pub href: String,
    pub checked_at: i64,
    pub os: Option<String>,
    pub arch: Option<String>,
    pub tag: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Results {
    pub ticket: String,
    pub items: Vec<Project>,
    pub notice: Option<String>,
    pub automatic: bool,
}
const EXPIRED: &str = "搜索已取消或过期，请重新搜索。";
static CANCELLED: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static NEXT: AtomicU64 = AtomicU64::new(1);
static SESSIONS: Mutex<VecDeque<Session>> = Mutex::new(VecDeque::new());
static PUBLIC_VERSION: AtomicU64 = AtomicU64::new(1);
fn public_version() -> u64 {
    PUBLIC_VERSION.load(Ordering::SeqCst)
}
fn check_version(version: u64) -> Result<(), String> {
    if public_version() != version {
        return Err(EXPIRED.into());
    }
    Ok(())
}
pub fn reset() {
    PUBLIC_VERSION.fetch_add(1, Ordering::SeqCst);
    remote::clear();
    crate::discover_channels::reset();
    if let Ok(mut sessions) = SESSIONS.lock() {
        sessions.clear()
    }
}
pub fn valid(id: &str) -> bool {
    (8..=96).contains(&id.len()) && id.bytes().all(|v| v.is_ascii_alphanumeric() || v == b'-')
}
pub fn cancel(id: String) -> Result<(), String> {
    if !valid(&id) {
        return Err(INVALID.into());
    }
    let mut queue = CANCELLED.lock().map_err(|_| EXPIRED)?;
    queue.push_front(id);
    queue.truncate(128);
    Ok(())
}
pub fn live(id: &str, epoch: u64) -> Result<(), String> {
    if !valid(id)
        || epoch != generation()
        || CANCELLED
            .lock()
            .map_err(|_| EXPIRED)?
            .iter()
            .any(|v| v == id)
    {
        Err(EXPIRED.into())
    } else {
        Ok(())
    }
}
struct Session {
    ticket: String,
    identity: String,
    epoch: u64,
    expires: i64,
    pending: bool,
    plan: Conditions,
    items: Vec<Project>,
}
fn enough(api: &dyn Api) -> bool {
    api.authenticated() && api.remaining(Resource::Core).is_some_and(|n| n > 100)
}
pub fn find(api: &dyn Api, plan: Conditions, id: &str, epoch: u64) -> Result<Results, String> {
    plan.validate()?;
    let version = public_version();
    let known_search = api.remaining(Resource::Search).is_some();
    let (mut items, mut notice) = remote::search(api, plan.queries(), id, epoch)?;
    let mut pending = false;
    for row in &mut items {
        evidence::check(row, &plan, None, None);
        pending |= evidence::needs_doc(&plan) || evidence::needs_package(&plan);
    }
    live(id, epoch)?;
    if pending
        && api.authenticated()
        && api.remaining(Resource::Core).is_some_and(|n| n <= 100)
        && notice.is_none()
    {
        notice = Some(remote::LOW.into())
    }
    let automatic = pending && known_search && enough(api) && notice.is_none();
    let ticket = digest(format!(
        "{}:{}:{}",
        id,
        epoch,
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut sessions = SESSIONS.lock().map_err(|_| EXPIRED)?;
    check_version(version)?;
    sessions.push_front(Session {
        ticket: ticket.clone(),
        epoch,
        expires: now() + 3600,
        identity: api.identity().to_owned(),
        pending: automatic,
        plan,
        items: items.clone(),
    });
    sessions.truncate(20);
    Ok(Results {
        ticket,
        items,
        notice,
        automatic,
    })
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Verify {
    pub request_id: String,
    pub ticket: String,
    pub repo_id: Option<String>,
    pub older: bool,
    pub confirmed: bool,
}
pub fn verify(api: &dyn Api, req: Verify) -> Result<Results, String> {
    let Verify {
        request_id,
        ticket,
        repo_id,
        older,
        confirmed,
    } = req;
    if !confirmed || ticket.is_empty() || older && repo_id.is_none() {
        return Err(INVALID.into());
    }
    let version = public_version();
    let (plan, mut items, epoch) = {
        let mut sessions = SESSIONS.lock().map_err(|_| EXPIRED)?;
        let s = sessions
            .iter_mut()
            .find(|s| {
                s.ticket == ticket
                    && s.epoch == generation()
                    && s.expires > now()
                    && s.identity == api.identity()
            })
            .ok_or(EXPIRED)?;
        if repo_id.is_none() && !std::mem::take(&mut s.pending) {
            return Err(EXPIRED.into());
        }
        if let Some(id) = &repo_id {
            if !s.items.iter().any(|r| &r.repo_id == id) {
                return Err(INVALID.into());
            }
        }
        (s.plan.clone(), s.items.clone(), s.epoch)
    };
    let mut budget = if repo_id.is_none() { 8 } else { 3 };
    let mut notice = None;
    let auto = repo_id.is_none();
    for row in items
        .iter_mut()
        .filter(|r| {
            // 自动补证跳过冲突项。显式核验只访问上面已校验过的本轮单个候选。
            match &repo_id {
                Some(id) => id == &r.repo_id,
                None => !r.checks.iter().any(|v| v.state == "conflict"),
            }
        })
        .take(5)
    {
        let mut fetch = |path: &str, ttl: i64| {
            check_version(version)?;
            live(&request_id, epoch)?;
            if budget == 0 || auto && !enough(api) {
                return Err(remote::LOW.into());
            }
            budget -= 1;
            remote::get(api, path, ttl, auto, false)
        };
        if let Err(e) = evidence::supplement(row, &plan, older, &mut fetch) {
            notice = Some(e);
            break;
        }
        if budget == 0 {
            break;
        }
    }
    live(&request_id, epoch)?;
    check_version(version)?;
    Ok(Results {
        ticket,
        items,
        notice,
        automatic: false,
    })
}
#[cfg(test)]
pub(crate) mod tests;
