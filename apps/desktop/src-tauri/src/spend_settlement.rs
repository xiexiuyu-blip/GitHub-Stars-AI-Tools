//! 结算失败只保存原认领身份与数字。重开先修原行，不插费用行、不重发请求。
use crate::jobs::{self, estimates, JobFailure, JobRecord, JobSuccess};
use rusqlite::{params, Connection};
use serde_json::json;
use std::path::Path;

#[cfg(test)]
mod tests;

pub fn save(
    path: &Path,
    j: &JobRecord,
    at: &str,
    result: &Result<JobSuccess, JobFailure>,
) -> Result<(), String> {
    let (input, output, estimated, keep, confirmed) = match result {
        Ok(v) => (
            v.input_tokens,
            v.output_tokens,
            v.estimated_tokens,
            false,
            v.estimated_tokens == 0,
        ),
        Err(JobFailure::UnknownReceipt {
            spent_tokens,
            estimated_tokens,
            ..
        }) => (*spent_tokens, 0, *estimated_tokens, false, false),
        Err(JobFailure::Unsettled {
            spent_tokens,
            unknown_cost,
            ..
        }) => (
            *spent_tokens,
            0,
            if *unknown_cost {
                j.reserved.max(0) as u64
            } else {
                0
            },
            *unknown_cost,
            false,
        ),
        _ => return Ok(()),
    };
    let c = jobs::open_db(path)?;
    let claim = estimates::key(j);
    let data = json!({"id":j.id,"attempt":j.attempts,"reserved":j.reserved,"keep":keep,"input":input,"output":output,
        "estimated":estimated,"confirmed":confirmed,"claim":claim,"nonce":j.claim_nonce,"at":at});
    // 即使正常收尾已经把认领关闭，合法迟到回执仍可核对同一估值。
    let changed=c.execute("INSERT INTO jobs(id,account_id,type,payload_json,status,idempotency_key)
        SELECT lower(hex(randomblob(16))),account_id,'summarize',?2,'pending',?3 FROM ai_jobs WHERE id=?1 AND (
            (attempts=?4 AND status IN ('running','cancelled') AND (?5 IS NULL OR EXISTS(
             SELECT 1 FROM jobs WHERE idempotency_key='spend-claim:v1:'||?1 AND json_extract(payload_json,'$.nonce')=?5)))
            OR EXISTS(SELECT 1 FROM jobs WHERE idempotency_key='spend-estimate:v1:'||?6))
        ON CONFLICT(idempotency_key) DO UPDATE SET payload_json=excluded.payload_json
        WHERE jobs.status='pending' AND jobs.account_id=excluded.account_id
          AND json_extract(excluded.payload_json,'$.confirmed')=1
          AND coalesce(json_extract(jobs.payload_json,'$.confirmed'),0)=0",params![j.id,data.to_string(),format!("spend-due:v1:{claim}"),j.attempts,j.claim_nonce,claim]).map_err(|e|e.to_string())?;
    if changed == 0 {
        let already: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM jobs WHERE idempotency_key='spend-due:v1:'||?1)",
                [claim],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !already {
            return Err("结算回执未能保留：原认领已失效。".into());
        }
    }
    Ok(())
}

/// 兼容此前 044 生成的待结记录（只保存 spent 总数且以任务号作键）。
pub fn clear(c: &Connection, id: &str) -> rusqlite::Result<usize> {
    c.execute(
        "DELETE FROM jobs WHERE type='summarize' AND idempotency_key='spend-due:v1:'||?1",
        [id],
    )
}

pub fn recover(tx: &Connection) -> rusqlite::Result<()> {
    replay(tx, None).map(|_| ())
}

pub(crate) fn recover_claim(tx: &Connection, j: &JobRecord) -> rusqlite::Result<bool> {
    replay(tx, Some(&estimates::key(j)))
}

fn replay(tx: &Connection, claim: Option<&str>) -> rusqlite::Result<bool> {
    let mut stmt=tx.prepare("SELECT idempotency_key,json_extract(payload_json,'$.id'),json_extract(payload_json,'$.attempt'),
        json_extract(payload_json,'$.reserved'),json_extract(payload_json,'$.keep'),
        coalesce(json_extract(payload_json,'$.input'),json_extract(payload_json,'$.spent')),
        coalesce(json_extract(payload_json,'$.output'),0),json_extract(payload_json,'$.estimated'),
        coalesce(json_extract(payload_json,'$.confirmed'),0),json_extract(payload_json,'$.at'),account_id,
        json_extract(payload_json,'$.claim'),json_extract(payload_json,'$.nonce')
        FROM jobs WHERE type='summarize' AND idempotency_key GLOB 'spend-due:v1:*' AND status='pending'
        AND (?1 IS NULL OR idempotency_key='spend-due:v1:'||?1)")?;
    let dues = stmt
        .query_map([claim], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, bool>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, bool>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, Option<String>>(11)?,
                r.get::<_, Option<String>>(12)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let found = !dues.is_empty();
    for (
        key,
        id,
        attempt,
        reserved,
        keep,
        input,
        output,
        pending,
        confirmed,
        at,
        account,
        claim,
        nonce,
    ) in dues
    {
        let claim = claim.unwrap_or_else(|| format!("{}:{}:{}:", id.len(), id, attempt));
        let pending = pending.unwrap_or(if keep { reserved } else { 0 });
        let late = confirmed
            && estimates::reconcile_amount(
                tx,
                &claim,
                input
                    .try_into()
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
                output
                    .try_into()
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
            )?;
        if !late {
            let changed=tx.execute("UPDATE ai_jobs SET status=CASE WHEN status='cancelled' THEN status ELSE 'failed' END,
                input_tokens=max(0,input_tokens-?1)+?2+?3, output_tokens=output_tokens+?4,reserved_tokens=0,
                prompt_version=NULL,updated_at=?5,finished_at=?5,error_message='已核对上次用量，请检查整理结果'
                WHERE id=?6 AND account_id=?7 AND attempts=?8 AND status IN ('running','cancelled')
                AND (?9 IS NULL OR EXISTS(SELECT 1 FROM jobs WHERE idempotency_key='spend-claim:v1:'||?6 AND json_extract(payload_json,'$.nonce')=?9))",
                params![reserved,input,pending,output,at,id,account,attempt,nonce])?;
            if changed != 1 {
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }
            estimates::mark(tx, &id, &claim, pending, input)?;
            let retry = format!("card-retry-reserve:{id}:{attempt}");
            let target = format!("legacy-card-retry-reserve:{id}:{attempt}");
            if keep {
                estimates::mark_retry(tx, &claim, &id, attempt)?;
                tx.execute("UPDATE ai_jobs SET status='cancelled',reserved_tokens=0,updated_at=?3,finished_at=?3
                    WHERE id=?1 AND target_id=?2 AND status='running'",params![retry,target,at])?;
            } else {
                tx.execute(
                    "DELETE FROM ai_jobs WHERE id=?1 AND target_id=?2 AND status='running'",
                    params![retry, target],
                )?;
            }
            if let Some(nonce) = nonce {
                tx.execute("UPDATE jobs SET payload_json=json_set(payload_json,'$.closed',1) WHERE idempotency_key='spend-claim:v1:'||?1 AND json_extract(payload_json,'$.nonce')=?2",params![id,nonce])?;
            }
        }
        tx.execute("DELETE FROM jobs WHERE idempotency_key=?1", [key])?;
    }
    Ok(found)
}
