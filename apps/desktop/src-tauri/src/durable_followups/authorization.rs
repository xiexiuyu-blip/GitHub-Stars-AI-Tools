//! 自动入队的两条路径共用同一套授权。旧同步仓是 account:数字 ID，旧导入仓是
//! imported:account:name，即使旧任务没有前缀、待办已不存在，仍按仓库身份复核。
use crate::{
    jobs::{self, BudgetGate, JobRecord, QueueControl},
    v2_ops::open_db,
};
use rusqlite::{params, Connection};
use std::path::Path;

const SCOPED: &str = "(ai_jobs.job_type='repo_card' AND ai_jobs.target_type='repository'
    AND (ai_jobs.id GLOB 'stars-card:v1:*' OR
         (instr(ai_jobs.target_id, ':') > 0 AND ai_jobs.target_id NOT GLOB 'legacy-*')))";

pub(crate) const CURRENT_REPOSITORY: &str = "repositories.account_id=(
    SELECT CASE WHEN connection_status='connected' THEN id END
    FROM github_accounts ORDER BY updated_at DESC LIMIT 1)";

fn active() -> String {
    format!(
        "EXISTS(SELECT 1 FROM repositories
        WHERE repositories.id=ai_jobs.target_id AND repositories.account_id=ai_jobs.account_id
          AND repositories.sync_status='active' AND {CURRENT_REPOSITORY})"
    )
}

// 已排队的任务只接受之后的全量确认。点击全量整理时同批新建的补缺行单独绑定本次确认。
// 参数只能是本模块固定的 SQL 占位符，时间一律绑定。
// 单张授权在确认批次前已过期时允许重新授权。以批次开始时间为界，
// 不能让仍有效的单张授权在稍后到期时自动转入这一批。
fn member(start: &str) -> String {
    format!("(CASE WHEN EXISTS(SELECT 1 FROM jobs WHERE idempotency_key='spend-batch:v1:'||{start})
       THEN NOT EXISTS(SELECT 1 FROM jobs WHERE idempotency_key='spend-batch:v1:'||{start}
            AND json_extract(payload_json,'$.revokedByRestore')=1)
       AND (ai_jobs.spend_authorized_until IS NULL OR ai_jobs.spend_authorized_until < {start})
       AND EXISTS(SELECT 1 FROM jobs m WHERE
       m.idempotency_key='spend-member:v1:'||{start}||':'||ai_jobs.id AND m.account_id=ai_jobs.account_id
       AND json_extract(m.payload_json,'$.repo')=ai_jobs.target_id)
       ELSE NOT {SCOPED} OR ai_jobs.created_at < {start}
       OR instr(ai_jobs.id,'scan-card:v1:'||{start}||':')=1 END)")
}

pub(crate) fn append_claim_filter(
    sql: &mut String,
    bound: &mut Vec<String>,
    gate: &BudgetGate,
    spending_open: bool,
    now: &str,
) {
    sql.push_str(&format!(" AND (NOT {SCOPED} OR {})", active()));
    if !spending_open {
        let start = gate
            .full_scan_periods
            .last()
            .filter(|p| gate.unlimited && p.finished_at == now)
            .map(|p| p.started_at.clone())
            .unwrap_or_default();
        let slot = format!("?{}", bound.len() + 1);
        sql.push_str(&format!(
            " AND (ai_jobs.job_type<>'repo_card' OR {} OR ai_jobs.spend_authorized_until >= ?)",
            member(&slot)
        ));
        bound.extend([start, now.to_owned()]);
    }
}

