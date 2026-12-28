use super::*;
use rusqlite::Transaction;

pub(super) fn archive_prior(
    tx: &Transaction<'_>,
    id: &str,
    scope: &str,
    batch: &str,
    cutoff: &str,
) -> Result<(), String> {
    let (prior,old_batch,at,input,output):(String,String,String,i64,i64)=tx.query_row(
        "SELECT spend_scope,coalesce((SELECT json_extract(payload_json,'$.batch') FROM jobs
        WHERE idempotency_key='spend-claim:v1:'||ai_jobs.id),''),updated_at,input_tokens,output_tokens
        FROM ai_jobs WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(|e|e.to_string())?;
    if input + output == 0 {
        return Ok(());
    }
    // 下一次认领可能复用同一序号，甚至在同一毫秒发生。先在原事务内留住
    // 能精确对应的旧凭据，再改用途、归档或覆盖认领行。
    estimates::preserve_claim_time(tx, id).map_err(|e| e.to_string())?;
    if prior == scope && at.as_str() > cutoff && (prior != "full-scan" || old_batch == batch) {
        return Ok(());
    }
    let history = format!("queue-cost:v1:{old_batch}|");
    let archive:String = tx.query_row("INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,input_tokens,output_tokens,spend_scope,provider,model,prompt_version,created_at,updated_at,finished_at)
        SELECT ?2||lower(hex(randomblob(16))),account_id,'problem_answer','query','legacy-'||lower(hex(randomblob(16))),'succeeded',
        input_tokens,output_tokens,spend_scope,provider,model,prompt_version,created_at,updated_at,updated_at
        FROM ai_jobs WHERE id=?1 RETURNING id",params![id,history],|r|r.get(0)).map_err(|e|format!("保全上次费用失败：{e}"))?;
    estimates::move_to(tx, id, &archive).map_err(|e| e.to_string())?;
    tx.execute(
        "UPDATE ai_jobs SET input_tokens=0,output_tokens=0 WHERE id=?1",
        [id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn admit_card_send(
    path: &Path,
    job: &JobRecord,
    seq: i64,
    spent: u64,
    estimate: u64,
) -> Result<i64, String> {
    let _active = job.enter_library(path)?;
    with_paid_control(&queue_control_path(path), |ctl| {
        let mut c = open_db(path)?;
        let now = now_db_time();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let nonce = job
            .claim_nonce
            .as_deref()
            .ok_or("AI 额度：缺少本次认领的发送凭据。")?;
        authorization::running_grant(&tx, &job.id, ctl, &now, Some(job))?;
        let extra:i64=tx.query_row("SELECT coalesce((SELECT input_tokens FROM ai_jobs WHERE id=?1 AND status='running'),0)",
            [format!("card-retry-reserve:{}:{}",job.id,job.attempts)],|r|r.get(0)).map_err(|e|e.to_string())?;
        let total = super::reserve_more(
            &tx,
            ctl,
            &now,
            &job.id,
            job.attempts,
            job.reserved,
            extra,
            spent,
            estimate,
        )?;
        let changed=tx.execute("UPDATE jobs SET payload_json=json_set(payload_json,'$.seq',?3,'$.prior',?4,'$.estimate',?5,'$.initial',?6)
            WHERE idempotency_key='spend-claim:v1:'||?1 AND json_extract(payload_json,'$.nonce')=?2
            AND json_extract(payload_json,'$.seq')=?3-1 AND json_extract(payload_json,'$.closed')=0",
            params![job.id,nonce,seq,spent,estimate,job.reserved]).map_err(|e|e.to_string())?;
        if changed != 1 {
            return Err("AI 额度：发送凭据已失效，未发出重复请求。".into());
        }
        let settled = i64::try_from(spent).map_err(|_| "实付超出账本范围")?;
        tx.execute(
            "UPDATE ai_jobs SET reserved_tokens=max(0,?2-?3) WHERE id=?1",
            params![job.id, job.reserved, settled],
        )
        .map_err(|e| e.to_string())?;
        tx.execute("UPDATE ai_jobs SET reserved_tokens=max(0,input_tokens-max(0,?2-?3)) WHERE id=?1 AND status='running'",
            params![format!("card-retry-reserve:{}:{}",job.id,job.attempts),settled,job.reserved]).map_err(|e|e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(total)
    })
}

pub(super) fn current_claim(c: &Connection, job: &JobRecord) -> Result<bool, String> {
    let Some(nonce) = &job.claim_nonce else {
        return Ok(true);
    };
    c.query_row(
        "SELECT exists(SELECT 1 FROM jobs WHERE idempotency_key='spend-claim:v1:'||?1
        AND json_extract(payload_json,'$.nonce')=?2 AND json_extract(payload_json,'$.closed')=0)",
        params![job.id, nonce],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}
