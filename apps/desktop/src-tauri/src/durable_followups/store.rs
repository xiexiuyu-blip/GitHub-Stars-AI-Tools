use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Step {
    Pending,
    Done,
    Retry(String),
    Skipped(String),
}

impl Step {
    pub(crate) fn pending(&self) -> bool {
        matches!(self, Self::Pending | Self::Retry(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Work {
    pub batch: String,
    pub repo: String,
    pub readme: Step,
    // GitHub 确认没有 README 时的仓库版本。没有 pushed_at 用空串，未检查用 None。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub absent_at: Option<String>,
    pub queue: Step,
    pub classify: Step,
}

impl Work {
    pub(crate) fn save(
        &self,
        tx: &Transaction<'_>,
        account: &str,
        failed: bool,
    ) -> Result<(), String> {
        let steps = [&self.readme, &self.queue, &self.classify];
        let error = steps.iter().find_map(|s| match s {
            Step::Retry(e) => Some(e),
            _ => None,
        });
        let status = if error.is_some() {
            "failed"
        } else if steps.iter().any(|s| s.pending()) {
            "pending"
        } else {
            "succeeded"
        };
        let payload = serde_json::to_string(self).map_err(|e| e.to_string())?;
        exactly(tx.execute(
            "UPDATE jobs SET payload_json=?3,status=?4,last_error=?5,
             retry_count=retry_count+?7,updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE account_id=?1 AND idempotency_key='stars-follow:v1:'||?2 AND type='sync_stars'
               AND status IN ('pending','failed') AND json_extract(payload_json,'$.batch')=?6",
            params![account, self.repo, payload, status, error, self.batch, failed],
        ))
    }
}

fn exactly(result: rusqlite::Result<usize>) -> Result<(), String> {
    match result {
        Ok(1) => Ok(()),
        Ok(_) => Err("收藏后续步骤未保存，已回滚。".into()),
        Err(e) => Err(format!("收藏后续步骤保存失败：{e}")),
    }
}

// 每个账号保留最新一次提交摘要。每仓的原始批次号永久留在该任务里，重复同步不改写进度。
pub(crate) fn record(
    tx: &Transaction<'_>,
    account: &str,
    new: &[String],
    removed: &[String],
    active: usize,
) -> Result<(), String> {
    let batch: String = tx
        .query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let summary = serde_json::json!({"batch":batch,"active":active,"created":new.len(),"removed":removed.len()});
    exactly(tx.execute("INSERT INTO jobs(id,account_id,type,payload_json,status,idempotency_key)
        VALUES(lower(hex(randomblob(16))),?1,'sync_stars',?2,'succeeded','stars-batch:v1:'||?1)
        ON CONFLICT(idempotency_key) DO UPDATE SET payload_json=excluded.payload_json,
          updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
          WHERE jobs.account_id=excluded.account_id AND jobs.type='sync_stars' AND jobs.status='succeeded'",
        params![account,summary.to_string()]))?;
    record_new(tx, account, new, &batch)?;
    for repo in removed {
        if let Some(mut work) = progress(tx, account, repo)? {
            for step in [&mut work.readme, &mut work.queue, &mut work.classify] {
                if step.pending() {
                    *step = Step::Skipped("已取消收藏".into());
                }
            }
            if pending(tx, account, repo)? {
                work.save(tx, account, false)?;
            }
        }
        // 只取消由本模块排入且还没开始的普通任务，不改人工授权、已开始的请求或用量。
        tx.execute(
            "UPDATE ai_jobs SET status='cancelled',finished_at=updated_at
            WHERE account_id=?1 AND target_id=?2 AND id GLOB 'stars-card:v1:*'
              AND status='queued' AND spend_authorized_until IS NULL",
            params![account, repo],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn pending(conn: &Connection, account: &str, repo: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs WHERE account_id=?1 AND type='sync_stars'
      AND idempotency_key='stars-follow:v1:'||?2 AND status IN ('pending','failed'))",
        params![account, repo],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn progress(
    conn: &Connection,
    account: &str,
    repo: &str,
) -> Result<Option<Work>, String> {
    let data: Option<String> = conn
        .query_row(
            "SELECT payload_json FROM jobs WHERE account_id=?1
        AND type='sync_stars' AND idempotency_key='stars-follow:v1:'||?2",
            params![account, repo],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    data.map(|value| {
        let work: Work = serde_json::from_str(&value).map_err(|_| "无法读取收藏后续进度")?;
        if work.repo != repo || crate::repository_snapshot::github_id(account, repo).is_none() {
            return Err("收藏后续任务与仓库 ID 不一致。".into());
        }
        Ok(work)
    })
    .transpose()
}

pub(super) fn current(conn: &Connection, account: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM (SELECT id,connection_status FROM github_accounts
        ORDER BY updated_at DESC LIMIT 1) WHERE id=?1 AND connection_status='connected')",
        [account],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(super) fn targets(conn: &Connection, account: &str) -> Result<Vec<(String, String)>, String> {
    let mut s = conn
        .prepare(
            "SELECT r.id,r.full_name FROM jobs j JOIN repositories r
       ON r.account_id=j.account_id AND r.id=substr(j.idempotency_key,length('stars-follow:v1:')+1)
       WHERE j.account_id=?1 AND j.type='sync_stars' AND j.status IN ('pending','failed')
       AND j.idempotency_key GLOB 'stars-follow:v1:*' AND r.sync_status='active'
       ORDER BY j.retry_count,r.starred_at DESC,r.id",
        )
        .map_err(|e| e.to_string())?;
    let rows = s
        .query_map([account], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|e| e.to_string())
}

// 让旧仓刷新跳过已明确不存在且没有新推送的 README。不得把改名记录当成待办。
pub(super) fn unchanged_absences(conn: &Connection, account: &str) -> Result<Vec<String>, String> {
    let mut query=conn.prepare(
        "SELECT r.id FROM jobs j JOIN repositories r
           ON r.id=substr(j.idempotency_key,length('stars-follow:v1:')+1) AND r.account_id=j.account_id
         WHERE j.account_id=?1 AND j.type='sync_stars' AND j.idempotency_key GLOB 'stars-follow:v1:*'
           AND r.sync_status='active' AND json_extract(j.payload_json,'$.absentAt')=coalesce(r.pushed_at,'')
           AND NOT EXISTS(SELECT 1 FROM repo_readmes WHERE repo_id=r.id)"
    ).map_err(|e|e.to_string())?;
    let rows = query
        .query_map([account], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|e| e.to_string())
}

pub(crate) fn record_new(
    tx: &Transaction<'_>,
    account: &str,
    new: &[String],
    batch: &str,
) -> Result<(), String> {
    let mut add = tx
        .prepare(
            "INSERT INTO jobs(id,account_id,type,payload_json,status,idempotency_key)
        VALUES(lower(hex(randomblob(16))),?1,'sync_stars',?2,'pending','stars-follow:v1:'||?3)",
        )
        .map_err(|e| e.to_string())?;
    for repo in new {
        let item = Work {
            batch: batch.to_owned(),
            repo: repo.clone(),
            readme: Step::Pending,
            absent_at: None,
            queue: Step::Pending,
            classify: Step::Pending,
        };
        exactly(add.execute(params![
            account,
            serde_json::to_string(&item).map_err(|e| e.to_string())?,
            repo
        ]))?;
    }
    Ok(())
}