/// 只看这行当前授权和冻结成员。已过期单张能加入后续明确确认的新批次。
pub(crate) fn claim_source<'a>(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    period: Option<&'a str>,
    now: &str,
) -> Result<(&'static str, &'a str), String> {
    let single: bool = tx
        .query_row(
            "SELECT coalesce(spend_authorized_until >= ?2,0) FROM ai_jobs WHERE id=?1",
            params![id, now],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if single {
        return Ok(("single-redo", ""));
    }
    if let Some(batch) = period {
        if in_batch(tx, id, batch)? {
            return Ok(("full-scan", batch));
        }
    }
    Ok(("background", ""))
}

/// 复用原有归属收据，不是第二本费用账；nonce/seq 防止旧认领或重复许可。
pub(crate) fn bind_claim(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    scope: &str,
    batch: &str,
) -> Result<String, String> {
    tx.query_row(
        "INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
        SELECT lower(hex(randomblob(16))),account_id,'summarize','succeeded','spend-claim:v1:'||id,
          json_object('batch',?2,'attempt',attempts,'claimed',started_at,'repo',target_id,
            'scope',?3,'nonce',lower(hex(randomblob(16))),'seq',0,'prior',0,'closed',0)
        FROM ai_jobs WHERE id=?1 AND status='running' AND spend_scope=?3
        ON CONFLICT(idempotency_key) DO UPDATE SET payload_json=excluded.payload_json
        WHERE jobs.account_id=excluded.account_id AND jobs.type='summarize'
        RETURNING json_extract(payload_json,'$.nonce')",
        params![id, batch, scope],
        |r| r.get(0),
    )
    .map_err(|e| format!("记录整理授权来源失败：{e}"))
}

// 认领时间和尝试序号一起校验，避免重启重排或单张重做沿用旧授权。
const FUNDING: &str =
    "LEFT JOIN jobs funding ON funding.idempotency_key='spend-claim:v1:'||ai_jobs.id
    AND funding.account_id=ai_jobs.account_id AND funding.type='summarize'
    AND json_extract(funding.payload_json,'$.repo')=ai_jobs.target_id
    AND json_extract(funding.payload_json,'$.attempt')=ai_jobs.attempts
    AND json_extract(funding.payload_json,'$.claimed')=ai_jobs.started_at";

/// 每一次模型请求和追加预留均检查运行状态及归属，单行授权也不能越过账号和收藏状态。
pub(crate) fn running_grant(
    conn: &Connection,
    id: &str,
    control: &QueueControl,
    now: &str,
    expected: Option<&JobRecord>,
) -> Result<bool, String> {
    if control.pause_all_paid_ai {
        return Err(jobs::all_paid_paused_error().to_owned());
    }
    if control.paused || jobs::spend_blocked_by_unsettled(conn)? {
        return Err("AI 额度：整理已暂停或存在未结算用量".into());
    }
    let start = control
        .full_scan
        .as_ref()
        .map(|scan| scan.started_at.as_str())
        .unwrap_or_default();
    let sql = format!(
        "SELECT coalesce(spend_authorized_until >= ?2,0),{},json_extract(funding.payload_json,'$.batch'),
                json_extract(funding.payload_json,'$.scope'),json_extract(funding.payload_json,'$.nonce')
        FROM ai_jobs {FUNDING} WHERE ai_jobs.id=?1 AND ai_jobs.status='running' AND job_type='repo_card'
          AND (?4 IS NULL OR (ai_jobs.account_id=?4 AND target_id=?5 AND attempts=?6))
          AND (NOT {SCOPED} OR {active})",
        member("?3"),
        active = active()
    );
    let (single, eligible, funded, scope, nonce): (
        bool,
        bool,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = conn
        .query_row(
            &sql,
            params![
                id,
                now,
                start,
                expected.map(|j| &j.account_id),
                expected.map(|j| &j.target_id),
                expected.map(|j| j.attempts)
            ],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .map_err(|_| "AI 额度：任务、账号或收藏状态已变化")?;
    if expected.is_some_and(|job| job.claim_nonce.as_deref() != nonce.as_deref()) {
        return Err("AI 额度：任务已重新认领。".into());
    }
    if let Some(scope) = scope.as_deref() {
        return match scope {
            "background" => Ok(false),
            "single-redo" if single => Ok(true),
            "full-scan"
                if eligible
                    && funded.as_deref() == Some(start)
                    && jobs::full_scan_open(conn, control, now) =>
            {
                Ok(true)
            }
            _ => Err("AI 额度：本次整理的独立授权已失效。".into()),
        };
    }
    if funded.as_deref() == Some("") {
        return Ok(single);
    }
    if funded
        .as_deref()
        .is_some_and(|batch| batch != start || !eligible)
    {
        return Err("该请求原属的整理批次已停止。".into());
    }
    if !single
        && eligible
        && crate::spend_contract::limit(conn, start)?.is_some()
        && !jobs::full_scan_open(conn, control, now)
    {
        return Err("整理批次已停止".into());
    }
    Ok(single || (eligible && jobs::full_scan_open(conn, control, now)))
}

pub(crate) fn before_request(path: &Path, job: &JobRecord) -> Result<(), String> {
    let _active = job.enter_library(path)?;
    jobs::with_paid_control(&jobs::queue_control_path(path), |control| {
        let conn = open_db(path)?;
        let now = jobs::now_db_time();
        if running_grant(&conn, &job.id, control, &now, Some(job))? {
            return Ok(());
        }
        if control.daily_budget_tokens == 0
            || jobs::daily_tokens_used(&conn, control, &now)? as u64 > control.daily_budget_tokens
        {
            return Err("整理额度不足，已停止请求".into());
        }
        Ok(())
    })
}

/// 重试预留沿用原任务的入队时间和授权范围。找不到原行时保留用量，不给额外豁免。
pub(crate) fn usage_sql(periods: usize, scan_only: bool) -> String {
    let mut sql = format!(
        "WITH {}, charges AS (
         SELECT id AS charge_id, spend_scope AS scope, input_tokens+output_tokens-coalesce(pending_cost.carried+pending_cost.dated,0) AS tokens,
           coalesce(pending_cost.recent+pending_cost.recent_paid,0) AS dated,
           min(reserved_tokens+coalesce(pending_cost.amount,0),input_tokens+output_tokens) AS held,
           CASE WHEN status IN ('succeeded','skipped','failed','cancelled') THEN finished_at
                ELSE updated_at END AS charged_at,
           CASE WHEN id GLOB 'card-retry-reserve:*' THEN
             substr(rtrim(id,'0123456789'),length('card-retry-reserve:')+1,
                    length(rtrim(id,'0123456789'))-length('card-retry-reserve:')-1)
             ELSE id END AS owner
         FROM ai_jobs LEFT JOIN pending_cost ON pending_cost.owner=ai_jobs.id)",
        if scan_only { jobs::estimates::PENDING_CTE.replace("requested>?1","requested>=?1") } else { jobs::estimates::PENDING_CTE.to_owned() }
    );
    // 批次含开始时刻，滚动日额不含恰好过期的实付；未结占额不受下界影响。
    let in_window = if scan_only {
        "charged_at>=?1"
    } else {
        "charged_at>?1"
    };
    sql.push_str(&format!(
        " SELECT coalesce(sum(CASE WHEN {in_window} THEN tokens ELSE held END+dated),0)
         FROM charges LEFT JOIN ai_jobs ON ai_jobs.id=charges.owner "
    ));
    sql.push_str(FUNDING);
    // 未结清的预留不因时钟跳变或跨日漏掉，但不能把过窗实付重新记一遍。
    sql.push_str(&format!(" WHERE ({in_window} OR held>0 OR dated>0)"));
    if scan_only {
        sql.push_str(&format!(
            " AND ((scope='full-scan' AND (
                 (charge_id NOT GLOB 'queue-cost:v1:*' AND json_extract(funding.payload_json,'$.batch')=?1)
                 OR instr(charge_id,'queue-cost:v1:'||?1||'|')=1))
               OR (scope='legacy' AND charge_id NOT GLOB 'queue-cost:v1:*'
                   AND ai_jobs.id IS NOT NULL AND {} AND
                   (funding.id IS NULL OR json_extract(funding.payload_json,'$.batch')=?1)))", member("?1")));
    } else {
        sql.push_str(" AND scope NOT IN ('full-scan','single-redo')");
        for i in 0..periods {
            let start = format!("?{}", 2 * i + 2);
            let end = 2 * i + 3;
            sql.push_str(&format!(
                " AND NOT (scope='legacy' AND charge_id NOT GLOB 'queue-cost:v1:*'
                  AND ai_jobs.id IS NOT NULL AND ai_jobs.job_type='repo_card'
                  AND (CASE WHEN funding.id IS NOT NULL THEN json_extract(funding.payload_json,'$.batch')={start}
                      ELSE charged_at BETWEEN {start} AND ?{end} AND {} END))", member(&start)));
        }
    }
    sql
}

pub(crate) fn scan_tokens(conn: &Connection, start: &str) -> Result<i64, String> {
    conn.query_row(&usage_sql(0, true), [start], |r| r.get::<_, i64>(0))
        .map(|n| n.max(0))
        .map_err(|e| format!("全量整理用量读取失败：{e}"))
}

pub(crate) fn remaining(conn: &Connection, start: &str) -> Result<i64, String> {
    let sql = format!(
        "SELECT count(*) FROM ai_jobs WHERE job_type='repo_card'
        AND status IN ('queued','running') AND id NOT GLOB 'card-retry-reserve:*'
        AND (NOT {SCOPED} OR {active}) AND {}",
        member("?1"),
        active = active()
    );
    conn.query_row(&sql, [start], |r| r.get(0))
        .map_err(|e| format!("全量整理计数失败：{e}"))
}

pub(crate) fn completed(conn: &Connection, start: &str, status: &str) -> Result<i64, String> {
    let sql = format!(
        "SELECT count(*) FROM ai_jobs WHERE job_type='repo_card'
        AND status=?2 AND finished_at>=?1 AND {}",
        member("?1")
    );
    conn.query_row(&sql, params![start, status], |r| r.get(0))
        .map_err(|e| format!("全量整理计数失败：{e}"))
}

pub(crate) fn in_batch(c: &Connection, id: &str, start: &str) -> Result<bool, String> {
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM ai_jobs WHERE id=?1 AND {})",
        member("?2")
    );
    c.query_row(&sql, params![id, start], |r| r.get(0))
        .map_err(|e| e.to_string())
}

