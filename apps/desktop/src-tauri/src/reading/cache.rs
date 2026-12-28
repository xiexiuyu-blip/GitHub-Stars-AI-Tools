//! 公开快照按来源替换。每段单独复用，写时仍须命中刚才阅读的版本。
use super::{
    generation,
    network::{Failure, PublicApi},
    now,
    source::{self, Document, Snapshot, SourceRef, EXPIRED},
};
use crate::v2_ops::open_db;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

pub(crate) mod revoke;
const ERROR: &str = "读取或保存阅读缓存失败，请重试。";
pub const SEGMENTATION: &str = "markdown-text-v1";
use super::prompts::TRANSLATE_PROMPT_VERSION as PROMPT;
// 同一来源有序核实，慢的旧请求不能覆盖已转私有的新结论。网络期间不占数据库写锁。
static LANES: [Mutex<()>; 32] = [const { Mutex::new(()) }; 32];

fn stored(path: &Path, r: &SourceRef) -> Result<Option<Snapshot>, String> {
    let db = open_db(path)?;
    let cached=db.query_row(
        "SELECT repo_id,full_name,source_kind,source_path,git_ref,revision,markdown,fetched_at,etag
         FROM reading_sources WHERE full_name=?1 AND source_kind=?2 AND (?3 IS NULL OR repo_id=?3)",
        params![r.full_name,r.kind(),r.repo_id],|row|Ok(Snapshot{
          repo_id:row.get(0)?,full_name:row.get(1)?,source_kind:row.get(2)?,source_path:row.get(3)?,
          git_ref:row.get(4)?,revision:row.get(5)?,original_markdown:row.get(6)?,fetched_at:row.get(7)?,etag:row.get(8)?,
        })).optional().map_err(|_|ERROR)?;
    Ok(cached.filter(Snapshot::valid))
}

pub fn current(db: &Connection, s: &Snapshot) -> Result<(), String> {
    let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM reading_sources WHERE repo_id=?1 AND source_kind=?2 AND revision=?3)",params![s.repo_id,s.source_kind,s.revision],|r|r.get(0)).map_err(|_|ERROR)?;
    exists.then_some(()).ok_or_else(|| EXPIRED.into())
}

pub fn load(
    path: &Path,
    r: &SourceRef,
    api: Option<&dyn PublicApi>,
    epoch: u64,
) -> Result<Arc<Document>, String> {
    load_inner(path, r, api, epoch, None)
}
pub(crate) fn recheck(
    path: &Path,
    api: &dyn PublicApi,
    doc: &Arc<Document>,
) -> Result<Arc<Document>, String> {
    load_inner(
        path,
        &doc.source.reference(),
        Some(api),
        doc.generation,
        Some(doc),
    )
}
fn load_inner(
    path: &Path,
    r: &SourceRef,
    api: Option<&dyn PublicApi>,
    epoch: u64,
    prior: Option<&Arc<Document>>,
) -> Result<Arc<Document>, String> {
    r.validate()?;
    let lane = r
        .full_name
        .to_ascii_lowercase()
        .bytes()
        .fold(0usize, |acc, b| (acc * 31 + b as usize) % 32);
    let _lock = LANES[lane].lock().map_err(|_| EXPIRED)?;
    if epoch != generation() {
        return Err(EXPIRED.into());
    }
    let flight = revoke::watch(path)?;
    let old = stored(path, r)?;
    let verified = if r.cached_only {
        Err(Failure::Offline)
    } else {
        source::verify(api.ok_or(EXPIRED)?, r, old.as_ref())
    };
    if epoch != generation() {
        return Err(EXPIRED.into());
    }
    let id = verified
        .as_ref()
        .ok()
        .or(old.as_ref())
        .map(|s| s.repo_id.as_str())
        .or(r.repo_id.as_deref());
    flight.check_project(&r.full_name, id)?;
    let data = match verified {
        Ok(s) => {
            if let Some(doc) = prior.filter(|d| d.source.revision == s.revision) {
                return Ok(doc.clone());
            }
            s
        }
        Err(Failure::Offline) => {
            return source::register(
                path,
                old.ok_or_else(|| Failure::Offline.message())?,
                true,
                epoch,
                &flight,
            )
        }
        Err(e @ (Failure::Missing | Failure::Revoked)) => {
            let mut target = r.clone();
            if target.repo_id.is_none() {
                target.repo_id = old.as_ref().map(|s| s.repo_id.clone());
            }
            revoke::remove(path, &target, matches!(e, Failure::Revoked), &flight, epoch)?;
            return Err(e.message());
        }
        Err(e) => return Err(e.message()),
    };
    let mut db = open_db(path)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| ERROR)?;
    if epoch != generation() {
        return Err(EXPIRED.into());
    }
    flight.check_project(&data.full_name, Some(&data.repo_id))?;
    tx.execute("DELETE FROM reading_sources WHERE (repo_id=?1 AND full_name<>?2) OR (full_name=?2 AND repo_id<>?1)",params![data.repo_id,data.full_name]).map_err(|_|ERROR)?;
    tx.execute("INSERT INTO reading_sources(repo_id,full_name,source_kind,source_path,git_ref,revision,markdown,fetched_at,etag)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
        ON CONFLICT(repo_id,source_kind) DO UPDATE SET full_name=excluded.full_name,source_path=excluded.source_path,
        git_ref=excluded.git_ref,revision=excluded.revision,markdown=excluded.markdown,fetched_at=excluded.fetched_at,etag=excluded.etag",
        params![data.repo_id,data.full_name,data.source_kind,data.source_path,data.git_ref,data.revision,data.original_markdown,data.fetched_at,data.etag]).map_err(|_|ERROR)?;
    tx.execute("DELETE FROM reading_sources WHERE rowid IN (SELECT rowid FROM reading_sources WHERE source_kind=?1 ORDER BY fetched_at DESC,rowid DESC LIMIT -1 OFFSET 128)",[&data.source_kind]).map_err(|_|ERROR)?;
    tx.commit().map_err(|_| ERROR)?;
    source::register(path, data, false, epoch, &flight)
}

