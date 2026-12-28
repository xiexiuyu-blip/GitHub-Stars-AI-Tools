//! 老接口沿用原 ai_jobs 费用行。真实回执先保存数字，最终写入与删除回执同一事务。
use super::{jobs, Reservation, MAX_RECORDED_TOKENS};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

pub(super) fn settle(
    r: &Reservation,
    now: &str,
    provider: &str,
    model: &str,
    input: u64,
    output: u64,
    pending: u64,
) -> Result<bool, String> {
    let mut c = jobs::open_db(&r.database)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let input = input.min(MAX_RECORDED_TOKENS);
    let output = output.min(MAX_RECORDED_TOKENS);
    let saved=tx.execute("INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
        SELECT lower(hex(randomblob(16))),account_id,'summarize','pending','legacy-charge-due:v1:'||id,
        json_object('owner',id,'input',?2,'output',?3,'pending',?4,'at',?5)
        FROM ai_jobs WHERE id=?1 AND (status IN ('running','cancelled') OR (?4=0 AND EXISTS(
            SELECT 1 FROM jobs WHERE idempotency_key='spend-estimate:v1:'||?1 AND account_id=ai_jobs.account_id)))
        ON CONFLICT(idempotency_key) DO NOTHING",params![r.id,input,output,pending.min(input+output),now]).map_err(|e|e.to_string())?;
    if saved == 0 && !has_due(&tx, &r.id).map_err(|e| e.to_string())? {
        return Ok(false);
    }
    tx.commit().map_err(|e| e.to_string())?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let done =
        apply(&tx, &r.id, Some((provider, model))).map_err(|e| format!("用量记账失败：{e}"))?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(done)
}

pub(super) fn has_due(c: &Connection, id: &str) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs WHERE idempotency_key='legacy-charge-due:v1:'||?1)",
        [id],
        |r| r.get(0),
    )
}

pub(crate) fn recover(tx: &Connection) -> rusqlite::Result<()> {
    let mut st=tx.prepare("SELECT json_extract(payload_json,'$.owner') FROM jobs
        WHERE idempotency_key GLOB 'legacy-charge-due:v1:*' AND type='summarize' AND status='pending'")?;
    let ids = st
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        if !apply(tx, &id, None)? {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
    }
    Ok(())
}

fn apply(c: &Connection, id: &str, source: Option<(&str, &str)>) -> rusqlite::Result<bool> {
    let due:Option<(i64,i64,i64,String)>=c.query_row("SELECT json_extract(payload_json,'$.input'),
        json_extract(payload_json,'$.output'),json_extract(payload_json,'$.pending'),json_extract(payload_json,'$.at')
        FROM jobs WHERE idempotency_key='legacy-charge-due:v1:'||?1 AND type='summarize' AND status='pending'",
        [id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
    let Some((input, output, pending, at)) = due else {
        return Ok(false);
    };
    if pending == 0
        && jobs::estimates::reconcile_amount(
            c,
            id,
            u64::try_from(input).map_err(|_| rusqlite::Error::InvalidQuery)?,
            u64::try_from(output).map_err(|_| rusqlite::Error::InvalidQuery)?,
        )?
    {
        c.execute(
            "DELETE FROM jobs WHERE idempotency_key='legacy-charge-due:v1:'||?1",
            [id],
        )?;
        return Ok(true);
    }
    let count=c.execute("UPDATE ai_jobs SET status=CASE WHEN status='cancelled' THEN status ELSE 'succeeded' END,
        provider=coalesce(?2,provider),model=coalesce(?3,model),input_tokens=?4,output_tokens=?5,reserved_tokens=0,
        finished_at=?6,updated_at=?6 WHERE id=?1 AND status IN ('running','cancelled')",
        params![id,source.map(|v|v.0),source.map(|v|v.1),input,output,at])?;
    if count != 1 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    if pending > 0 {
        let known = input
            .checked_add(output)
            .and_then(|v| v.checked_sub(pending))
            .filter(|n| *n >= 0)
            .ok_or(rusqlite::Error::InvalidQuery)?;
        jobs::estimates::mark(c, id, id, pending, known)?;
        c.execute(
            "UPDATE jobs SET payload_json=json_set(payload_json,'$.originalOutput',?2)
            WHERE idempotency_key='spend-estimate:v1:'||?1",
            params![id, output],
        )?;
    }
    c.execute(
        "DELETE FROM jobs WHERE idempotency_key='legacy-charge-due:v1:'||?1",
        [id],
    )?;
    Ok(true)
}
