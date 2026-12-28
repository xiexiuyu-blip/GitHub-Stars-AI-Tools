//! 估值已经在 ai_jobs 的原金额内。此处仅标明其中多少待核对及所属认领，不另外计费。
use super::{JobRecord, JobSuccess};
use rusqlite::{params, Connection, OptionalExtension, Result};

/// 最后一次已发送但未拿到完整回执。估算偏低不能释放认领中尚未结清的部分。
pub(crate) fn unresolved(initial: i64, extra: i64, known: u64, missing: u64) -> u64 {
    let held = initial.saturating_add(extra).max(0) as u64;
    held.saturating_sub(known).max(missing)
}

/// 对用途统计与授权 SQL 共用；过窗的实付滚出，尚无回执的金额继续保护。
// 结转后保留原估值与认领。按请求时间单独归入窗口，不能被任务重排或迟到回执刷新。
pub(crate) const PENDING_CTE: &str = "estimate_parts AS (
    SELECT json_extract(payload_json,'$.owner') AS owner,json_extract(payload_json,'$.tokens') AS tokens,
      coalesce(json_extract(payload_json,'$.known'),0) AS known,
      json_extract(payload_json,'$.requestedAt') AS requested,
      coalesce(json_extract(payload_json,'$.actual'),0) AS actual,
      coalesce(json_extract(payload_json,'$.carriedTokens')=json_extract(payload_json,'$.tokens')
        AND json_extract(payload_json,'$.carriedKnown')=json_extract(payload_json,'$.known')
        AND json_type(payload_json,'$.carriedAt')='text' AND json_type(payload_json,'$.requestedAt')='text',0) AS carried
    FROM jobs WHERE type='summarize' AND status='succeeded' AND idempotency_key GLOB 'spend-estimate:v1:*'
    ),pending_cost AS (
    SELECT owner,sum(CASE WHEN carried=0 THEN tokens ELSE 0 END) AS amount,
      sum(CASE WHEN carried THEN tokens ELSE 0 END) AS carried,
      sum(CASE WHEN carried AND requested>?1 THEN tokens ELSE 0 END) AS recent,
      sum(CASE WHEN carried THEN known ELSE 0 END + actual) AS dated,
      sum(CASE WHEN requested>?1 THEN (CASE WHEN carried THEN known ELSE 0 END + actual) ELSE 0 END) AS recent_paid
    FROM estimate_parts GROUP BY owner)";

pub(crate) fn rolling_tokens(c: &Connection, cutoff: &str, tag: Option<&str>) -> Result<i64> {
    let sql = format!("WITH {PENDING_CTE} SELECT coalesce(sum(CASE WHEN
        (CASE WHEN status IN ('queued','running') THEN updated_at ELSE finished_at END)>?1
        THEN input_tokens+output_tokens-coalesce(p.carried+p.dated,0) ELSE min(reserved_tokens+coalesce(p.amount,0),input_tokens+output_tokens) END+coalesce(p.recent+p.recent_paid,0)),0)
        FROM ai_jobs LEFT JOIN pending_cost p ON p.owner=ai_jobs.id
        WHERE ?2 IS NULL OR ai_jobs.prompt_version=?2");
    c.query_row(&sql, params![cutoff, tag], |r| r.get(0))
}

pub(crate) fn key(job: &JobRecord) -> String {
    claim_key(&job.id, job.attempts, job.claim_nonce.as_deref())
}

pub(crate) fn claim_key(id: &str, attempt: i64, nonce: Option<&str>) -> String {
    format!("{}:{id}:{attempt}:{}", id.len(), nonce.unwrap_or(""))
}

