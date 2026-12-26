//! ai_jobs 的输入输出历史合计已经含预留。分项只拆原金额，绝不再加一次预留。
use rusqlite::Connection;

#[derive(Clone, Copy, Default)]
pub(super) struct Split {
    pub paid: u64,
    pub held: u64,
    pub pending: u64,
    pub carried: u64,
}

pub(super) fn breakdown(c: &Connection, cutoff: &str) -> Result<[Split; 4], String> {
    let mut buckets = [Split::default(); 4];
    let sql=format!("WITH {}, due AS (
            SELECT json_extract(payload_json,'$.id') AS job,json_extract(payload_json,'$.attempt') AS attempt
            FROM jobs WHERE type='summarize' AND status='pending' AND idempotency_key GLOB 'spend-due:v1:*'),
          review AS (
            SELECT job AS owner FROM due UNION SELECT 'card-retry-reserve:'||job||':'||attempt FROM due
            UNION SELECT json_extract(payload_json,'$.owner') FROM jobs
            WHERE type='summarize' AND status='pending' AND idempotency_key GLOB 'legacy-charge-due:v1:*'),
          charges AS (
            SELECT a.spend_scope,a.status,CASE WHEN a.prompt_version='accounting-unsettled' OR a.id IN (SELECT owner FROM review)
                 THEN 1 ELSE 0 END AS reviewing,a.input_tokens+a.output_tokens-coalesce(p.carried+p.dated,0) AS tokens,
                coalesce(p.recent,0) AS recent,coalesce(p.recent_paid,0) AS recent_paid,
                CASE WHEN a.status IN ('queued','running') THEN a.updated_at ELSE a.finished_at END AS at,
                min(a.reserved_tokens,a.input_tokens+a.output_tokens) AS reserve,
                coalesce(p.amount,0) AS pending
            FROM ai_jobs a LEFT JOIN pending_cost p ON p.owner=a.id),
          costs AS (
            SELECT spend_scope, CASE WHEN at>?1 THEN max(0,tokens-reserve-pending) ELSE 0 END+recent_paid AS paid, recent,
                CASE WHEN status='running' AND reviewing=0 THEN reserve ELSE 0 END AS held,
                pending + CASE WHEN status<>'running' OR reviewing=1 THEN reserve ELSE 0 END AS unknown
            FROM charges WHERE at>?1 OR reserve>0 OR pending>0 OR recent>0 OR recent_paid>0)
         SELECT spend_scope,sum(paid),sum(held),sum(unknown),sum(recent) FROM costs GROUP BY spend_scope",crate::jobs::estimates::PENDING_CTE);
    let mut stmt = c.prepare(&sql).map_err(|e| e.to_string())?;
    let mut rows = stmt.query([cutoff]).map_err(|e| e.to_string())?;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let scope: String = row.get(0).map_err(|e| e.to_string())?;
        let index = match scope.as_str() {
            "background" => 0,
            "full-scan" => 1,
            "single-redo" => 2,
            "legacy" => 3,
            _ => return Err(super::policy::UNCERTAIN.into()),
        };
        buckets[index] = Split {
            paid: row.get(1).map_err(|e| e.to_string())?,
            held: row.get(2).map_err(|e| e.to_string())?,
            pending: row.get(3).map_err(|e| e.to_string())?,
            carried: row.get(4).map_err(|e| e.to_string())?,
        };
    }
    Ok(buckets)
}
