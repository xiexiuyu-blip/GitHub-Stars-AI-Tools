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
    pub on_demand_carried: u64,
    pub background_carried: u64,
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
    carried: u64,
    rerank_carried: u64,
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

// 028 记录已在本机处理完的事件（创建时即有 delivered_at），不生成待投递任务。
// 只关联原请求，旧版仍看到原有 estimated 保护。真实回执落在原行后自动优先。
pub(super) const DEMAND_CTE:&str = "details AS (
 SELECT json_extract(payload_json,'$.request') AS rid,
 max(CASE WHEN event_type='ai.partial.v1' THEN json_extract(payload_json,'$.amount') END) AS partial,
 max(CASE WHEN event_type='ai.partial.v1' THEN payload_json END) AS receipt,
 max(CASE WHEN event_type='ai.carry.v1' THEN payload_json END) AS carry
 FROM event_outbox WHERE delivered_at IS NOT NULL AND event_type IN ('ai.partial.v1','ai.carry.v1')
 GROUP BY rid),
 charges AS (
 SELECT a.*,partial,carry,max(reserved_tokens,input_tokens+output_tokens,coalesce(partial,0)) AS amount,
   CASE WHEN estimated=1 OR partial IS NOT NULL OR carry IS NOT NULL
     THEN status IN ('cancelled','succeeded') AND reserved_tokens>0
     AND reserved_at<=sent_at AND sent_at<=settled_at
     AND strftime('%Y-%m-%dT%H:%M:%fZ',reserved_at,'+0 seconds')=reserved_at
     AND strftime('%Y-%m-%dT%H:%M:%fZ',sent_at,'+0 seconds')=sent_at
     AND strftime('%Y-%m-%dT%H:%M:%fZ',settled_at,'+0 seconds')=settled_at END AS ended,
   receipt IS NULL OR (typeof(partial)='integer' AND partial>=reserved_tokens
     AND ((json_type(receipt,'$.input')='null' AND input_tokens=0 AND json_extract(receipt,'$.output')=output_tokens)
       OR (json_type(receipt,'$.output')='null' AND output_tokens=0 AND json_extract(receipt,'$.input')=input_tokens))) AS matches_receipt
 FROM ai_spend_requests a LEFT JOIN details ON a.request_id=details.rid),
 estimates AS (
 SELECT charges.*, estimated=1 AND ended AND matches_receipt AS reviewable FROM charges),
 requests AS (
 SELECT estimates.*, CASE WHEN reviewable AND partial IS NOT NULL THEN input_tokens+output_tokens ELSE 0 END known,
 CASE WHEN reviewable AND json_extract(carry,'$.at')=sent_at AND json_extract(carry,'$.scope')=usage_scope
   AND json_extract(carry,'$.input')=input_tokens AND json_extract(carry,'$.output')=output_tokens
   AND json_extract(carry,'$.reserve')=reserved_tokens THEN json_extract(carry,'$.amount') END AS confirmed
 FROM estimates)";

