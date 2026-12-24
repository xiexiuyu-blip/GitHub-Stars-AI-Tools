use super::policy;
use crate::jobs;
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use std::path::Path;

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SpendSnapshot {
    pub pause_all_paid_ai: bool,
    pub paused: bool,
    pub on_demand_limit: u64,
    pub on_demand_used: u64,
    pub on_demand_reserved: u64,
    pub on_demand_remaining: u64,
    pub background_limit: u64,
    pub background_used: u64,
    pub background_reserved: u64,
    pub background_remaining: u64,
    pub rerank_limit: u64,
    pub rerank_used: u64,
    pub rerank_remaining: u64,
    pub full_scan24h: u64,
    pub single_redo24h: u64,
    pub probe24h: u64,
    pub legacy24h: u64,
    pub total24h: u64,
    pub queued: i64,
    pub running: i64,
    pub failed: i64,
    pub full_scan_active: bool,
}

#[derive(Default)]
pub(super) struct Usage {
    pub used: u64,
    reserved: u64,
    rerank: u64,
    rerank_reserved: u64,
    probe: u64,
    old_rerank: u64,
}

fn error(e: rusqlite::Error) -> String {
    format!("AI 额度：费用账本操作失败：{e}")
}

pub(super) fn usage(c: &Connection, cutoff: &str, exclude: &str) -> Result<Usage, String> {
    let mut u=c.query_row("WITH cost AS (
      SELECT usage_scope, CASE WHEN settled_at IS NOT NULL THEN input_tokens+output_tokens ELSE 0 END AS paid,
         CASE WHEN settled_at IS NULL THEN reserved_tokens ELSE 0 END AS held
      FROM ai_spend_requests WHERE request_id<>?2 AND (settled_at IS NULL OR settled_at>?1))
      SELECT coalesce(sum(paid) FILTER(WHERE usage_scope<>'probe'),0),coalesce(sum(held) FILTER(WHERE usage_scope<>'probe'),0),
        coalesce(sum(paid) FILTER(WHERE usage_scope='solve-rerank'),0),coalesce(sum(held) FILTER(WHERE usage_scope='solve-rerank'),0),
        coalesce(sum(paid) FILTER(WHERE usage_scope='probe'),0) FROM cost",params![cutoff,exclude],|r|Ok(Usage{
        used:r.get(0)?,reserved:r.get(1)?,rerank:r.get(2)?,rerank_reserved:r.get(3)?,probe:r.get(4)?,old_rerank:0
    })).map_err(error)?;
    u.old_rerank = super::rerank_tokens_used_since(c, cutoff)?.max(0) as u64;
    Ok(u)
}

fn authorize(
    c: &Connection,
    ctl: &jobs::QueueControl,
    scope: &str,
    need: u64,
    now: &str,
    exclude: &str,
) -> Result<(), String> {
    if ctl.pause_all_paid_ai {
        return Err(if scope == "probe" {
            policy::GLOBAL_PROBE
        } else {
            policy::GLOBAL
        }
        .into());
    }
    if scope != "probe" && jobs::spend_blocked_by_unsettled(c)? {
        return Err("AI 额度：存在未结算用量，请先检查数据库后再试。".into());
    }
    let u = usage(c, &jobs::shift_db_time(now, -jobs::DAY_SECS)?, exclude)?;
    policy::authorize(
        ctl,
        scope,
        u.used
            .saturating_add(u.reserved)
            .saturating_add(u.old_rerank),
        u.rerank
            .saturating_add(u.rerank_reserved)
            .saturating_add(u.old_rerank),
        need,
    )
}

pub(super) fn reserve(path: &Path, now: &str, scope: &str, need: u64) -> Result<String, String> {
    jobs::with_paid_control(&jobs::queue_control_path(path), |ctl| {
        let mut c = jobs::open_db(path)?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        authorize(&tx, ctl, scope, need, now, "")?;
        let id=tx.query_row("INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,reserved_at)
            VALUES(lower(hex(randomblob(16))),?1,'reserved',?2,?3) RETURNING request_id",params![scope,need,now],|r|r.get(0)).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(id)
    })
}

fn existing(path: &Path) -> Result<Connection, String> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(error)?;
    c.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(error)?;
    Ok(c)
}

