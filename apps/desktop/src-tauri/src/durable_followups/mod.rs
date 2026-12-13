//! 同步和启动恢复共用逐仓处理器。一次只处理开始时仍未完成的工作，网络等待不占 SQLite 写事务。
pub(crate) mod authorization;
pub(crate) mod startup;
mod steps;
pub(crate) mod store;
use crate::{
    readme_follow::{self, FetchLimits},
    v2_ops::open_db,
    AppStorage, Clock, ReadmeFetcher, ReadmeRefresh,
};
pub(crate) use startup::start;
use std::{
    fs::OpenOptions,
    panic::{catch_unwind, AssertUnwindSafe},
};
pub(crate) use steps::Phase;
use steps::Target;
use store::Step;

pub(crate) struct Runner<'a> {
    pub storage: &'a AppStorage,
    pub account: &'a str,
    pub fetch: Option<ReadmeFetcher<'a>>,
    pub now: Clock<'a>,
    pub limits: FetchLimits,
    pub committed: &'a (dyn Fn(&str, Phase) + Sync),
}

#[derive(Default)]
struct ResultRow {
    refreshed: bool,
    changed: bool,
    requested: bool,
    failed: bool,
}

impl Runner<'_> {
    pub(crate) fn resume_one(&self, id: &str) -> Result<(), String> {
        let path = self.storage.database_path();
        let name: String = open_db(path)?
            .query_row(
                "SELECT full_name FROM repositories WHERE id=?1 AND account_id=?2",
                rusqlite::params![id, self.account],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let seeded = crate::scenarios::seed_for_account(path, Some(self.account)).is_ok();
        self.one(id, &name, true, seeded)?;
        Ok(())
    }

    fn one(
        &self,
        id: &str,
        name: &str,
        can_fetch: bool,
        seeded: bool,
    ) -> Result<ResultRow, String> {
        let mut result = ResultRow::default();
        let path = self.storage.database_path();
        let conn = open_db(path)?;
        let Some(work) = store::progress(&conn, self.account, id)? else {
            return Ok(result);
        };
        let target = Target {
            path,
            account: self.account,
            repo: id,
            name,
            batch: &work.batch,
        };
        let cached = steps::has_readme(&conn, id)?;
        // 熔断、时间或数量限制没有发送请求，不把未尝试算作失败。保留原状态和
        // 失败原因，下一轮按实际失败次数排序。排队照常进行。
        if (cached || can_fetch) && target.needs_readme(&conn)? {
            let saved = if cached {
                target.apply(Phase::Readme, |_| Ok((Step::Done, false)))
            } else {
                // 启动时尚未通过账号验证，仍可续做其他已保存 README 的仓库。
                let Some(fetch) = self.fetch else {
                    return Ok(result);
                };
                result.requested = true;
                let response = catch_unwind(AssertUnwindSafe(|| fetch(id, name)));
                match response {
                    Ok(Ok(Some(doc))) => target.readme(&doc),
                    Ok(Ok(None)) => target.apply(Phase::Readme, |_| {
                        Ok((Step::Skipped("仓库没有 README".into()), false))
                    }),
                    failure => {
                        result.failed =
                            !matches!(&failure,Ok(Err(e)) if readme_follow::is_repo_problem(e));
                        target.apply(Phase::Readme, |_| {
                            Ok((Step::Retry("项目说明暂时无法读取，等待重试".into()), false))
                        })
                    }
                }
            };
            match saved {
                Ok(Some(changed)) => {
                    result.refreshed = changed;
                    (self.committed)(id, Phase::Readme);
                }
                Ok(None) => return Ok(result),
                Err(_) => result.failed = true,
            }
        }
        // README 失败也要排队。等 README 有了最终结果再归类，避免重复执行已经提交的规则。
        if work.queue.pending() && matches!(target.queue(), Ok(Some(_))) {
            (self.committed)(id, Phase::Queue);
        }
        if work.classify.pending() {
            if let Ok(Some(changed)) = target.classify(seeded) {
                result.changed = changed;
                (self.committed)(id, Phase::Classify);
            }
        }
        Ok(result)
    }

    pub(crate) fn resume(&self) -> Result<(ReadmeRefresh, bool), String> {
        let path = self.storage.database_path();
        let conn = open_db(path)?;
        let mut report = ReadmeRefresh::nothing();
        if !store::current(&conn, self.account)? {
            report.listed = false;
            return Ok((report, false));
        }
        report.attempted = store::unchanged_absences(&conn, self.account)?;
        let targets = store::targets(&conn, self.account)?;
        if targets.is_empty() {
            return Ok((report, false));
        }
        report
            .attempted
            .extend(targets.iter().map(|(id, _)| id.clone()));
        // 进程被终止时系统立即释放锁。文件本身无状态，不能在还有使用者时删除。
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path.with_added_extension("follow.lock"))
            .map_err(|e| format!("无法打开收藏恢复锁：{e}"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Ok((report, false)),
            Err(e) => return Err(format!("无法取得收藏恢复锁：{e}")),
        }
        // 种子失败不阻断抓取与排队。逐仓归类事务会重新核对账号及种子。
        let seeded = crate::scenarios::seed_for_account(path, Some(self.account)).is_ok();
        let started = (self.now)();
        let mut failures = 0;
        let mut requested = 0;
        let mut changed = false;
        for batch in targets.chunks(crate::README_FETCH_CONCURRENCY) {
            if !store::current(&conn, self.account)? {
                break;
            }
            let open = failures < self.limits.stop_after_failures
                && (self.now)().saturating_duration_since(started) < self.limits.time_budget;
            let remaining = readme_follow::MAX_REFRESH_PER_RUN.saturating_sub(requested);
            // 每个线程拿到响应即提交本仓的步骤，不等同批较慢的请求。
            let results = std::thread::scope(|scope| {
                let threads: Vec<_> = batch
                    .iter()
                    .enumerate()
                    .map(|(index, (id, name))| {
                        scope.spawn(move || self.one(id, name, open && index < remaining, seeded))
                    })
                    .collect();
                threads.into_iter().map(|h| h.join()).collect::<Vec<_>>()
            });
            for result in results {
                let Ok(Ok(row)) = result else {
                    failures += 1;
                    continue;
                };
                if row.requested {
                    requested += 1;
                    if row.failed {
                        failures += 1;
                    } else {
                        failures = 0;
                    }
                }
                report.refreshed += usize::from(row.refreshed);
                changed |= row.changed;
            }
        }
        report.listed = store::current(&conn, self.account)?;
        changed &= report.listed;
        Ok((report, changed))
    }
}

pub(crate) fn after_commit(flow: &mut crate::PostSyncFlow<'_>) -> ReadmeRefresh {
    let emit = flow.emit;
    let runner = Runner {
        storage: flow.storage,
        account: flow.account_id,
        fetch: Some(flow.fetch),
        now: flow.now,
        limits: flow.new_star_limits,
        committed: &|_, step| {
            if step == Phase::Readme {
                emit(crate::TaskProgressEvent::running(
                    "readme-follow",
                    "readme",
                    "fetch",
                    0,
                    0,
                    "正在处理新收藏的项目说明",
                    None,
                ));
            }
        },
    };
    match runner.resume() {
        Ok((report, changed)) => {
            if changed {
                (flow.on_scenarios_changed)();
            }
            report
        }
        Err(error) => {
            eprintln!("新收藏后续步骤留待下次同步：{error}");
            ReadmeRefresh {
                listed: false,
                ..ReadmeRefresh::nothing()
            }
        }
    }
}
