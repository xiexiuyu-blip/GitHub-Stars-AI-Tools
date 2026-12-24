//! 账本写入失败时只保留结算所需数字。恢复先补账，再允许认领；不重发模型请求。
use crate::jobs::{JobFailure, JobRecord, JobSuccess};
use rusqlite::{params, Connection};
use serde_json::json;
use std::path::Path;

pub fn save(
    path: &Path,
    j: &JobRecord,
    now: &str,
    r: &Result<JobSuccess, JobFailure>,
) -> Result<(), String> {
    let (spent, keep) = match r {
        Ok(v) => (v.input_tokens.saturating_add(v.output_tokens), false),
        Err(JobFailure::Unsettled {
            spent_tokens,
            unknown_cost,
            ..
        }) => (*spent_tokens, *unknown_cost),
        _ => return Ok(()),
    };
    let c = crate::v2_ops::open_db(path)?;
    let data = json!({"id":j.id,"attempt":j.attempts,"reserved":j.reserved,"keep":keep,"spent":spent,"at":now});
    let key = format!("spend-due:v1:{}", j.id);
    c.execute("INSERT INTO jobs(id,account_id,type,payload_json,status,idempotency_key)
 SELECT lower(hex(randomblob(16))),account_id,'summarize',?2,'pending',?3 FROM ai_jobs WHERE id=?1 AND attempts=?4 AND status IN ('running','cancelled')
 ON CONFLICT(idempotency_key) DO NOTHING",params![j.id,data.to_string(),key,j.attempts]).map_err(|e|e.to_string())?;
    Ok(())
}
pub fn clear(c: &Connection, id: &str) -> rusqlite::Result<usize> {
    c.execute(
        "DELETE FROM jobs WHERE idempotency_key='spend-due:v1:'||?1 AND type='summarize'",
        [id],
    )
}
pub fn recover(tx: &Connection) -> rusqlite::Result<()> {
    let mut stmt=tx.prepare("SELECT json_extract(payload_json,'$.id'),json_extract(payload_json,'$.attempt'),
 json_extract(payload_json,'$.reserved'),json_extract(payload_json,'$.keep'),json_extract(payload_json,'$.spent'),
 json_extract(payload_json,'$.at'),account_id FROM jobs WHERE type='summarize' AND idempotency_key GLOB 'spend-due:v1:*' AND status='pending'")?;
    let dues = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, bool>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (id, attempt, reserved, keep, spent, at, account) in dues {
        let n=tx.execute("UPDATE ai_jobs SET status=CASE WHEN status='cancelled' THEN status ELSE 'failed' END,
 input_tokens=max(0,input_tokens-?1)+?2,reserved_tokens=0,prompt_version=NULL,updated_at=?3,finished_at=?3,
 error_message='已核对上次用量，请检查整理结果' WHERE id=?4 AND account_id=?5 AND attempts=?6 AND status IN ('running','cancelled')",
 params![if keep{0}else{reserved},spent,at,id,account,attempt])?;
        if n != 1 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        if !keep {
            tx.execute(
                "DELETE FROM ai_jobs WHERE id=?1 AND target_id=?2 AND status='running'",
                params![
                    format!("card-retry-reserve:{id}:{attempt}"),
                    format!("legacy-card-retry-reserve:{id}:{attempt}")
                ],
            )?;
        }
        clear(tx, &id)?;
    }
    Ok(())
}
