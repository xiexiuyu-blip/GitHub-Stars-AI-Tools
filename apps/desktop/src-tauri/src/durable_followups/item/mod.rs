//! 只读当前详情对应的一仓，所有资格都由后端判断。事件只提示重读，不携带状态。
mod queue;
mod retry;
use super::store::{self, Step, Work};
use crate::{jobs, v2_ops::open_db};
pub(crate) use retry::retry;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{path::Path, sync::OnceLock};
pub(crate) const CHANGED: &str = "item-progress-changed";
static NOTIFY: OnceLock<Box<dyn Fn(&str) + Send + Sync>> = OnceLock::new();
pub(crate) fn observe(f: impl Fn(&str) + Send + Sync + 'static) {
    let _ = NOTIFY.set(Box::new(f));
}
pub(crate) fn changed(repo: &str) {
    if let Some(notify) = NOTIFY.get() {
        notify(repo);
    }
}

#[derive(Clone, Copy, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Action {
    Readme,
    Classify,
    Queue,
    Card,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Stage {
    pub state: &'static str,
    pub reason: Option<&'static str>,
    pub retryable: bool,
}
fn stage(state: &'static str) -> Stage {
    Stage {
        state,
        reason: None,
        retryable: false,
    }
}
fn failed(reason: &'static str, retryable: bool) -> Stage {
    Stage {
        state: "failed",
        reason: Some(reason),
        retryable,
    }
}
fn work_stage(step: Option<&Step>, action: Action) -> Stage {
    match step {
        None => stage("none"),
        Some(Step::Pending) => Stage {
            retryable: true,
            ..stage("pending")
        },
        Some(Step::Done) => stage("done"),
        Some(Step::Skipped(_)) => stage("skipped"),
        Some(Step::Retry(reason)) if reason.contains("未能保存") => {
            failed("项目说明未能保存，请检查本机空间", true)
        }
        Some(Step::Retry(_)) => failed(
            match action {
                Action::Readme => "暂时读不到项目说明，请检查网络后重试",
                Action::Classify => "场景归类没有保存",
                _ => "未能加入整理队列",
            },
            true,
        ),
    }
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Progress {
    pub account_id: String,
    pub repo_id: String,
    pub version: String,
    pub has_card: bool,
    pub readme: Stage,
    pub classify: Stage,
    pub queue: Stage,
    pub card: Stage,
    pub readme_hash: Option<String>,
    pub card_stamp: Option<String>,
}
struct Snapshot {
    progress: Progress,
    work: Option<Work>,
    job: Option<queue::CardJob>,
    name: String,
}
pub(crate) const SWITCHED: &str = "账号已切换或未连接，请重新选择项目";
pub(crate) const REMOVED: &str = "已取消收藏或项目已移除";
pub(crate) const STALE: &str = "进度已变化，请按最新状态操作";

fn snapshot(
    conn: &Connection,
    ctl: &jobs::QueueControl,
    account: &str,
    id: &str,
) -> Result<Snapshot, String> {
    if !store::current(conn, account)? {
        return Err(SWITCHED.into());
    }
    let (name,readme_hash,stamp,has_card,confirmed,attempts,assigned):(String,Option<String>,Option<String>,bool,bool,i64,bool)=conn.query_row(
        "SELECT r.full_name,d.content_hash,c.generated_at,trim(ifnull(c.card_json,''))<>'',
        CASE WHEN json_valid(c.card_json) THEN coalesce(json_extract(c.card_json,'$.review_status')='confirmed',0) ELSE 0 END,
        coalesce(j.retry_count,0),EXISTS(SELECT 1 FROM entity_scenarios WHERE entity_id=r.id AND entity_type='repository' AND account_id=r.account_id)
        FROM repositories r LEFT JOIN repo_readmes d ON d.repo_id=r.id
        LEFT JOIN repo_ai_documents c ON c.repo_id=r.id
        LEFT JOIN jobs j ON j.account_id=r.account_id AND j.idempotency_key='stars-follow:v1:'||r.id AND j.type='sync_stars'
        WHERE r.id=?1 AND r.account_id=?2 AND r.sync_status='active'",
        params![id,account],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))
    ).optional().map_err(|_|"暂时无法读取项目进度")?.ok_or(REMOVED)?;
    let work = store::progress(conn, account, id)?;
    let job = queue::latest(conn, account, id)?;
    let mut readme = work_stage(work.as_ref().map(|w| &w.readme), Action::Readme);
    if readme_hash.is_some() {
        readme = stage("done");
    } else if readme.state == "done"
        || (readme.state == "skipped" && work.as_ref().is_some_and(|w| w.absent_at.is_none()))
    {
        readme = stage("none");
    }
    let mut classify = work_stage(work.as_ref().map(|w| &w.classify), Action::Classify);
    if work
        .as_ref()
        .is_some_and(|w| w.classify.pending() && w.readme.pending())
    {
        classify = stage("waiting");
        // 缓存可能由单仓命令提前写好。只补齐待办，不重复抓取。
        if readme_hash.is_some() {
            readme = Stage {
                retryable: true,
                ..stage("cached")
            };
        }
    } else if work.is_none() && assigned {
        classify = stage("done");
    }
    let mut queue = work_stage(work.as_ref().map(|w| &w.queue), Action::Queue);
    if job.is_some() {
        queue = stage("done");
    } else if has_card {
        queue = stage("skipped");
    } else if queue.state == "done" {
        queue = stage("missing");
    }
    let card = queue::status(conn, ctl, job.as_ref(), confirmed, has_card)?;
    // 不向前端发送内部任务号、原始错误、响应或用户内容。
    let version=format!("{:x}",Sha256::digest(format!("{account:?}{id:?}{name:?}{work:?}{attempts}:{job:?}{stamp:?}{readme_hash:?}{confirmed}{has_card}")));
    Ok(Snapshot {
        progress: Progress {
            account_id: account.into(),
            repo_id: id.into(),
            version,
            has_card,
            readme,
            classify,
            queue,
            card,
            readme_hash,
            card_stamp: stamp,
        },
        name,
        work,
        job,
    })
}
fn load(path: &Path, account: &str, id: &str) -> Result<Snapshot, String> {
    let mut conn = open_db(path)?;
    let ctl = jobs::read_control(&jobs::queue_control_path(path));
    let tx = conn.transaction().map_err(|_| "暂时无法读取进度")?;
    snapshot(&tx, &ctl, account, id)
}
pub(crate) fn read(path: &Path, account: &str, id: &str) -> Result<Progress, String> {
    load(path, account, id).map(|s| s.progress)
}
