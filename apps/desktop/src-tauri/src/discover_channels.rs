//! 手工频道绑定创建时的归属。换一批和重开只读快照，不需要模型或 GitHub 身份。
use crate::{
    discover_nl_search::{
        remote::{self, Api},
        Project,
    },
    local_captures::delivery,
    reading::{generation, now, source::valid_name},
    v2_ops::open_db,
};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::Path;
pub mod rules;
use rules::Rules;
struct Preview {
    db: std::path::PathBuf,
    key: String,
    epoch: u64,
    source: String,
    rules: Rules,
    at: i64,
    body: String,
}
static PREVIEW: std::sync::Mutex<Option<Preview>> = std::sync::Mutex::new(None);
pub(crate) fn reset() {
    if let Ok(mut v) = PREVIEW.lock() {
        *v = None
    }
}
const INVALID: &str = "无效的频道设置，请检查筛选条件。";
const STALE: &str = "账号或频道已变化，请重新打开频道。";
const ERROR: &str = "频道未保存，仍保留原来的设置。";
const DRAFT_ERROR: &str = "AI 请求已发出，没能生成可用的频道条件，可能产生费用。可以手工填写。";
#[derive(Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Request {
    pub op: String,
    pub account_id: Option<String>,
    pub id: Option<String>,
    pub revision: Option<i64>,
    pub name: String,
    pub source: String,
    pub rules: Option<Rules>,
    pub confirmed: bool,
    pub text: String,
    pub more: bool,
    pub save_preview: bool,
}
impl Request {
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.op.as_str(),
            "list" | "preview" | "save" | "delete" | "clear" | "up" | "down" | "refresh" | "draft"
        ) || self.op != "list" && !self.confirmed
        {
            return Err(INVALID.into());
        }
        if self.op == "save" || self.op == "preview" {
            if !matches!(
                self.source.as_str(),
                "github"
                    | "updated"
                    | "trending_daily"
                    | "trending_weekly"
                    | "rising_7d"
                    | "rising_30d"
                    | "hn_show"
            ) {
                return Err(INVALID.into());
            }
            if self.op == "save" && self.name.trim().is_empty() {
                return Err("请填写频道名称".into());
            }
            if self.name.chars().count() > 32 || self.name.chars().any(char::is_control) {
                return Err(INVALID.into());
            }
            self.rules.as_ref().ok_or(INVALID)?.validate()?
        }
        Ok(())
    }
}
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub position: i64,
    pub source: String,
    pub rules: Rules,
    pub revision: i64,
    pub captured_at: Option<i64>,
    pub page: u8,
    pub items: Vec<Project>,
}
#[derive(Default, Serialize)]
pub struct Response {
    pub channels: Vec<Channel>,
    pub selected: Option<String>,
    pub preview: Option<Vec<Project>>,
    pub draft: Option<rules::Suggestion>,
}
fn check_epoch(epoch: u64) -> Result<(), String> {
    if generation() == epoch {
        Ok(())
    } else {
        Err(STALE.into())
    }
}
fn owner(c: &Connection, r: &Request) -> Result<String, String> {
    match r.account_id.as_ref() {
        None => Ok("local".into()),
        Some(id) if delivery::connected(c)?.as_ref() == Some(id) => Ok(format!("github:{id}")),
        _ => Err(STALE.into()),
    }
}
fn load(c: &Connection, key: &str) -> Result<Vec<Channel>, String> {
    let mut q=c.prepare("SELECT c.id,c.name,c.position,c.source,c.rules_json,c.revision,s.captured_at,s.page,s.items_json
 FROM discover_channels c LEFT JOIN discover_channel_snapshots s ON c.id=s.channel_id WHERE c.owner_key=?1 AND c.rules_version=1 ORDER BY c.position,c.id LIMIT 32").map_err(|_|ERROR)?;
    let data = q
        .query_map([key], |r| {
            let text: String = r.get(4)?;
            let body: Option<String> = r.get(8)?;
            let mut items: Vec<Project> = body
                .filter(|s| s.len() <= 300000)
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            items.truncate(30);
            items.retain(|p| {
                valid_name(&p.full_name)
                    && p.html_url == format!("https://github.com/{}", p.full_name)
                    && p.checks.is_empty()
                    && (p.repo_id.is_empty() || p.repo_id.parse::<u64>().is_ok_and(|n| n > 0))
            });
            Ok((
                Channel {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    position: r.get(2)?,
                    source: r.get(3)?,
                    rules: Rules::default(),
                    revision: r.get(5)?,
                    captured_at: r.get(6)?,
                    page: r.get::<_, Option<u8>>(7)?.unwrap_or(1),
                    items,
                },
                text,
            ))
        })
        .map_err(|_| ERROR)?;
    let mut result = Vec::new();
    for row in data {
        let (mut channel, raw) = row.map_err(|_| ERROR)?;
        channel.rules = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        channel.rules.validate()?;
        result.push(channel)
    }
    Ok(result)
}
pub(crate) fn remove_project(
    tx: &rusqlite::Transaction<'_>,
    target: &crate::reading::source::SourceRef,
) -> Result<(), String> {
    let mut q = tx
        .prepare("SELECT channel_id,items_json FROM discover_channel_snapshots")
        .map_err(|_| ERROR)?;
    let rows = q
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|_| ERROR)?;
    for row in rows {
        let (id, body) = row.map_err(|_| ERROR)?;
        // 与 load 一致，旧快照中不认识的字段原样保留。损坏的快照本来就不可读。
        if body.len() > 300_000 {
            continue;
        }
        let Ok(mut items) = serde_json::from_str::<Vec<serde_json::Value>>(&body) else {
            continue;
        };
        let count = items.len();
        items.retain(|v| {
            !target.matches(
                v["repoId"].as_str().unwrap_or_default(),
                v["fullName"].as_str().unwrap_or_default(),
            )
        });
        if count != items.len() {
            let json = serde_json::to_string(&items).map_err(|_| ERROR)?;
            tx.execute(
                "UPDATE discover_channel_snapshots SET items_json=?1 WHERE channel_id=?2",
                params![json, id],
            )
            .map_err(|_| ERROR)?;
            tx.execute(
                "UPDATE discover_channels SET revision=revision+1 WHERE id=?1",
                [id],
            )
            .map_err(|_| ERROR)?;
        }
    }
    Ok(())
}
fn fetch(
    path: &Path,
    api: Option<&dyn Api>,
    rules: &Rules,
    source: &str,
    page: u8,
) -> Result<Vec<Project>, String> {
    let at = now();
    let feed = !matches!(source, "github" | "updated");
    let mut rows = if !feed {
        remote::list(
            api.ok_or(ERROR)?,
            &rules.query(at)?,
            if source == "github" {
                "stars"
            } else {
                "updated"
            },
            page,
            true,
        )?
    } else {
        let origin = crate::discover_feeds::list_discover_feed(path, source, None)?;
        origin
            .items
            .into_iter()
            .filter(|r| valid_name(&r.full_name))
            .filter_map(|r| {
                Some(Project {
                    repo_id: String::new(),
                    html_url: format!("https://github.com/{}", r.full_name),
                    full_name: r.full_name,
                    topics: r.topics,
                    license: None,
                    stars_count: r.stars_count.max(0) as u64,
                    description: r.description,
                    language: r.language,
                    pushed_at: r.pushed_at,
                    fetched_at: time::OffsetDateTime::parse(
                        &r.fetched_at,
                        &time::format_description::well_known::Rfc3339,
                    )
                    .ok()?
                    .unix_timestamp(),
                    checks: vec![],
                })
            })
            .collect()
    };
    rows.retain(|p| rules.matches(p, at, feed));
    rows.truncate(30);
    Ok(rows)
}
pub fn execute(
    path: &Path,
    r: Request,
    epoch: u64,
    api: Option<&dyn Api>,
) -> Result<Response, String> {
    r.validate()?;
    check_epoch(epoch)?;
    let mut db = open_db(path)?;
    let key = owner(&db, &r)?;
    let flight = crate::reading::cache::revoke::watch(path)?;
    if r.op == "preview" {
        let items = fetch(path, api, r.rules.as_ref().ok_or(INVALID)?, &r.source, 1)?;
        check_epoch(epoch)?;
        owner(&db, &r)?;
        let body = serde_json::to_string(&items).map_err(|_| ERROR)?;
        if body.len() > 300000 {
            return Err(ERROR.into());
        }
        let mut preview = PREVIEW.lock().map_err(|_| ERROR)?;
        flight.check()?;
        *preview = Some(Preview {
            db: path.into(),
            key,
            epoch,
            source: r.source,
            rules: r.rules.ok_or(INVALID)?,
            at: now(),
            body,
        });
        return Ok(Response {
            preview: Some(items),
            ..Default::default()
        });
    }
    let mut selected = r.id.clone();
    let mut refreshed = None;
    if r.op == "refresh" {
        let channels = load(&db, &key)?;
        let item = channels
            .iter()
            .find(|v| Some(&v.id) == r.id.as_ref() && Some(v.revision) == r.revision)
            .ok_or(STALE)?;
        let page = if r.more { item.page % 10 + 1 } else { 1 };
        let rows = fetch(path, api, &item.rules, &item.source, page)?;
        let items = serde_json::to_string(&rows).map_err(|_| ERROR)?;
        if items.len() > 300000 {
            return Err(ERROR.into());
        }
        refreshed = Some((page, items));
    }
    let tx = db
        .transaction_with_behavior(if r.op == "list" {
            TransactionBehavior::Deferred
        } else {
            TransactionBehavior::Immediate
        })
        .map_err(|_| ERROR)?;
    check_epoch(epoch)?;
    flight.check()?;
    owner(&tx, &r)?;
    let channels = load(&tx, &key)?;
    let pos = channels
        .iter()
        .position(|c| Some(&c.id) == r.id.as_ref() && Some(c.revision) == r.revision);
    let exact = || pos.and_then(|i| channels.get(i)).ok_or(STALE);
    let write =
        |sql: &str, values: &[&dyn rusqlite::ToSql]| tx.execute(sql, values).map_err(|_| ERROR);
    match r.op.as_str() {
        "list" => {}
        "save" => {
            let rules = r.rules.as_ref().ok_or(INVALID)?;
            let json = serde_json::to_string(rules).map_err(|_| ERROR)?;
            if r.id.is_some() {
                let old = exact()?;
                if old.rules != *rules || old.source != r.source {
                    write(
                        "DELETE FROM discover_channel_snapshots WHERE channel_id=?1",
                        &[&old.id],
                    )?;
                }
                write("UPDATE discover_channels SET name=?1,source=?2,rules_json=?3,revision=revision+1 WHERE id=?4",&[&r.name.trim(),&r.source,&json,&old.id])?;
            } else {
                if channels.len() >= 32 {
                    return Err("每组最多保存 32 个频道。".into());
                }
                let id: String = tx
                    .query_row("SELECT lower(hex(randomblob(16)))", [], |s| s.get(0))
                    .map_err(|_| ERROR)?;
                let next = channels.last().map_or(0, |c| c.position.saturating_add(1));
                write(
                    "INSERT INTO discover_channels VALUES(?1,?2,?3,?4,?5,1,?6,1)",
                    &[&id, &key, &r.name.trim(), &next, &r.source, &json],
                )?;
                selected = Some(id)
            }
        }
        "clear" => {
            let old = exact()?;
            write(
                "DELETE FROM discover_channel_snapshots WHERE channel_id=?1",
                &[&old.id],
            )?;
            write(
                "UPDATE discover_channels SET revision=revision+1 WHERE id=?1",
                &[&old.id],
            )?;
        }
        "delete" => {
            let old = exact()?;
            write(
                "DELETE FROM discover_channel_snapshots WHERE channel_id=?1",
                &[&old.id],
            )?;
            write(
                "DELETE FROM discover_channels WHERE id=?1 AND owner_key=?2",
                &[&old.id, &key],
            )?;
            selected = None
        }
        "up" | "down" => {
            let current = exact()?;
            let i = pos.ok_or(STALE)?;
            let other = channels
                .get(if r.op == "up" {
                    i.checked_sub(1).ok_or(INVALID)?
                } else {
                    i + 1
                })
                .ok_or(INVALID)?;
            for (a, b) in [(current, other), (other, current)] {
                write(
                    "UPDATE discover_channels SET position=?1,revision=revision+1 WHERE id=?2",
                    &[&b.position, &a.id],
                )?;
            }
        }
        "refresh" => {
            let old = exact()?;
            let (page, body) = refreshed.ok_or(ERROR)?;
            tx.execute("INSERT INTO discover_channel_snapshots VALUES(?1,?2,?3,?4) ON CONFLICT(channel_id) DO UPDATE SET captured_at=excluded.captured_at,page=excluded.page,items_json=excluded.items_json",params![old.id,now(),page,body]).map_err(|_|ERROR)?;
            write(
                "UPDATE discover_channels SET revision=revision+1 WHERE id=?1",
                &[&old.id],
            )?;
        }
        _ => return Err(INVALID.into()),
    }
    if r.op == "save" && r.save_preview {
        let cache = PREVIEW.lock().map_err(|_| ERROR)?;
        let saved = cache
            .as_ref()
            .filter(|p| {
                p.db == path
                    && p.key == key
                    && p.epoch == epoch
                    && p.source == r.source
                    && Some(&p.rules) == r.rules.as_ref()
                    && now() - p.at < 3600
            })
            .ok_or("预览已过期，请重新预览。")?;
        tx.execute("INSERT INTO discover_channel_snapshots VALUES(?1,?2,1,?3) ON CONFLICT(channel_id) DO UPDATE SET captured_at=excluded.captured_at,page=1,items_json=excluded.items_json",params![selected,saved.at,saved.body]).map_err(|_|ERROR)?;
    }
    let channels = load(&tx, &key)?;
    check_epoch(epoch)?;
    tx.commit().map_err(|_| ERROR)?;
    Ok(Response {
        channels,
        selected,
        ..Default::default()
    })
}
#[cfg(test)]
pub(crate) mod tests;