/// 仅在包含原金额变更的同一事务内调用。正常回执不额外生成记录。
pub(crate) fn mark(c: &Connection, owner: &str, key: &str, tokens: i64, known: i64) -> Result<()> {
    if tokens == 0 {
        return Ok(());
    }
    let count = c.execute("INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
        SELECT lower(hex(randomblob(16))),account_id,'summarize','succeeded','spend-estimate:v1:'||?2,
        json_object('owner',id,'tokens',?3,'known',?4,'requestedAt',coalesce(started_at,finished_at,updated_at)) FROM ai_jobs WHERE id=?1
        ON CONFLICT(idempotency_key) DO NOTHING",params![owner,key,tokens,known])?;
    if count != 1 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    Ok(())
}

pub(crate) fn mark_retry(c: &Connection, key: &str, id: &str, attempt: i64) -> Result<()> {
    let row = format!("card-retry-reserve:{id}:{attempt}");
    let held: Option<i64> = c
        .query_row(
            "SELECT input_tokens FROM ai_jobs WHERE id=?1 AND target_id=?2 AND status='running'",
            params![row, format!("legacy-card-retry-reserve:{id}:{attempt}")],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(tokens) = held {
        mark(c, &row, &format!("retry:{key}"), tokens, 0)?;
    }
    Ok(())
}

pub(super) fn preserve_claim_time(c: &Connection, id: &str) -> Result<()> {
    let original:Option<(i64,String,String)>=c.query_row(
        "SELECT json_extract(f.payload_json,'$.attempt'),json_extract(f.payload_json,'$.nonce'),
            json_extract(f.payload_json,'$.claimed')
         FROM ai_jobs a JOIN jobs f ON f.idempotency_key='spend-claim:v1:'||a.id
         WHERE a.id=?1 AND f.account_id=a.account_id AND f.type='summarize' AND f.status='succeeded'
           AND json_extract(f.payload_json,'$.closed')=1 AND json_extract(f.payload_json,'$.repo')=a.target_id
           AND json_extract(f.payload_json,'$.scope')=a.spend_scope AND json_extract(f.payload_json,'$.attempt')>0
           AND json_extract(f.payload_json,'$.seq')>=0 AND length(json_extract(f.payload_json,'$.nonce'))=32
           AND json_extract(f.payload_json,'$.nonce') NOT GLOB '*[^0-9a-f]*'",
        [id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    if let Some((attempt, nonce, at)) = original {
        let key = claim_key(id, attempt, Some(&nonce));
        c.execute("UPDATE jobs SET payload_json=json_set(payload_json,'$.requestedAt',?3)
            WHERE idempotency_key='spend-estimate:v1:'||?2 AND json_extract(payload_json,'$.owner')=?1
              AND json_type(payload_json,'$.requestedAt') IS NULL AND json_extract(payload_json,'$.tokens')>0
              AND account_id=(SELECT account_id FROM ai_jobs WHERE id=?1)",params![id,key,at])?;
    }
    Ok(())
}

/// 当前任务换用途或过窗后，原用量按旧时间归档。估值也随原费用行移动。
pub(super) fn move_to(c: &Connection, old: &str, new: &str) -> Result<()> {
    c.execute(
        "UPDATE jobs SET payload_json=json_set(payload_json,'$.owner',?2)
        WHERE type='summarize' AND idempotency_key GLOB 'spend-estimate:v1:*'
        AND json_extract(payload_json,'$.owner')=?1",
        params![old, new],
    )?;
    Ok(())
}

/// JobSuccess 是一次认领的累计回执。只能替换同一物理尝试留下的估值；
// 无论任务已取消、又被认领还是已归档，绝不覆盖任务状态或其他认领的费用。
pub(super) fn reconcile(c: &Connection, key: &str, success: &JobSuccess) -> Result<bool> {
    if success.estimated_tokens > 0 {
        return Ok(false);
    }
    reconcile_amount(c, key, success.input_tokens, success.output_tokens)
}

pub(crate) fn reconcile_amount(c: &Connection, key: &str, input: u64, output: u64) -> Result<bool> {
    let saved:Option<(String,i64,i64,i64)>=c.query_row(
        "SELECT json_extract(payload_json,'$.owner'),json_extract(payload_json,'$.tokens'),json_extract(payload_json,'$.known'),
         coalesce(json_extract(payload_json,'$.originalOutput'),0)
         FROM jobs WHERE type='summarize' AND idempotency_key='spend-estimate:v1:'||?1",[key],
         |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
    let Some((owner, unknown, known, prior_output)) = saved else {
        return Ok(false);
    };
    if unknown == 0 {
        return Ok(true);
    }
    let changed = c.execute(
        "UPDATE ai_jobs SET input_tokens=input_tokens-(?2+?3-?6)+?4,output_tokens=output_tokens-?6+?5
        WHERE id=?1 AND input_tokens>=?2+?3-?6 AND output_tokens>=?6 AND ?6 BETWEEN 0 AND ?2+?3",
        params![owner, unknown, known, input, output,prior_output],
    )?;
    if changed != 1 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    // 同次认领的追加预留不再保留为第二笔待核对用量。
    let retry_key = format!("spend-estimate:v1:retry:{key}");
    c.execute("DELETE FROM ai_jobs WHERE status='cancelled' AND target_id GLOB 'legacy-card-retry-reserve:*'
        AND id=(SELECT json_extract(payload_json,'$.owner') FROM jobs WHERE idempotency_key=?1)",[&retry_key])?;
    c.execute("DELETE FROM jobs WHERE idempotency_key=?1", [&retry_key])?;
    c.execute(
        "UPDATE jobs SET payload_json=json_set(payload_json,'$.tokens',0,'$.known',0,
          '$.actual',CASE WHEN json_extract(payload_json,'$.requestedAt') IS NOT NULL THEN ?2 ELSE 0 END)
        WHERE idempotency_key='spend-estimate:v1:'||?1",
        params![key,input.saturating_add(output)],
    )?;
    Ok(true)
}
