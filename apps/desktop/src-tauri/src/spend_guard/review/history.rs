//! 旧 046 只有任务级的最后一次认领。估算键按字节长度拆分，任务 id 自身可以含冒号。
use super::{invalid, jobs, INVALID};
use rusqlite::Row;
use serde::Deserialize;

#[derive(Deserialize)]
struct Funding {
    repo: String,
    scope: String,
    claimed: String,
    attempt: i64,
    nonce: String,
    closed: i64,
    seq: i64,
}

fn nonce(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn attempt_key(key: &str) -> Option<(&str, i64, &str)> {
    let interrupted = key.strip_prefix("interrupted:");
    let (len, tail) = interrupted.unwrap_or(key).split_once(':')?;
    let (id, suffix) = tail.split_at_checked(len.parse().ok()?)?;
    let rest = suffix.strip_prefix(':')?;
    let (n, token) = if interrupted.is_some() {
        (rest, "")
    } else {
        rest.split_once(':')?
    };
    let attempt = n.parse::<i64>().ok()?;
    if id.is_empty()
        || len != id.len().to_string()
        || attempt < 0
        || n != attempt.to_string()
        || (!token.is_empty() && !nonce(token))
    {
        return None;
    }
    Some((id, attempt, token))
}

fn valid(at: &str) -> Result<(), String> {
    jobs::parse_db_time(at)
        .map(|_| ())
        .map_err(|_| INVALID.into())
}

pub(super) fn time(row: &Row<'_>) -> Result<(String, bool), String> {
    if let Some(kind) = row
        .get::<_, Option<String>>("explicit_time")
        .map_err(invalid)?
    {
        if kind != "text" {
            return Err(INVALID.into());
        }
        return Ok((row.get(2).map_err(invalid)?, false));
    }
    let text = |field: &str| row.get::<_, String>(field).map_err(invalid);
    let optional = |field: &str| row.get::<_, Option<String>>(field).map_err(invalid);
    let owner = text("owner")?;
    let key: String = row.get(0).map_err(invalid)?;
    let key = key.strip_prefix("spend-estimate:v1:").ok_or(INVALID)?;
    let booked = text("booked")?;
    valid(&booked)?;
    let job_type = text("job_type")?;
    let target = text("target_id")?;
    let current = optional("funding")?;
    let parts: i64 = row.get("parts").map_err(invalid)?;
    let parsed = attempt_key(key);
    if let Some(retry) = key.strip_prefix("retry:") {
        let (id, n, _) = attempt_key(retry).ok_or(INVALID)?;
        if owner != format!("card-retry-reserve:{id}:{n}")
            || target != format!("legacy-{owner}")
            || job_type != "repo_card"
        {
            return Err(INVALID.into());
        }
    } else if owner.starts_with("queue-cost:v1:") {
        // 归档改变 owner 和目标，原任务后续的认领、结束时间都不再属于这笔钱。
        if job_type != "problem_answer" || !target.starts_with("legacy-") || parsed.is_none() {
            return Err(INVALID.into());
        }
        return Ok((booked, true));
    } else if let Some((id, _, _)) = parsed {
        if id != owner {
            return Err(INVALID.into());
        }
    } else if key != owner
        && (key.is_empty()
            || key.contains(':')
            || current.is_some()
            || parts != 1
            || row.get::<_, i64>("attempts").map_err(invalid)? != 0)
    {
        return Err(INVALID.into());
    }
    let started = optional("started_at")?;
    let finished = optional("finished_at")?;
    let updated = text("updated_at")?;
    for stamp in [started.as_ref(), finished.as_ref(), Some(&updated)]
        .into_iter()
        .flatten()
    {
        valid(stamp)?;
    }
    if let Some(raw) = current {
        let f: Funding = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        valid(&f.claimed)?;
        let scope: String = row.get(1).map_err(invalid)?;
        if f.closed != 1
            || f.attempt < 1
            || f.seq < 0
            || !nonce(&f.nonce)
            || job_type != "repo_card"
            || f.repo != target
            || f.scope != scope
        {
            return Err(INVALID.into());
        }
        if jobs::estimates::claim_key(&owner, f.attempt, Some(&f.nonce)) == key {
            return Ok((f.claimed, false));
        }
        // 重试会重置序号，暂停会回减。只有独立、严格更晚且被任务状态印证的
        // 已结束认领，才能解释不匹配。相同毫秒和同一个 nonce 都不构成证据。
        let (_, _, token) = parsed.ok_or(INVALID)?;
        if token == f.nonce
            || f.claimed <= booked
            || f.claimed > updated
            || started.as_ref().is_some_and(|t| t != &f.claimed)
            || finished.as_ref().is_some_and(|t| t < &f.claimed)
        {
            return Err(INVALID.into());
        }
        return Ok((booked, true));
    }
    // 无认领的旧版单笔记录仍沿用原费用时间；不能把保留的任务时间分配给多笔。
    if parts > 1
        || started.as_ref().is_some_and(|s| s > &booked)
        || (started.is_none() && finished.as_ref().is_some_and(|s| s > &booked))
    {
        return Ok((booked, true));
    }
    if let Some(at) = started.or(finished) {
        return Ok((at, false));
    }
    if row.get::<_, bool>("preserved").map_err(invalid)? && updated <= booked {
        return Ok((updated, false));
    }
    Err(INVALID.into())
}