pub fn get(db: &Connection, s: &Snapshot, hash: &str) -> Result<Option<String>, String> {
    current(db, s)?;
    db.query_row("SELECT translated_json FROM reading_translations WHERE scope='public' AND repo_id=?1 AND source_kind=?2
        AND source_path=?3 AND segment_hash=?4 AND target_language='zh-CN' AND segmentation_version=?5 AND prompt_version=?6",
        params![s.repo_id,s.source_kind,s.source_path,hash,SEGMENTATION,PROMPT],|r|r.get(0)).optional().map_err(|_|ERROR.into())
}

pub fn save(path: &Path, doc: &Document, hash: &str, json: &str) -> Result<(), String> {
    let mut db = open_db(path)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| ERROR)?;
    if doc.offline
        || !source::active(doc)
        || doc.generation != generation()
        || doc.owner != crate::local_captures::delivery::connected(&tx)?
    {
        return Err(EXPIRED.into());
    }
    let s = &doc.source;
    current(&tx, s)?;
    tx.execute("INSERT INTO reading_translations(scope,repo_id,source_kind,source_path,segment_hash,target_language,segmentation_version,prompt_version,translated_json,saved_at)
        VALUES('public',?1,?2,?3,?4,'zh-CN',?5,?6,?7,?8) ON CONFLICT DO UPDATE SET translated_json=excluded.translated_json,saved_at=excluded.saved_at",
        params![s.repo_id,s.source_kind,s.source_path,hash,SEGMENTATION,PROMPT,json,now()]).map_err(|_|ERROR)?;
    tx.execute("DELETE FROM reading_translations WHERE rowid IN (SELECT rowid FROM reading_translations WHERE source_kind=?1 ORDER BY saved_at DESC,rowid DESC LIMIT -1 OFFSET 2048)",[&s.source_kind]).map_err(|_|ERROR)?;
    tx.commit().map_err(|_| ERROR.into())
}

pub(crate) fn clear(path: &Path, confirmed: bool) -> Result<(), String> {
    if !confirmed {
        return Err("请确认清空译文缓存。".into());
    }
    let mut db = open_db(path)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| ERROR)?;
    tx.execute_batch("DELETE FROM reading_translations;DELETE FROM reading_sources;")
        .map_err(|_| ERROR)?;
    source::forget(path);
    tx.commit().map_err(|_| ERROR.into())
}
#[cfg(test)]
pub(crate) mod tests;
