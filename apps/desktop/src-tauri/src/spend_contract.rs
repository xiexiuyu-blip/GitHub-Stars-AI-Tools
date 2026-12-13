//! 一次确认绑定当前账号、仓库和任务身份。040 的 jobs 存不可复用的收据和成员索引。
use crate::jobs;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub preview_id: String,
    pub account_id: String,
    pub count: i64,
    pub estimate_tokens: i64,
    pub stop_tokens: i64,
    pub expires_at: String,
    pub duration_seconds: i64,
}
pub const STALE: &str = "整理范围或用量预估已变化，请刷新后重新确认。";
const TTL: i64 = 300;
fn candidates(c: &Connection) -> Result<Vec<(String, String, String, bool)>, String> {
    let sql = format!(
        "SELECT repositories.account_id,repositories.id,coalesce(j.id,''),coalesce(j.status='running',0)
 FROM repositories LEFT JOIN repo_ai_documents ON repo_ai_documents.repo_id=repositories.id
 LEFT JOIN ai_jobs j ON j.target_id=repositories.id AND j.account_id=repositories.account_id
 AND j.target_type='repository' AND j.job_type='repo_card' AND j.status IN ('running','queued')
 WHERE repositories.sync_status='active' AND {} AND {}
 AND (j.id IS NOT NULL OR trim(coalesce(repo_ai_documents.card_json,''))='' OR ({}))
 ORDER BY repositories.id",
        crate::durable_followups::authorization::CURRENT_REPOSITORY,
        crate::card_handler::NOT_CONFIRMED_SQL,
        crate::card_handler::outdated_sql()
    );
    let mut st = c.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}
pub fn preview(c: &Connection, issued: &str) -> Result<Option<Preview>, String> {
    let rows = candidates(c)?;
    let Some((account, _, _, _)) = rows.first() else {
        return Ok(None);
    };
    let count = rows.len() as i64;
    let unit = crate::card_handler::recent_avg_tokens_per_card(c)?.unwrap_or(9000);
    let estimate_tokens = unit.saturating_mul(count);
    let last:String=c.query_row("SELECT coalesce(max(idempotency_key),'') FROM jobs WHERE idempotency_key GLOB 'spend-batch:v1:*'",[],|r|r.get(0)).map_err(|e|e.to_string())?;
    let input = serde_json::to_vec(&(&rows, unit, issued, last)).map_err(|e| e.to_string())?;
    let preview_id = format!("{issued}|{:x}", Sha256::digest(input));
    Ok(Some(Preview {
        preview_id,
        account_id: account.clone(),
        count,
        estimate_tokens,
        stop_tokens: estimate_tokens.saturating_mul(4),
        expires_at: jobs::shift_db_time(issued, TTL)?,
        duration_seconds: jobs::FULL_SCAN_SECS,
    }))
}
pub fn validate(tx: &Transaction<'_>, now: &str, token: &str) -> Result<Preview, String> {
    let (issued, _) = token.split_once('|').ok_or(STALE)?;
    if issued > now || jobs::shift_db_time(issued, TTL)?.as_str() <= now {
        return Err(STALE.into());
    }
    let p = preview(tx, issued)?.ok_or("没有需要整理的仓库了。")?;
    if p.preview_id != token || jobs::spend_blocked_by_unsettled(tx)? {
        return Err(STALE.into());
    }
    Ok(p)
}
pub fn freeze(tx: &Transaction<'_>, p: &Preview, now: &str) -> Result<(), String> {
    let mut save=tx.prepare("INSERT INTO jobs(id,account_id,type,payload_json,status,idempotency_key) VALUES(lower(hex(randomblob(16))),?1,'summarize',?2,'succeeded',?3)").map_err(|e|e.to_string())?;
    let rows = candidates(tx)?;
    if rows.len() as i64 != p.count {
        return Err(STALE.into());
    }
    // 预览包含在途进度，已经认领的请求保留原额度来源。状态变化也会令预览失效。
    let prior: Vec<_> = rows
        .iter()
        .filter(|row| row.3)
        .map(|row| row.2.as_str())
        .collect();
    let receipt = serde_json::json!({"preview":p,"alreadyRunning":prior,"start":now,"until":jobs::shift_db_time(now,jobs::FULL_SCAN_SECS)?});
    save.execute(params![
        p.account_id,
        receipt.to_string(),
        format!("spend-batch:v1:{now}")
    ])
    .map_err(|_| STALE)?;
    for (account, target, job, running) in rows {
        if running {
            continue;
        }
        if job.is_empty() || account != p.account_id {
            return Err(STALE.into());
        }
        let row = serde_json::json!({"repo":target,"job":job});
        save.execute(params![
            account,
            row.to_string(),
            format!("spend-member:v1:{now}:{job}")
        ])
        .map_err(|_| STALE)?;
    }
    Ok(())
}
/// 查不到收据的旧时段只沿用旧记录的统计口径。撤销后返回负上限，让零用量也无法继续，
/// 避免返回 None 后被认作没有收据的旧窗口。原始停止线仍保存在历史回执中。
pub fn limit(c: &Connection, start: &str) -> Result<Option<i64>, String> {
    c.query_row("SELECT CASE WHEN json_extract(payload_json,'$.revokedByRestore')=1 THEN -1 ELSE json_extract(payload_json,'$.preview.stopTokens') END FROM jobs WHERE idempotency_key='spend-batch:v1:'||?1 AND type='summarize'",[start],|r|r.get(0)).optional().map_err(|_|"无法核对本轮用量上限".into())
}
pub fn fits(c: &Connection, start: &str, additional: i64) -> Result<bool, String> {
    let Some(limit) = limit(c, start)? else {
        return Ok(true);
    };
    let used = crate::durable_followups::authorization::scan_tokens(c, start)?;
    Ok(used.saturating_add(additional) <= limit)
}
