//! 启动时先核对旧认领的发送凭据。没有物理发送才释放，已发但无回执不自动重发。
use super::{estimates, CLAIM_RESERVE_TOKENS};
use rusqlite::{params, Connection, Result};

pub(super) fn recover(c: &Connection, not_before: &str) -> Result<usize> {
    let mut stmt=c.prepare("SELECT a.id,a.attempts,a.status,a.reserved_tokens,
        json_extract(f.payload_json,'$.nonce'),json_extract(f.payload_json,'$.seq'),
        json_extract(f.payload_json,'$.prior'),json_extract(f.payload_json,'$.initial'),
        json_extract(f.payload_json,'$.estimate'),
        coalesce((SELECT input_tokens FROM ai_jobs WHERE id='card-retry-reserve:'||a.id||':'||a.attempts),0)
        FROM ai_jobs a JOIN jobs f ON f.idempotency_key='spend-claim:v1:'||a.id AND f.account_id=a.account_id
        WHERE a.status IN ('running','cancelled') AND coalesce(a.prompt_version,'')<>'accounting-unsettled'
        AND f.type='summarize' AND json_extract(f.payload_json,'$.seq') IS NOT NULL
        AND json_extract(f.payload_json,'$.closed')=0 AND json_extract(f.payload_json,'$.repo')=a.target_id
        AND json_extract(f.payload_json,'$.attempt')=a.attempts AND json_extract(f.payload_json,'$.claimed')=a.started_at")?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, Option<i64>>(7)?,
                r.get::<_, Option<i64>>(8)?,
                r.get::<_, i64>(9)?,
            ))
        })?
        .collect::<Result<Vec<_>>>()?;
    let mut requeued = 0;
    for (id, attempt, status, held, nonce, seq, prior, initial, last, extra) in rows {
        let initial = initial.unwrap_or(if seq == 0 { held } else { CLAIM_RESERVE_TOKENS });
        if seq < 0 || prior < 0 || initial < 0 || extra < 0 || last.is_some_and(|n| n < 0) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if seq == 0 {
            requeued += usize::from(status == "running");
            c.execute("UPDATE ai_jobs SET status=CASE WHEN status='cancelled' THEN status ELSE 'queued' END,
                input_tokens=max(0,input_tokens-?2),reserved_tokens=0,started_at=NULL,error_kind='interrupted',
                not_before=?3 WHERE id=?1",params![id,initial,not_before])?;
        } else {
            let pending = i64::try_from(estimates::unresolved(
                initial,
                extra,
                prior as u64,
                last.unwrap_or_default() as u64,
            ))
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
            c.execute("UPDATE ai_jobs SET status=CASE WHEN status='cancelled' THEN status ELSE 'failed' END,
                input_tokens=max(0,input_tokens-?2)+?3+?4,reserved_tokens=0,error_kind='interrupted',
                error_message='上次请求未收到用量回执，待核对。',finished_at=updated_at
                WHERE id=?1",params![id,initial,prior,pending])?;
            let key = estimates::claim_key(&id, attempt, Some(&nonce));
            estimates::mark(c, &id, &key, pending, prior)?;
        }
        c.execute(
            "DELETE FROM ai_jobs WHERE id=?1 AND target_id=?2 AND status='running'",
            params![
                format!("card-retry-reserve:{id}:{attempt}"),
                format!("legacy-card-retry-reserve:{id}:{attempt}")
            ],
        )?;
        c.execute("UPDATE jobs SET payload_json=json_set(payload_json,'$.closed',1)
            WHERE idempotency_key='spend-claim:v1:'||?1 AND json_extract(payload_json,'$.nonce')=?2",params![id,nonce])?;
    }
    // 044 以前的混合历史不猜性质。只拆出明确记录的在途部分，不把旧实付变成估值。
    c.execute(
        "UPDATE ai_jobs SET input_tokens=max(0,input_tokens-reserved_tokens),reserved_tokens=0
        WHERE status='running' AND spend_scope='background' AND target_id LIKE 'legacy-%' AND
        prompt_version IN ('legacy','embedding') AND started_at IS NULL",
        [],
    )?;
    let mut st=c.prepare("SELECT id,attempts,min(input_tokens+output_tokens,reserved_tokens)
        FROM ai_jobs WHERE status='running' AND reserved_tokens>0 AND coalesce(prompt_version,'')<>'accounting-unsettled'")?;
    let old = st
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>>>()?;
    for (id, attempt, held) in old {
        estimates::mark(
            c,
            &id,
            &format!("interrupted:{}:{id}:{attempt}", id.len()),
            held,
            0,
        )?;
    }
    Ok(requeued)
}
