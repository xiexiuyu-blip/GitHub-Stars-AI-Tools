//! 人工确认只改变估算的滚动方式。原行、发送依据和迟到回执的幂等键均保留。
use super::ledger;
use crate::{jobs, storage::DatabaseGeneration};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::Path,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

const STALE: &str = "用量预览已失效，请重新查看后再确认。";
const BUSY: &str = "还有请求正在处理或等待落账，请稍后再核对。";
const INVALID: &str = "无法确认待核对用量的来源，已保留原记录。";
const LIFETIME: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Entry {
    scope: String,
    requested_at: i64,
    known: u64,
    reserved: u64,
    within_window: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Review {
    preview_id: Option<String>,
    on_demand: Vec<Entry>,
    background: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Candidate {
    key: String,
    // 核对同一认领的原始依据。身份只用于本机比较，不交给页面。
    identity: String,
    at: String,
    entry: Entry,
}
#[derive(Clone, Default, Debug, PartialEq, Eq)]
struct Batch {
    demand: Vec<Candidate>,
    jobs: Vec<Candidate>,
}
impl Batch {
    fn empty(&self) -> bool {
        self.demand.is_empty() && self.jobs.is_empty()
    }
    fn display(&self, preview_id: Option<String>) -> Review {
        Review {
            preview_id,
            on_demand: self.demand.iter().map(|v| v.entry.clone()).collect(),
            background: self.jobs.iter().map(|v| v.entry.clone()).collect(),
        }
    }
}

struct Preview {
    library: DatabaseGeneration,
    issued: Instant,
    batch: Batch,
}
static PREVIEWS: LazyLock<Mutex<HashMap<String, Preview>>> = LazyLock::new(Mutex::default);

pub(crate) fn review(path: &Path, id: Option<String>, confirmed: bool) -> Result<Review, String> {
    if confirmed != id.is_some() {
        return Err(STALE.into());
    }
    let library = DatabaseGeneration::capture(path)?;
    let _active = library.enter()?;
    let prior = match id {
        Some(key) => Some(
            PREVIEWS
                .lock()
                .map_err(|_| INVALID)?
                .remove(&key)
                .ok_or(STALE)?,
        ),
        None => None,
    };
    let mut c = ledger::existing(path)?;
    let tx = c
        .transaction_with_behavior(if confirmed {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })
        .map_err(invalid)?;
    let now = jobs::now_db_time();
    let batch = candidates(&tx, &now)?;
    if let Some(p) = prior {
        if p.issued.elapsed() >= LIFETIME
            || p.library != library
            || p.batch != batch
            || batch.empty()
        {
            return Err(STALE.into());
        }
        carry(&tx, &batch, &now).map_err(invalid)?;
        if !candidates(&tx, &now)?.empty() {
            return Err(INVALID.into());
        }
        tx.commit().map_err(invalid)?;
        return Ok(batch.display(None));
    }
    if batch.empty() {
        return Ok(batch.display(None));
    }
    let key: String = tx
        .query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
        .map_err(invalid)?;
    tx.commit().map_err(invalid)?;
    let result = batch.display(Some(key.clone()));
    let mut previews = PREVIEWS.lock().map_err(|_| INVALID)?;
    previews.retain(|_, p| p.issued.elapsed() < LIFETIME && p.library != library);
    previews.insert(
        key,
        Preview {
            library,
            issued: Instant::now(),
            batch,
        },
    );
    Ok(result)
}

pub(crate) fn disposable(c: &Connection) -> Result<bool, String> {
    Ok(candidates(c, &jobs::now_db_time())?.empty())
}

fn invalid(_: rusqlite::Error) -> String {
    INVALID.into()
}

fn candidates(c: &Connection, now: &str) -> Result<Batch, String> {
    let busy:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM ai_spend_requests WHERE settled_at IS NULL OR status IN ('reserved','sent'))
        OR EXISTS(SELECT 1 FROM ai_jobs WHERE status='running' OR reserved_tokens<>0)
        OR EXISTS(SELECT 1 FROM jobs WHERE idempotency_key GLOB 'spend-claim:v1:*' AND json_extract(payload_json,'$.closed') IS NOT 1)",
        [],|r|r.get(0)).map_err(invalid)?;
    if busy || jobs::spend_blocked_by_unsettled(c).map_err(|_| INVALID)? {
        return Err(BUSY.into());
    }
    let cutoff = jobs::shift_db_time(now, -jobs::DAY_SECS).map_err(|_| INVALID)?;
    let mut batch = Batch::default();
    let sql=format!("WITH {} SELECT request_id,usage_scope,sent_at,known,amount-known,
        json_array(account_id,status,reserved_tokens,input_tokens,output_tokens,reserved_at,settled_at),
        reviewable,
        carry IS NOT NULL,confirmed=amount
        FROM requests WHERE estimated=1 ORDER BY request_id",ledger::DEMAND_CTE);
    let mut stmt = c.prepare(&sql).map_err(invalid)?;
    let mut rows = stmt.query([]).map_err(invalid)?;
    while let Some(row) = rows.next().map_err(invalid)? {
        let item = read(row, &cutoff)?;
        if !row.get::<_, bool>(6).map_err(invalid)?
            || !matches!(
                item.entry.scope.as_str(),
                "read" | "search" | "solve-rerank" | "probe"
            )
        {
            return Err(INVALID.into());
        }
        if row.get::<_, bool>(7).map_err(invalid)? {
            if !row.get::<_, bool>(8).map_err(invalid)? {
                return Err(INVALID.into());
            }
        } else {
            batch.demand.push(item);
        }
    }
    batch.jobs = background_candidates(c, &cutoff)?;
    Ok(batch)
}

fn background_candidates(c: &Connection, cutoff: &str) -> Result<Vec<Candidate>, String> {
    // 估算属于已经结束的尝试。下一次尝试排队不会使它重新变成在途。
    // 旧版 046 无 requestedAt。仅在重试确实保留了原费用时刻时使用 updated_at，
    // 不允许用其他任务的更新时间、后来改过的时间或损坏的显式字段代替。
    let mut stmt=c.prepare("SELECT j.idempotency_key,a.spend_scope,
        CASE WHEN json_type(j.payload_json,'$.requestedAt') IS NOT NULL
             THEN json_extract(j.payload_json,'$.requestedAt')
             WHEN a.started_at IS NOT NULL THEN a.started_at
             WHEN a.finished_at IS NOT NULL THEN a.finished_at
             WHEN a.status='queued' AND a.job_type='repo_card' AND f.id IS NOT NULL
               AND json_extract(f.payload_json,'$.repo')=a.target_id
               AND json_extract(f.payload_json,'$.scope')=a.spend_scope
             THEN json_extract(f.payload_json,'$.claimed')
             WHEN a.status='queued' AND a.job_type='repo_card' AND f.id IS NULL AND a.updated_at<=j.created_at
               AND ((a.attempts=0 AND a.not_before IS NULL AND a.error_message IS NULL)
                    OR (a.attempts>0 AND a.not_before IS NOT NULL AND a.error_kind IN ('interrupted','other','timeout','bad_json','schema')))
             THEN a.updated_at END,
        json_extract(j.payload_json,'$.known'),json_extract(j.payload_json,'$.tokens'),
        json_array(j.account_id,j.id,j.payload_json,a.status,a.input_tokens,a.output_tokens,
            a.started_at,a.finished_at,a.updated_at,a.attempts,a.not_before,a.target_id,f.payload_json),
        j.type='summarize' AND j.status='succeeded' AND j.account_id=a.account_id
          AND a.reserved_tokens=0 AND json_type(j.payload_json,'$.owner')='text'
          AND (f.id IS NULL OR (f.account_id=a.account_id AND f.type='summarize' AND f.status='succeeded'
            AND json_extract(f.payload_json,'$.closed')=1))
          AND ((a.status IN ('succeeded','failed','cancelled','skipped') AND a.finished_at IS NOT NULL)
               OR (a.status='queued' AND a.finished_at IS NULL))
          AND json_type(j.payload_json,'$.known')='integer' AND json_type(j.payload_json,'$.tokens')='integer',
        json_type(j.payload_json,'$.carriedAt') IS NOT NULL
          OR json_type(j.payload_json,'$.carriedKnown') IS NOT NULL
          OR json_type(j.payload_json,'$.carriedTokens') IS NOT NULL,
        json_type(j.payload_json,'$.carriedAt')='text' AND json_type(j.payload_json,'$.requestedAt')='text'
          AND json_type(j.payload_json,'$.carriedTokens')='integer' AND json_type(j.payload_json,'$.carriedKnown')='integer'
          AND json_extract(j.payload_json,'$.carriedTokens')=json_extract(j.payload_json,'$.tokens')
          AND json_extract(j.payload_json,'$.carriedKnown')=json_extract(j.payload_json,'$.known'),
        sum(json_extract(j.payload_json,'$.tokens')+json_extract(j.payload_json,'$.known')) OVER(PARTITION BY a.id)<=a.input_tokens+a.output_tokens,
        json_extract(j.payload_json,'$.carriedAt'),
        CASE WHEN json_type(j.payload_json,'$.requestedAt') IS NULL AND a.started_at IS NULL
          AND a.status='queued' AND f.id IS NOT NULL THEN a.id END AS legacy_claim_owner,
        json_extract(f.payload_json,'$.attempt') AS claim_attempt, json_extract(f.payload_json,'$.nonce') AS claim_nonce
        FROM jobs j LEFT JOIN ai_jobs a ON a.id=json_extract(j.payload_json,'$.owner')
        LEFT JOIN jobs f ON f.idempotency_key='spend-claim:v1:'||a.id
        WHERE j.idempotency_key GLOB 'spend-estimate:v1:*' AND json_extract(j.payload_json,'$.tokens') IS NOT 0
        ORDER BY j.idempotency_key").map_err(invalid)?;
    let mut result = Vec::new();
    let mut rows = stmt.query([]).map_err(invalid)?;
    while let Some(row) = rows.next().map_err(invalid)? {
        let item = read(row, cutoff)?;
        // 认领行会被下一次尝试复用，只有完整的原估算键能证明它仍指向同一次请求。
        if let Some(id) = row
            .get::<_, Option<String>>("legacy_claim_owner")
            .map_err(invalid)?
        {
            let attempt = row.get("claim_attempt").map_err(invalid)?;
            let nonce: String = row.get("claim_nonce").map_err(invalid)?;
            let original = jobs::estimates::claim_key(&id, attempt, Some(&nonce));
            if nonce.is_empty()
                || item.key.strip_prefix("spend-estimate:v1:") != Some(original.as_str())
            {
                return Err(INVALID.into());
            }
        }
        if !row.get::<_, bool>(6).map_err(invalid)?
            || !row.get::<_, bool>(9).map_err(invalid)?
            || !matches!(
                item.entry.scope.as_str(),
                "background" | "legacy" | "full-scan" | "single-redo"
            )
        {
            return Err(INVALID.into());
        }
        if row.get::<_, bool>(7).map_err(invalid)? {
            let at: String = row.get(10).map_err(invalid)?;
            if !row.get::<_, bool>(8).map_err(invalid)? || jobs::parse_db_time(&at).is_err() {
                return Err(INVALID.into());
            }
        } else {
            result.push(item);
        }
    }
    Ok(result)
}

fn read(row: &rusqlite::Row<'_>, cutoff: &str) -> Result<Candidate, String> {
    let at: String = row.get(2).map_err(invalid)?;
    let requested_at = jobs::parse_db_time(&at)
        .map_err(|_| INVALID)?
        .unix_timestamp();
    let reserved: u64 = row.get(4).map_err(invalid)?;
    if reserved == 0 {
        return Err(INVALID.into());
    }
    let entry = Entry {
        scope: row.get(1).map_err(invalid)?,
        requested_at,
        reserved,
        known: row.get(3).map_err(invalid)?,
        within_window: at.as_str() > cutoff,
    };
    Ok(Candidate {
        key: row.get(0).map_err(invalid)?,
        identity: row.get(5).map_err(invalid)?,
        at,
        entry,
    })
}

fn carry(tx: &rusqlite::Transaction<'_>, batch: &Batch, now: &str) -> rusqlite::Result<()> {
    for v in &batch.demand {
        let changed = tx.execute(
            "INSERT INTO event_outbox(event_type,payload_json,delivered_at)
            SELECT 'ai.carry.v1',json_object('request',request_id,'scope',usage_scope,'at',sent_at,
             'input',input_tokens,'output',output_tokens,'reserve',reserved_tokens,'amount',?2),?3
            FROM ai_spend_requests WHERE request_id=?1 AND estimated=1 AND settled_at IS NOT NULL",
            params![v.key, v.entry.known + v.entry.reserved, now],
        )?;
        if changed != 1 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
    }
    for v in &batch.jobs {
        let changed = tx.execute(
            "UPDATE jobs SET payload_json=json_set(payload_json,'$.requestedAt',?2,
             '$.carriedAt',?3,'$.carriedTokens',?4,'$.carriedKnown',?5) WHERE idempotency_key=?1",
            params![v.key, v.at, now, v.entry.reserved, v.entry.known],
        )?;
        if changed != 1 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