pub(super) fn usage(c: &Connection, cutoff: &str, exclude: &str) -> Result<Usage, String> {
    let mut u = Usage::default();
    // 只让已知部分按发送时间滚出。未确认的缺口与预览一致，时间不可信时整笔保护。
    let sql=format!("WITH {DEMAND_CTE}
         SELECT usage_scope,
            sum(CASE WHEN estimated=0 AND (CASE WHEN ended AND (carry IS NOT NULL OR partial IS NOT NULL) THEN sent_at ELSE settled_at END)>?1 THEN input_tokens+output_tokens
                     WHEN estimated=1 AND settled_at IS NOT NULL AND sent_at>?1 THEN known ELSE 0 END),
            sum(CASE WHEN settled_at IS NULL AND status IN ('reserved','sent') THEN reserved_tokens ELSE 0 END),
            sum(CASE WHEN settled_at IS NULL AND status IN ('cancelled','succeeded') AND sent_at IS NOT NULL THEN amount
                     WHEN estimated=1 AND confirmed IS NOT amount THEN amount-known ELSE 0 END),
            sum(CASE WHEN estimated=1 AND confirmed=amount AND sent_at>?1 THEN amount-known ELSE 0 END)
         FROM requests WHERE request_id<>?2 AND (settled_at IS NULL OR estimated=1 OR settled_at>?1)
         GROUP BY usage_scope");
    let mut stmt = c.prepare(&sql).map_err(error)?;
    let mut rows = stmt.query(params![cutoff, exclude]).map_err(error)?;
    while let Some(r) = rows.next().map_err(error)? {
        let scope: String = r.get(0).map_err(error)?;
        let (paid, held, pending): (u64, u64, u64) = (
            r.get(1).map_err(error)?,
            r.get(2).map_err(error)?,
            r.get(3).map_err(error)?,
        );
        let carried: u64 = r.get(4).map_err(error)?;
        if scope == "probe" {
            (u.probe, u.probe_reserved, u.probe_pending) = (paid, held, pending);
        } else {
            u.carried = u.carried.checked_add(carried).ok_or(policy::UNCERTAIN)?;
            u.used = u.used.checked_add(paid).ok_or(policy::UNCERTAIN)?;
            u.reserved = u.reserved.checked_add(held).ok_or(policy::UNCERTAIN)?;
            u.pending = u.pending.checked_add(pending).ok_or(policy::UNCERTAIN)?;
            if scope == super::SOLVE_RERANK_TAG {
                u.rerank_carried = carried;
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
        u.reserved
            .saturating_add(u.pending)
            .saturating_add(u.carried),
        u.rerank
            .saturating_add(u.rerank_reserved)
            .saturating_add(u.rerank_pending)
            .saturating_add(u.rerank_carried)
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

pub(super) fn existing(path: &Path) -> Result<Connection, String> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(error)?;
    c.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(error)?;
    Ok(c)
}

#[cfg(test)]
pub(super) fn send(path: &Path, id: &str, now: &str) -> Result<(), String> {
    send_checked(path, id, now, &|| Ok(()))
}

pub(super) fn send_checked(
    path: &Path,
    id: &str,
    now: &str,
    live: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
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
        live()?;
        let n=tx.execute("UPDATE ai_spend_requests SET status='sent',sent_at=?2 WHERE request_id=?1 AND status='reserved'",params![id,now]).map_err(error)?;
        if n != 1 {
            return Err(policy::UNCERTAIN.into());
        }
        tx.commit().map_err(error)
    })
}

pub(super) fn partial(
    path: &Path,
    id: &str,
    now: &str,
    receipt: crate::ai::receipt::Receipt,
    amount: u64,
) -> Result<(), String> {
    let mut c = existing(path)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    let amount=tx.query_row("SELECT max(?2,reserved_tokens,input_tokens+output_tokens) FROM ai_spend_requests WHERE request_id=?1",params![id,amount],|r|r.get::<_,u64>(0)).map_err(error)?;
    let n=tx.execute("UPDATE ai_spend_requests SET status=CASE WHEN status='cancelled' THEN status ELSE 'succeeded' END,
        input_tokens=?2,output_tokens=?3,estimated=1 WHERE request_id=?1 AND sent_at IS NOT NULL
        AND (estimated=1 OR (status IN ('sent','cancelled') AND settled_at IS NULL AND input_tokens+output_tokens=0))
        AND NOT EXISTS(SELECT 1 FROM event_outbox WHERE event_type IN ('ai.zero.v1','ai.partial.v1','ai.carry.v1')
            AND delivered_at IS NOT NULL AND json_extract(payload_json,'$.request')=?1)",params![id,receipt.input.unwrap_or(0),receipt.output.unwrap_or(0)]).map_err(error)?;
    if n == 0 {
        if finished_or_staged(&tx, id)? {
            return Ok(());
        }
        return Err(policy::UNCERTAIN.into());
    }
    tx.execute(
        "INSERT INTO event_outbox(event_type,payload_json,delivered_at)
        VALUES('ai.partial.v1',json_object('request',?1,'amount',?2,'input',?3,'output',?4),?5)",
        params![id, amount, receipt.input, receipt.output, now],
    )
    .map_err(error)?;
    tx.commit().map_err(error)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(error)?;
    tx.execute("UPDATE ai_spend_requests SET settled_at=?2 WHERE request_id=?1 AND estimated=1 AND settled_at IS NULL",params![id,now]).map_err(error)?;
    tx.commit().map_err(error)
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
             (settled_at IS NULL AND input_tokens=0 AND output_tokens=0 AND status IN ('sent','cancelled') AND NOT EXISTS(SELECT 1 FROM event_outbox WHERE event_type='ai.zero.v1' AND json_extract(payload_json,'$.request')=?1)))",
            params![id,input,output]).map_err(error)?;
        if changed == 0 && !finished_or_staged(&tx, id)? {
            return Err("AI 额度：原请求不存在或尚未发出，未向当前库补记。".into());
        }
        // 取消后的 0/0 也必须在结算时间写入失败时有明确凭据。
        if changed == 1 && input == 0 && output == 0 {
            tx.execute("INSERT INTO event_outbox(event_type,payload_json,delivered_at) VALUES('ai.zero.v1',json_object('request',?1),?2)",params![id,now]).map_err(error)?;
        }
        tx.commit().map_err(error)?;
        // 第二次提交不信调用方金额，始终使用首份已持久化的回执。
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        tx.execute(
            "UPDATE ai_spend_requests SET settled_at=?2
                 WHERE request_id=?1 AND settled_at IS NULL AND sent_at IS NOT NULL AND estimated=0
                 AND status IN ('succeeded','cancelled') AND (input_tokens+output_tokens>0 OR request_id IN (SELECT json_extract(payload_json,'$.request') FROM event_outbox WHERE event_type='ai.zero.v1' AND delivered_at IS NOT NULL))",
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
           AND estimated=0 AND input_tokens=0 AND output_tokens=0 AND (NOT ?5 OR sent_at IS NOT NULL)
           AND NOT EXISTS(SELECT 1 FROM event_outbox WHERE event_type='ai.zero.v1' AND delivered_at IS NOT NULL
                AND json_extract(payload_json,'$.request')=?1)",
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
         AND ((estimated=0 AND input_tokens+output_tokens>0) OR request_id IN
        (SELECT json_extract(payload_json,'$.request') FROM event_outbox WHERE event_type IN ('ai.zero.v1','ai.partial.v1') AND delivered_at IS NOT NULL)))))",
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
          AND ((estimated=0 AND input_tokens+output_tokens>0) OR request_id IN
        (SELECT json_extract(payload_json,'$.request') FROM event_outbox WHERE event_type IN ('ai.zero.v1','ai.partial.v1') AND delivered_at IS NOT NULL))",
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
            on_demand_carried: u.carried,
            background_carried: background.carried + legacy.carried + full.carried + redo.carried,
            on_demand_remaining: authorized
                .saturating_sub(u.used)
                .saturating_sub(u.reserved)
                .saturating_sub(u.pending)
                .saturating_sub(u.carried)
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
                .saturating_sub(u.rerank_carried)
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
