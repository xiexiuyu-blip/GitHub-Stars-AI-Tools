use super::{failed, jobs, stage, Stage};
use crate::durable_followups::authorization;
use rusqlite::{params, Connection, OptionalExtension};

#[derive(Debug)]
pub(super) struct CardJob {
    pub id: String,
    status: String,
    kind: String,
    blocked: bool,
    not_before: Option<String>,
    _updated: String,
    finished: Option<String>,
}
pub(super) fn latest(
    conn: &Connection,
    account: &str,
    id: &str,
) -> Result<Option<CardJob>, String> {
    conn.query_row("SELECT id,status,ifnull(error_kind,''),(
           ifnull(error_message,'') LIKE '%超过模型上下文%' OR ifnull(error_message,'') LIKE '%没有可用内容%'
           OR ifnull(prompt_version,'')='accounting-unsettled'),not_before,updated_at,finished_at
        FROM ai_jobs WHERE account_id=?1 AND target_id=?2 AND target_type='repository' AND job_type='repo_card'
        ORDER BY (status IN ('queued','running')) DESC,created_at DESC,rowid DESC LIMIT 1",
        params![account,id],|r|Ok(CardJob{id:r.get(0)?,status:r.get(1)?,kind:r.get(2)?,blocked:r.get(3)?,not_before:r.get(4)?,_updated:r.get(5)?,finished:r.get(6)?}))
        .optional().map_err(|_|"读取整理任务失败".into())
}

pub(super) fn status(
    conn: &Connection,
    ctl: &jobs::QueueControl,
    job: Option<&CardJob>,
    confirmed: bool,
    has: bool,
) -> Result<Stage, String> {
    if confirmed {
        return Ok(stage("confirmed"));
    }
    let completed = if has { stage("done") } else { stage("none") };
    let Some(job) = job else { return Ok(completed) };
    let now = jobs::now_db_time();
    let blocked = jobs::spend_blocked_by_unsettled(conn)?;
    Ok(match job.status.as_str() {
        "cancelled" => stage("cancelled"),
        "skipped" if !has => stage("skipped"),
        "failed" if blocked => failed("上次用量还没有核对完，请稍后再试", false),
        // 早已失败的行不在后来那次确认的排队清单里，不能靠重试继承该时段。
        "failed"
            if ctl
                .full_scan
                .as_ref()
                .is_some_and(|s| job.finished.as_ref().is_none_or(|at| at < &s.started_at))
                && jobs::full_scan_open(conn, ctl, &now) =>
        {
            failed("请等本轮整理结束后再试", false)
        }
        "failed" if job.blocked => failed("内容不足或无法处理，请先检查项目说明", false),
        "failed" => failed(
            match job.kind.as_str() {
                "network" | "timeout" => "网络连接失败或请求超时",
                "auth" => "请先检查 AI 设置",
                "bad_json" | "schema" => "返回的中文说明格式不完整",
                "interrupted" => "上次整理中断",
                _ => "上次生成没有完成",
            },
            true,
        ),
        "running" | "queued" if blocked => stage("unsettled"),
        "running" => stage("running"),
        "queued" if ctl.paused => stage("paused"),
        "queued" if !authorization::can_claim(conn, &job.id, ctl, &now)? => stage("budget"),
        "queued" if job.not_before.as_deref().is_some_and(|t| t > now.as_str()) => stage("delayed"),
        "queued" => stage("queued"),
        _ => completed,
    })
}
