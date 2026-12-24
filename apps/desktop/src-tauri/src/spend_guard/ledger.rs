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
    pub on_demand_pending: u64,
    pub on_demand_remaining: u64,
    pub background_limit: u64,
    pub background_used: u64,
    pub background_reserved: u64,
    pub background_pending: u64,
    pub background_remaining: u64,
    pub rerank_limit: u64,
    pub rerank_used: u64,
    pub rerank_reserved: u64,
    pub rerank_pending: u64,
    pub rerank_remaining: u64,
    pub full_scan24h: u64,
    pub full_scan_reserved: u64,
    pub full_scan_pending: u64,
    pub single_redo24h: u64,
    pub single_redo_reserved: u64,
    pub single_redo_pending: u64,
    pub probe24h: u64,
    pub probe_reserved: u64,
    pub probe_pending: u64,
    pub legacy24h: u64,
    pub legacy_reserved: u64,
    pub legacy_pending: u64,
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
    pending: u64,
    rerank: u64,
    rerank_reserved: u64,
    rerank_pending: u64,
    probe: u64,
    probe_reserved: u64,
    probe_pending: u64,
    old_rerank: u64,
}

fn error(e: rusqlite::Error) -> String {
    format!("AI 额度：费用账本操作失败：{e}")
}

pub(super) fn usage(c: &Connection, cutoff: &str, exclude: &str) -> Result<Usage, String> {
    let mut u = Usage::default();
    let mut stmt = c.prepare(
        "SELECT usage_scope,
            sum(CASE WHEN settled_at>=?1 AND estimated=0 THEN input_tokens+output_tokens ELSE 0 END),
            sum(CASE WHEN settled_at IS NULL AND status IN ('reserved','sent') THEN reserved_tokens ELSE 0 END),
            sum(CASE WHEN settled_at IS NULL AND status IN ('cancelled','succeeded') AND sent_at IS NOT NULL
                     THEN max(reserved_tokens,input_tokens+output_tokens)
                     WHEN estimated=1 THEN max(reserved_tokens,input_tokens+output_tokens) ELSE 0 END)
         FROM ai_spend_requests WHERE request_id<>?2 AND (settled_at IS NULL OR estimated=1 OR settled_at>=?1)
         GROUP BY usage_scope"
    ).map_err(error)?;
    let mut rows = stmt.query(params![cutoff, exclude]).map_err(error)?;
    while let Some(r) = rows.next().map_err(error)? {
        let scope: String = r.get(0).map_err(error)?;
        let (paid, held, pending): (u64, u64, u64) = (
            r.get(1).map_err(error)?,
            r.get(2).map_err(error)?,
            r.get(3).map_err(error)?,
        );
        if scope == "probe" {
            (u.probe, u.probe_reserved, u.probe_pending) = (paid, held, pending);
        } else {
            u.used = u.used.checked_add(paid).ok_or(policy::UNCERTAIN)?;
            u.reserved = u.reserved.checked_add(held).ok_or(policy::UNCERTAIN)?;
            u.pending = u.pending.checked_add(pending).ok_or(policy::UNCERTAIN)?;
            if scope == super::SOLVE_RERANK_TAG {
                (u.rerank, u.rerank_reserved, u.rerank_pending) = (paid, held, pending);
            }
        }
    }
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
        u.used.saturating_add(u.old_rerank),
        u.reserved.saturating_add(u.pending),
        u.rerank
            .saturating_add(u.rerank_reserved)
            .saturating_add(u.rerank_pending)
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
    if success && !estimate {
        // 回执先在原行独立提交，不改 settled_at。即使下一次提交失败或进程退出，
        // 启动恢复也只需补结清时间；原金额、原预留和取消状态不会被 Drop/重复回包覆盖。
        let changed=tx.execute(
            "UPDATE ai_spend_requests SET status=CASE status WHEN 'cancelled' THEN status ELSE 'succeeded' END,
             input_tokens=?2,output_tokens=?3,estimated=0
             WHERE request_id=?1 AND sent_at IS NOT NULL AND (estimated=1 OR
             (settled_at IS NULL AND input_tokens=0 AND output_tokens=0 AND status IN ('sent','cancelled')))",
            params![id,input,output]).map_err(error)?;
        if changed == 0 && !finished_or_staged(&tx, id)? {
            return Err("AI 额度：原请求不存在或尚未发出，未向当前库补记。".into());
        }
        tx.commit().map_err(error)?;
        // 第二次提交不信调用方金额，始终使用首份已持久化的回执。
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        tx.execute(
            "UPDATE ai_spend_requests SET settled_at=?2
                 WHERE request_id=?1 AND settled_at IS NULL AND sent_at IS NOT NULL AND estimated=0
                 AND status IN ('succeeded','cancelled') AND input_tokens+output_tokens>0",
            params![id, now],
        )
        .map_err(error)?;
        return tx.commit().map_err(error);
    }
    let changed = tx
        .execute(
            "UPDATE ai_spend_requests SET
         status=CASE WHEN ?5 AND status<>'cancelled' THEN 'succeeded' ELSE 'cancelled' END,
         input_tokens=CASE WHEN sent_at IS NULL THEN 0 ELSE ?3 END,
         output_tokens=CASE WHEN sent_at IS NULL THEN 0 ELSE ?4 END,
         estimated=(?6 AND sent_at IS NOT NULL), settled_at=?2
         WHERE request_id=?1 AND settled_at IS NULL AND status<>'succeeded'
           AND input_tokens=0 AND output_tokens=0 AND (NOT ?5 OR sent_at IS NOT NULL)",
            params![id, now, input, output, success, estimate],
        )
        .map_err(error)?;
    if changed == 0 && !finished_or_staged(&tx, id)? {
        return Err("AI 额度：原请求不存在或尚未发出，未向当前库补记。".into());
    }
    tx.commit().map_err(error)
}

