//! 新收藏只享受排队之后明确授予的例外。队列已有的单行授权只由用户重做操作写入。
use crate::{
    jobs::{self, BudgetGate, JobRecord, QueueControl},
    v2_ops::open_db,
};
use rusqlite::{params, Connection};
use std::path::Path;

const ACTIVE: &str = "EXISTS(SELECT 1 FROM repositories r
    WHERE r.id=ai_jobs.target_id AND r.account_id=ai_jobs.account_id AND r.sync_status='active'
    AND r.account_id=(SELECT CASE WHEN connection_status='connected' THEN id END
      FROM github_accounts ORDER BY updated_at DESC LIMIT 1))";

pub(crate) fn append_claim_filter(
    sql: &mut String,
    bound: &mut Vec<String>,
    gate: &BudgetGate,
    spending_open: bool,
    now: &str,
) {
    sql.push_str(" AND (ai_jobs.id NOT GLOB 'stars-card:v1:*' OR (");
    sql.push_str(ACTIVE);
    if !spending_open {
        // full_scan_periods 最后一项才可能是进行中的全量整理。时间相同也不能推断先后。
        let start = gate
            .full_scan_periods
            .last()
            .filter(|p| gate.unlimited && p.finished_at == now)
            .map(|p| p.started_at.clone())
            .unwrap_or_default();
        sql.push_str(" AND (ai_jobs.created_at < ? OR ai_jobs.spend_authorized_until >= ?)");
        bound.extend([start, now.to_owned()]);
    }
    sql.push_str("))");
}

pub(crate) fn eligible_in_scan(
    conn: &Connection,
    id: &str,
    control: &QueueControl,
) -> Result<bool, String> {
    if !id.starts_with("stars-card:v1:") {
        return Ok(true);
    }
    let Some(scan) = &control.full_scan else {
        return Ok(false);
    };
    conn.query_row(
        "SELECT created_at < ?2 FROM ai_jobs WHERE id=?1",
        params![id, scan.started_at],
        |r| r.get(0),
    )
    .map_err(|e| format!("无法核对整理授权：{e}"))
}

/// 认领和实际调用之间可能切换账号、暂停或调低额度。预留已计入用量。
pub(crate) fn before_request(path: &Path, job: &JobRecord) -> Result<(), String> {
    if !job.id.starts_with("stars-card:v1:") {
        return Ok(());
    }
    let control = jobs::read_control(&jobs::queue_control_path(path));
    let conn = open_db(path)?;
    if control.paused || jobs::spend_blocked_by_unsettled(&conn)? {
        return Err("整理已暂停或有未结算用量".into());
    }
    let now = jobs::now_db_time();
    let authorized:bool=conn.query_row(&format!("SELECT COALESCE(spend_authorized_until >= ?4,0)
        FROM ai_jobs WHERE id=?1 AND account_id=?2 AND target_id=?3 AND status='running' AND {ACTIVE}"),
        params![job.id,job.account_id,job.target_id,now], |r|r.get(0)).map_err(|_|"账号或收藏状态已变化")?;
    if authorized
        || (jobs::full_scan_open(&conn, &control, &now)
            && eligible_in_scan(&conn, &job.id, &control)?)
    {
        return Ok(());
    }
    if control.daily_budget_tokens == 0
        || jobs::daily_tokens_used(&conn, &control, &now)? as u64 > control.daily_budget_tokens
    {
        return Err("整理额度不足，已停止请求".into());
    }
    Ok(())
}