pub(super) fn send(path: &Path, id: &str, now: &str) -> Result<(), String> {
    jobs::with_paid_control(&jobs::queue_control_path(path), |ctl| {
        let mut c = existing(path)?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let (scope, need): (String, u64) = tx
            .query_row(
                "SELECT usage_scope,reserved_tokens FROM ai_spend_requests
            WHERE request_id=?1 AND status='reserved' AND sent_at IS NULL AND settled_at IS NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(error)?;
        authorize(&tx, ctl, &scope, need, now, id)?;
        let n=tx.execute("UPDATE ai_spend_requests SET status='sent',sent_at=?2 WHERE request_id=?1 AND status='reserved'",params![id,now]).map_err(error)?;
        if n != 1 {
            return Err(policy::UNCERTAIN.into());
        }
        tx.commit().map_err(error)
    })
}

pub(super) fn finish(
    path: &Path,
    id: &str,
    now: &str,
    input: u64,
    output: u64,
    success: bool,
    estimate: bool,
) -> Result<(), String> {
    let mut c = existing(path)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    let changed = tx
        .execute(
            "UPDATE ai_spend_requests SET
        status=CASE WHEN ?5 AND status<>'cancelled' THEN 'succeeded' ELSE 'cancelled' END,
        input_tokens=CASE WHEN sent_at IS NULL THEN 0 ELSE ?3 END,
        output_tokens=CASE WHEN sent_at IS NULL THEN 0 ELSE ?4 END,
        settled_at=coalesce(settled_at,?2), estimated=(?6 AND sent_at IS NOT NULL)
        WHERE request_id=?1 AND ((settled_at IS NULL AND (NOT ?5 OR sent_at IS NOT NULL))
             OR (sent_at IS NOT NULL AND estimated=1 AND ?5 AND NOT ?6))",
            params![id, now, input, output, success, estimate],
        )
        .map_err(error)?;
    if changed == 0 {
        let done:bool=tx.query_row("SELECT exists(SELECT 1 FROM ai_spend_requests WHERE request_id=?1 AND settled_at IS NOT NULL)",[id],|r|r.get(0)).map_err(error)?;
        if !done {
            return Err("AI 额度：原请求不存在或尚未发出，未向当前库补记。".into());
        }
    }
    tx.commit().map_err(error)
}

pub(crate) fn recover(path: &Path) -> Result<(), String> {
    let mut c = existing(path)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    tx.execute("UPDATE ai_spend_requests SET status='cancelled',input_tokens=CASE WHEN sent_at IS NULL THEN 0 ELSE reserved_tokens END,
        estimated=sent_at IS NOT NULL,settled_at=?1 WHERE settled_at IS NULL",[jobs::now_db_time()]).map_err(error)?;
    tx.commit().map_err(error)
}

pub(crate) fn snapshot(path: &Path) -> Result<SpendSnapshot, String> {
    jobs::with_paid_control(&jobs::queue_control_path(path), |ctl| {
        let mut conn = existing(path)?;
        let tx = conn.transaction().map_err(error)?;
        let now = jobs::now_db_time();
        let cutoff = jobs::shift_db_time(&now, -jobs::DAY_SECS)?;
        let u = usage(&tx, &cutoff, "")?;
        let (background, held, full, redo, legacy): (u64, u64, u64, u64, u64) = tx
            .query_row(
                "WITH costs AS (
            SELECT spend_scope, min(reserved_tokens,input_tokens+output_tokens) AS held,
            max(0,input_tokens+output_tokens-reserved_tokens) AS paid FROM ai_jobs
            WHERE (status IN ('queued','running') AND (reserved_tokens>0 OR updated_at>=?1))
            OR (status IN ('succeeded','failed','cancelled','skipped') AND finished_at>=?1))
            SELECT coalesce(sum(paid) FILTER(WHERE spend_scope='background'),0),
            coalesce(sum(held) FILTER(WHERE spend_scope='background'),0),
            coalesce(sum(paid) FILTER(WHERE spend_scope='full-scan'),0),
            coalesce(sum(paid) FILTER(WHERE spend_scope='single-redo'),0),
            coalesce(sum(paid) FILTER(WHERE spend_scope='legacy'),0) FROM costs",
                [&cutoff],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .map_err(error)?;
        let limit = ctl.on_demand_daily_budget_tokens;
        let cap = policy::cap(limit);
        let daily = jobs::daily_tokens_used(&tx, ctl, &now)?.max(0) as u64;
        let (queued, running, failed) = jobs::spend_queue_counts(&tx)?;
        Ok(SpendSnapshot {
            pause_all_paid_ai: ctl.pause_all_paid_ai,
            paused: ctl.paused,
            on_demand_limit: limit,
            on_demand_used: u.used,
            on_demand_reserved: u.reserved,
            on_demand_remaining: limit.saturating_sub(u.used + u.reserved + u.old_rerank),
            background_limit: ctl.daily_budget_tokens,
            background_used: background,
            background_reserved: held,
            background_remaining: ctl.daily_budget_tokens.saturating_sub(daily),
            rerank_limit: cap,
            rerank_used: u.rerank,
            rerank_remaining: cap.saturating_sub(u.rerank + u.rerank_reserved + u.old_rerank),
            full_scan24h: full,
            single_redo24h: redo,
            legacy24h: legacy,
            probe24h: u.probe,
            total24h: background + full + redo + legacy + u.used + u.probe,
            queued,
            running,
            failed,
            full_scan_active: jobs::full_scan_open(&tx, ctl, &now),
        })
    })
}