fn finished_or_staged(c: &Connection, id: &str) -> Result<bool, String> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM ai_spend_requests WHERE request_id=?1 AND
        (settled_at IS NOT NULL OR (sent_at IS NOT NULL AND status IN ('succeeded','cancelled')
         AND estimated=0 AND input_tokens+output_tokens>0)))",
        [id],
        |r| r.get(0),
    )
    .map_err(error)
}

pub(crate) fn recover(path: &Path) -> Result<(), String> {
    let _active = crate::storage::DatabaseGeneration::capture(path)?.enter()?;
    recover_in_connection(&mut existing(path)?)
}

/// 切换协调方已取得独占权，沿用其现有连接，不按路径再开或重新绑定世代。
pub(crate) fn recover_in_connection(c: &mut Connection) -> Result<(), String> {
    if !c.is_autocommit() {
        let save = c.savepoint().map_err(error)?;
        recover_rows(&save)?;
        return save.commit().map_err(error);
    }
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    recover_rows(&tx)?;
    tx.commit().map_err(error)
}

fn recover_rows(tx: &Connection) -> Result<(), String> {
    // 同一个库的持久回执优先于孤儿清理；任意一项失败都不发布半份恢复结果。
    super::legacy_receipts::recover(tx)
        .and_then(|()| crate::spend_settlement::recover(tx))
        .map_err(error)?;
    // 优先核对已回传的数字，再把真正没有回执的在途请求转为待核对。重开不会发请求。
    tx.execute(
        "UPDATE ai_spend_requests SET settled_at=sent_at
        WHERE settled_at IS NULL AND sent_at IS NOT NULL AND status IN ('succeeded','cancelled')
          AND estimated=0 AND input_tokens+output_tokens>0",
        [],
    )
    .map_err(error)?;
    tx.execute("UPDATE ai_spend_requests SET status='cancelled',input_tokens=CASE WHEN sent_at IS NULL THEN 0 ELSE reserved_tokens END,
        estimated=sent_at IS NOT NULL,settled_at=?1 WHERE settled_at IS NULL",[jobs::now_db_time()]).map_err(error)?;
    Ok(())
}

pub(crate) fn snapshot(path: &Path) -> Result<SpendSnapshot, String> {
    snapshot_with_clock(path, jobs::now_db_time)
}

pub(super) fn snapshot_with_clock(
    path: &Path,
    clock: impl FnOnce() -> String,
) -> Result<SpendSnapshot, String> {
    jobs::with_paid_control(&jobs::queue_control_path(path), |ctl| {
        let mut conn = existing(path)?;
        let tx = conn.transaction().map_err(error)?;
        let now = clock();
        let cutoff = jobs::shift_db_time(&now, -jobs::DAY_SECS)?;
        let u = usage(&tx, &cutoff, "")?;
        let [background, full, redo, legacy] = super::job_usage::breakdown(&tx, &cutoff)?;
        let limit = ctl.on_demand_daily_budget_tokens;
        let authorized = ctl.confirmed_on_demand_budget();
        let cap = policy::cap(authorized);
        let daily = jobs::daily_tokens_used(&tx, ctl, &now)?.max(0) as u64;
        let (queued, running, failed) = jobs::spend_queue_counts(&tx)?;
        Ok(SpendSnapshot {
            pause_all_paid_ai: ctl.pause_all_paid_ai,
            paused: ctl.paused,
            on_demand_limit: limit,
            on_demand_used: u.used,
            on_demand_reserved: u.reserved,
            on_demand_pending: u.pending,
            on_demand_remaining: authorized
                .saturating_sub(u.used)
                .saturating_sub(u.reserved)
                .saturating_sub(u.pending)
                .saturating_sub(u.old_rerank),
            background_limit: ctl.daily_budget_tokens,
            background_used: background.paid,
            background_reserved: background.held,
            background_pending: background.pending,
            background_remaining: ctl.daily_budget_tokens.saturating_sub(daily),
            rerank_limit: cap,
            rerank_used: u.rerank,
            rerank_reserved: u.rerank_reserved,
            rerank_pending: u.rerank_pending,
            rerank_remaining: cap
                .saturating_sub(u.rerank)
                .saturating_sub(u.rerank_reserved)
                .saturating_sub(u.rerank_pending)
                .saturating_sub(u.old_rerank),
            full_scan24h: full.paid,
            full_scan_reserved: full.held,
            full_scan_pending: full.pending,
            single_redo24h: redo.paid,
            single_redo_reserved: redo.held,
            single_redo_pending: redo.pending,
            legacy24h: legacy.paid,
            legacy_reserved: legacy.held,
            legacy_pending: legacy.pending,
            probe24h: u.probe,
            probe_reserved: u.probe_reserved,
            probe_pending: u.probe_pending,
            total24h: [
                background.paid,
                full.paid,
                redo.paid,
                legacy.paid,
                u.used,
                u.probe,
            ]
            .into_iter()
            .try_fold(0_u64, u64::checked_add)
            .ok_or(policy::UNCERTAIN)?,
            queued,
            running,
            failed,
            full_scan_active: jobs::full_scan_open(&tx, ctl, &now),
        })
    })
}
