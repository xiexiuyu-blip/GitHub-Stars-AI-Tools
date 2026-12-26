//! 每一步的业务写入和进度同进同退。外部读取后再查一次账号、活跃状态、名称和批次。
use super::store::{self, Step, Work};
use crate::{card_handler, github::ReadmeDocument, scenarios, v2_ops::open_db};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Phase {
    Readme,
    Queue,
    Classify,
}

impl Phase {
    fn state(self, work: &mut Work) -> &mut Step {
        match self {
            Self::Readme => &mut work.readme,
            Self::Queue => &mut work.queue,
            Self::Classify => &mut work.classify,
        }
    }
    fn reason(self) -> &'static str {
        match self {
            Self::Readme => "项目说明未能保存，等待重试",
            Self::Queue => "整理任务未能入队，等待重试",
            Self::Classify => "场景归类未完成，等待重试",
        }
    }
}

pub(super) struct Target<'a> {
    pub session: Option<&'a crate::storage::AppStorage>,
    pub path: &'a Path,
    pub account: &'a str,
    pub repo: &'a str,
    pub name: &'a str,
    pub batch: &'a str,
}

impl Target<'_> {
    fn load(&self, conn: &Connection) -> Result<Option<Work>, String> {
        if let Some(s) = self.session {
            s.check_session_in(conn, Some(self.account))?;
        }
        if !store::current(conn, self.account)? {
            return Ok(None);
        }
        let valid: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM repositories
            WHERE account_id=?1 AND id=?2 AND full_name=?3 AND sync_status='active')",
                params![self.account, self.repo, self.name],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !valid {
            return Ok(None);
        }
        Ok(store::progress(conn, self.account, self.repo)?.filter(|w| w.batch == self.batch))
    }
    pub(super) fn needs_readme(&self, conn: &Connection) -> Result<bool, String> {
        Ok(self.load(conn)?.is_some_and(|w| w.readme.pending()))
    }

    fn commit(
        &self,
        phase: Phase,
        action: impl FnOnce(&Transaction<'_>) -> Result<(Step, bool), String>,
    ) -> Result<Option<bool>, String> {
        let mut conn = open_db(self.path)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let Some(mut work) = self.load(&tx)? else {
            return Ok(None);
        };
        if !phase.state(&mut work).pending() || (phase == Phase::Classify && work.readme.pending())
        {
            return Ok(None);
        }
        let (state, changed) = action(&tx)?;
        let failed = matches!(state, Step::Retry(_));
        if phase == Phase::Readme && matches!(state, Step::Skipped(_)) {
            work.absent_at = Some(
                tx.query_row(
                    "SELECT coalesce(pushed_at,'') FROM repositories WHERE id=?1",
                    [self.repo],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?,
            );
        }
        *phase.state(&mut work) = state;
        work.save(&tx, self.account, failed)?;
        tx.commit().map_err(|e| e.to_string())?;
        super::item::changed(self.repo);
        Ok(Some(changed))
    }

    pub(super) fn apply(
        &self,
        phase: Phase,
        action: impl FnOnce(&Transaction<'_>) -> Result<(Step, bool), String>,
    ) -> Result<Option<bool>, String> {
        self.commit(phase, action).inspect_err(|_| {
            // 业务事务已回滚。错误摘要不带外部响应，二次写入也失败时仍保留原待办。
            let _ = self.commit(phase, |_| Ok((Step::Retry(phase.reason().into()), false)));
        })
    }

    pub(super) fn readme(&self, doc: &ReadmeDocument) -> Result<Option<bool>, String> {
        self.apply(Phase::Readme, |tx| {
            if doc.repo_id != self.repo {
                return Err("项目说明的仓库 ID 不匹配".into());
            }
            let written = tx.execute(
               "INSERT INTO repo_readmes(repo_id,raw_markdown,content_hash,source_path,fetched_at)
               VALUES(?1,?2,?3,?4,?5) ON CONFLICT(repo_id) DO NOTHING",
               params![doc.repo_id,doc.raw_markdown,doc.content_hash,doc.source_path,doc.fetched_at]).map_err(|e|e.to_string())?;
            if written == 0 && !has_readme(tx, self.repo)? {
                return Err("项目说明未保存".into());
            }
            Ok((Step::Done,written == 1))
        })
    }
    pub(super) fn queue(&self) -> Result<Option<bool>, String> {
        self.apply(Phase::Queue, |tx| {
            let inserted = card_handler::enqueue_new_stars_in(tx, &[self.repo.to_owned()])?;
            if inserted == 1 {
                return Ok((Step::Done, false));
            }
            let covered: bool = tx.query_row(
               "SELECT EXISTS(SELECT 1 FROM ai_jobs
               WHERE account_id=?1 AND target_id=?2 AND target_type='repository' AND job_type='repo_card'
               AND status IN ('queued','running')) OR EXISTS(SELECT 1 FROM repo_ai_documents WHERE repo_id=?2
               AND trim(coalesce(card_json,''))<>'')",params![self.account,self.repo], |r| r.get(0)
            ).map_err(|e| e.to_string())?;
            if !covered {
                return Err("未写入新收藏整理任务".into());
            }
            Ok((Step::Skipped("已有整理任务或卡片".into()), false))
        })
    }
    pub(super) fn classify(&self, seeded: bool) -> Result<Option<bool>, String> {
        self.apply(Phase::Classify, |tx| {
            if !seeded {
                return Err("场景尚未准备好".into());
            }
            let stats =
                scenarios::classify_in(tx, Some(&[self.repo.to_owned()]), Some(self.account))?;
            if stats.repositories != 1 {
                return Err("未能归类目标仓库".into());
            }
            Ok((Step::Done, stats.inserted > 0 || stats.removed > 0))
        })
    }
}

pub(super) fn has_readme(conn: &Connection, id: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM repo_readmes WHERE repo_id=?1)",
        [id],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}