/// 只读预览，复用认领时的任务范围和预留口径。真正发请求前仍须再次核对。
pub(super) fn can_claim(
    conn: &Connection,
    id: &str,
    ctl: &QueueControl,
    now: &str,
) -> Result<bool, String> {
    if ctl.pause_all_paid_ai || ctl.paused {
        return Ok(false);
    }
    // 与 claim_next 一致，批次剩余额度不足时不能改用日额度。
    if let Some(scan) = ctl.full_scan.as_ref().filter(|_| ctl.full_scan_active(now)) {
        if !crate::spend_contract::fits(conn, &scan.started_at, jobs::CLAIM_RESERVE_TOKENS)? {
            return Ok(false);
        }
    }
    let used = jobs::daily_tokens_used(conn, ctl, now)?;
    if (used as u64).saturating_add(jobs::CLAIM_RESERVE_TOKENS as u64) <= ctl.daily_budget_tokens {
        return Ok(true);
    }
    let start = ctl
        .full_scan
        .as_ref()
        .map(|s| s.started_at.as_str())
        .unwrap_or_default();
    let sql = format!(
        "SELECT coalesce(spend_authorized_until>=?2,0) OR (?3 AND {}) FROM ai_jobs WHERE id=?1",
        member("?4")
    );
    conn.query_row(
        &sql,
        params![id, now, jobs::full_scan_open(conn, ctl, now), start],
        |r| r.get(0),
    )
    .map_err(|_| "无法核对可用额度".into())
}
