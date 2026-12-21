use crate::commands::readmes::README_FETCH_CONCURRENCY;
use crate::events::TaskProgressEvent;
use crate::storage::AppStorage;
use crate::{card_handler, durable_followups, github, jobs, readme_follow, scenarios};
use std::collections::{HashMap, HashSet};

pub(crate) struct ReadmeRefresh {
    pub(crate) refreshed: usize,
    pub(crate) listed: bool,
    /// 本轮旧仓刷新应跳过的仓库。包括新收藏待办和已确认没有 README 且尚无新推送的仓库。
    pub(crate) attempted: Vec<String>,
}

impl ReadmeRefresh {
    /// 什么都没抓（没有要抓的，或这一步被跳过）。
    pub(crate) fn nothing() -> Self {
        Self {
            refreshed: 0,
            listed: true,
            attempted: Vec::new(),
        }
    }

    /// 两次抓取合起来给收尾用：更新数相加；「有没有列出仓库」看后一次（第四步列的是全部仓库）；抓过的并在一起。
    fn then(mut self, later: ReadmeRefresh) -> Self {
        self.refreshed += later.refreshed;
        self.listed = later.listed;
        self.attempted.extend(later.attempted);
        self
    }
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn readme_follow_message(checked: usize, refreshed: usize, material: usize) -> String {
    if material > 0 {
        format!(
            "README 跟进：看了 {checked} 个，更新了 {refreshed} 个，有明显改动 {material} 个，已排队重新整理"
        )
    } else {
        format!("README 跟进：看了 {checked} 个，更新了 {refreshed} 个，没有明显改动")
    }
}

fn follow_name_label(names: &[String]) -> String {
    let shown = names
        .iter()
        .take(3)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("、");
    let rest = names.len().saturating_sub(3);
    if rest > 0 {
        format!("{shown}，另 {rest} 个")
    } else {
        shown
    }
}

/// 这一次要抓哪些 README。
enum ReadmeScope<'a> {
    /// 这次新收藏里还没有 README 的（同步第二步）：最近收藏的在前，最多 `MAX_REFRESH_PER_RUN` 个。
    NewStars(&'a [String]),
    /// 其余需要更新的老 README（同步第四步）：没缓存的在前，再按抓取时间从旧到新，去掉 `skip` 里已经抓过的，最多 `MAX_REFRESH_PER_RUN` 个。
    Stale { skip: &'a HashSet<String> },
}

/// 进度事件的出口：线上发给界面，测试收进列表。
pub(crate) type ProgressSink<'a> = &'a (dyn Fn(TaskProgressEvent) + Sync);

/// 抓一个仓库的 README（仓库 id、全名）：线上是 GitHub，测试是假的，不联网。
pub(crate) type ReadmeFetcher<'a> =
    &'a (dyn Fn(&str, &str) -> Result<Option<github::ReadmeDocument>, String> + Sync);

/// 单调时钟：线上是 `Instant::now`，测试是假的。
pub(crate) type Clock<'a> = &'a (dyn Fn() -> std::time::Instant + Sync);

/// 抓 README 的外部动作：抓取、时钟、进度事件都从外面注入；落库走本地库（`AppStorage`）。
struct ReadmeFetchIo<'a> {
    storage: &'a AppStorage,
    emit: ProgressSink<'a>,
    fetch: ReadmeFetcher<'a>,
    now: Clock<'a>,
    /// 进度条上这一步叫什么（「正在抓取 README」「正在抓取新收藏的 README」）。
    activity: &'static str,
}

impl readme_follow::ReadmeIo for ReadmeFetchIo<'_> {
    fn fetch(
        &self,
        repo_id: &str,
        full_name: &str,
    ) -> Result<Option<github::ReadmeDocument>, String> {
        (self.fetch)(repo_id, full_name)
    }

    /// 内容没变只拨检查时间（免得每次同步都重抓），变了才整份存。
    fn store(&self, readme: &github::ReadmeDocument) -> Result<(), String> {
        match self.storage.get_readme_hash(&readme.repo_id)? {
            Some(existing) if existing == readme.content_hash => self
                .storage
                .touch_readme_fetched(&readme.repo_id, &readme.fetched_at),
            _ => self.storage.save_readme(readme),
        }
    }

    fn now(&self) -> std::time::Instant {
        (self.now)()
    }

    fn progress(&self, done: usize, total: usize, batch_names: &[String]) {
        (self.emit)(TaskProgressEvent::running(
            "readme-follow",
            "readme",
            "fetch",
            done,
            total,
            format!("{}：{}", self.activity, follow_name_label(batch_names)),
            None,
        ));
    }
}

/// 同步完成之后要做的事用到的东西。线上：GitHub、真的时钟、发给界面的进度事件；测试：假的。
pub(crate) struct PostSyncFlow<'a> {
    pub(crate) on_scenarios_changed: &'a mut dyn FnMut(),
    pub(crate) storage: &'a AppStorage,
    pub(crate) account_id: &'a str,
    pub(crate) emit: ProgressSink<'a>,
    pub(crate) fetch: ReadmeFetcher<'a>,
    pub(crate) now: Clock<'a>,
    /// 第二步（新收藏的 README）的保护：时限很短，排队在等它。
    pub(crate) new_star_limits: readme_follow::FetchLimits,
    /// 第四步（其余老 README）的保护。
    pub(crate) limits: readme_follow::FetchLimits,
}

impl PostSyncFlow<'_> {
    /// 同步里的 README 抓取：先发出开始和进行中，再按批次抓取（`readme_follow::fetch_in_batches`：总时限、连续失败就停）。
    /// 失败只记数，不让同步失败。同步里调用两次：第二步抓新收藏的（`new_star_limits`），第四步抓其余老的（`limits`）。
    fn refresh_stale_readmes(&self, scope: ReadmeScope<'_>) -> ReadmeRefresh {
        let limits = match scope {
            ReadmeScope::NewStars(_) => self.new_star_limits,
            ReadmeScope::Stale { .. } => self.limits,
        };
        let (targets, activity) = match scope {
            ReadmeScope::NewStars(created_ids) => {
                let targets = match self
                    .storage
                    .list_repositories_without_readme(self.account_id, created_ids)
                {
                    Ok(found) => found
                        .into_iter()
                        .take(readme_follow::MAX_REFRESH_PER_RUN)
                        .collect::<Vec<_>>(),
                    Err(error) => {
                        eprintln!("README 跟进：列出新收藏里还没有 README 的仓库失败：{error}");
                        return ReadmeRefresh::nothing();
                    }
                };
                if targets.is_empty() {
                    return ReadmeRefresh::nothing();
                }
                (self.emit)(TaskProgressEvent::running(
                    "readme-follow",
                    "readme",
                    "fetch",
                    0,
                    targets.len(),
                    format!("正在抓取新收藏的 README，共 {} 个", targets.len()),
                    None,
                ));
                (targets, "正在抓取新收藏的 README")
            }
            ReadmeScope::Stale { skip } => {
                (self.emit)(TaskProgressEvent::running(
                    "readme-follow",
                    "readme",
                    "fetch",
                    0,
                    0,
                    "开始检查哪些 README 需要更新",
                    None,
                ));
                let states = match self.storage.list_readme_states(self.account_id) {
                    Ok(states) => states,
                    Err(error) => {
                        eprintln!("README 跟进：列出仓库失败：{error}");
                        (self.emit)(TaskProgressEvent::running(
                            "readme-follow",
                            "readme",
                            "fetch",
                            0,
                            0,
                            "README 跟进没能列出要检查的仓库",
                            None,
                        ));
                        return ReadmeRefresh {
                            refreshed: 0,
                            listed: false,
                            attempted: Vec::new(),
                        };
                    }
                };
                let ids = readme_follow::refresh_targets_excluding(&states, skip);
                let names = states
                    .iter()
                    .map(|state| (state.id.as_str(), state.full_name.as_str()))
                    .collect::<HashMap<_, _>>();
                let targets = ids
                    .iter()
                    .filter_map(|id| {
                        names
                            .get(id.as_str())
                            .map(|full_name| ((*id).clone(), (*full_name).to_owned()))
                    })
                    .collect::<Vec<_>>();
                (self.emit)(TaskProgressEvent::running(
                    "readme-follow",
                    "readme",
                    "fetch",
                    0,
                    targets.len(),
                    format!("正在检查 README，这次要重新抓取 {} 个", targets.len()),
                    None,
                ));
                if targets.is_empty() {
                    return ReadmeRefresh::nothing();
                }
                (targets, "正在抓取 README")
            }
        };

        let io = ReadmeFetchIo {
            storage: self.storage,
            emit: self.emit,
            fetch: self.fetch,
            now: self.now,
            activity,
        };
        let fetched =
            readme_follow::fetch_in_batches(targets, README_FETCH_CONCURRENCY, limits, &io);
        if fetched.missed > 0 || fetched.failed > 0 {
            eprintln!(
                "README 跟进：{} 个仓库没有 README，{} 个抓取失败",
                fetched.missed, fetched.failed
            );
        }
        match fetched.stopped {
            Some(readme_follow::StopReason::TimeBudget) => eprintln!(
                "README 跟进：抓取超过 {} 秒，先停下，剩下的留给下一次同步",
                limits.time_budget.as_secs()
            ),
            Some(readme_follow::StopReason::Failures) => eprintln!(
                "README 跟进：连续 {} 个抓取失败（网络断了或被限流），先停下，剩下的留给下一次同步",
                limits.stop_after_failures
            ),
            None => {}
        }
        ReadmeRefresh {
            refreshed: fetched.refreshed,
            listed: true,
            attempted: fetched.attempted,
        }
    }
}

fn finish_readme_follow(emit: ProgressSink<'_>, storage: &AppStorage, refresh: ReadmeRefresh) {
    if !refresh.listed {
        emit(TaskProgressEvent::failed(
            "readme-follow",
            "readme",
            "README 跟进：这次检查没完成",
        ));
        return;
    }
    match readme_follow::enqueue_changed(storage.database_path()) {
        Ok(report) => {
            log_held_back(&report);
            let check = jobs::LastReadmeCheck {
                checked_at: jobs::now_db_time(),
                checked: usize_to_i64(report.checked),
                refreshed: usize_to_i64(refresh.refreshed),
                material: usize_to_i64(report.material),
                queued: usize_to_i64(report.queued),
            };
            if let Err(error) =
                jobs::record_readme_check(&jobs::queue_control_path(storage.database_path()), check)
            {
                eprintln!("README 跟进：检查结果没能记下：{error}");
            }
            emit(TaskProgressEvent::succeeded(
                "readme-follow",
                "readme",
                report.checked,
                report.checked,
                readme_follow_message(report.checked, refresh.refreshed, report.material),
            ));
        }
        Err(error) => {
            eprintln!("README 跟进：评估失败：{error}");
            emit(TaskProgressEvent::failed(
                "readme-follow",
                "readme",
                "README 跟进：这次检查没完成",
            ));
        }
    }
}

/// 明显改动、但这个仓库最近 24 小时内整理失败或被取消过的：这次没排，记一笔日志（`lastReadmeCheck` 的键和文案不变）。
fn held_back_log_line(report: &readme_follow::FollowReport) -> Option<String> {
    (report.held_back > 0).then(|| {
        format!(
            "README 跟进：{} 个仓库最近 24 小时内整理失败或被取消过，这次先不重新排队",
            report.held_back
        )
    })
}

fn log_held_back(report: &readme_follow::FollowReport) {
    if let Some(line) = held_back_log_line(report) {
        eprintln!("{line}");
    }
}

pub(crate) fn record_manual_readme_follow(storage: &AppStorage, refreshed: usize) {
    match readme_follow::enqueue_changed(storage.database_path()) {
        Ok(report) => {
            log_held_back(&report);
            let check = jobs::LastReadmeCheck {
                checked_at: jobs::now_db_time(),
                checked: usize_to_i64(report.checked),
                refreshed: usize_to_i64(refreshed),
                material: usize_to_i64(report.material),
                queued: usize_to_i64(report.queued),
            };
            if let Err(error) =
                jobs::record_readme_check(&jobs::queue_control_path(storage.database_path()), check)
            {
                eprintln!("README 跟进：检查结果没能记下：{error}");
            }
        }
        Err(error) => eprintln!("README 跟进：评估失败：{error}"),
    }
}

/// 完整快照已提交。生产入口按持久记录处理每仓的三步；注入的步骤仍可单独验证顺序和故障。
pub(crate) trait PostSyncSteps {
    fn resume_pending(&mut self) -> Option<ReadmeRefresh> {
        None
    }
    /// ② 抓新收藏里还没有 README 的。
    fn fetch_new_star_readmes(&mut self, created_ids: &[String]) -> ReadmeRefresh;
    /// ③ 给新收藏排队。
    fn enqueue_new_stars(&mut self, created_ids: &[String]);
    /// ③ 给新收藏做规则归类。
    fn classify_new_stars(&mut self, created_ids: &[String]);
    /// ④ 刷新其余老 README（`already_fetched` 是第二步抓过的，不再抓）。
    fn refresh_other_readmes(&mut self, already_fetched: &HashSet<String>) -> ReadmeRefresh;
    /// ⑤ 收尾。
    fn finish(&mut self, refresh: ReadmeRefresh);
}

pub(crate) fn run_post_sync_steps(steps: &mut dyn PostSyncSteps, created_ids: &[String]) {
    if let Some(refresh) = steps.resume_pending() {
        if !refresh.listed {
            steps.finish(refresh);
            return;
        }
        let skip = refresh.attempted.iter().cloned().collect();
        let others = steps.refresh_other_readmes(&skip);
        steps.finish(refresh.then(others));
        return;
    }
    // ② 抓新收藏的 README。哪怕这一步出了意外（panic）也要接着排队：排队不能依赖它
    let new_stars = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        steps.fetch_new_star_readmes(created_ids)
    }))
    .unwrap_or_else(|_| {
        eprintln!("README 跟进：抓新收藏的 README 时出了意外，先给新收藏排队");
        ReadmeRefresh::nothing()
    });
    // ③ 排队、归类
    steps.enqueue_new_stars(created_ids);
    steps.classify_new_stars(created_ids);
    // ④ 老 README 的批量刷新放最后
    let already_fetched = new_stars.attempted.iter().cloned().collect::<HashSet<_>>();
    let others = steps.refresh_other_readmes(&already_fetched);
    // ⑤ 两次抓取合起来收尾
    steps.finish(new_stars.then(others));
}

impl PostSyncSteps for PostSyncFlow<'_> {
    fn resume_pending(&mut self) -> Option<ReadmeRefresh> {
        Some(durable_followups::after_commit(self))
    }
    fn fetch_new_star_readmes(&mut self, created_ids: &[String]) -> ReadmeRefresh {
        self.refresh_stale_readmes(ReadmeScope::NewStars(created_ids))
    }

    fn enqueue_new_stars(&mut self, created_ids: &[String]) {
        // 只给这次新出现的仓库排队。失败只记日志，同步结果照常返回。
        if let Err(error) =
            card_handler::enqueue_new_stars(self.storage.database_path(), created_ids)
        {
            eprintln!("新收藏的仓库入队失败：{error}");
        }
    }

    fn classify_new_stars(&mut self, created_ids: &[String]) {
        // 同样只给新增的仓库做规则归类（补种子 + 归类），失败只记日志。
        match scenarios::classify_new_repositories(
            self.storage.database_path(),
            self.account_id,
            created_ids,
        ) {
            Ok(stats) if stats.inserted > 0 || stats.removed > 0 => (self.on_scenarios_changed)(),
            Ok(_) => {}
            Err(error) => eprintln!("新收藏的场景归类失败：{error}"),
        }
    }

    fn refresh_other_readmes(&mut self, already_fetched: &HashSet<String>) -> ReadmeRefresh {
        self.refresh_stale_readmes(ReadmeScope::Stale {
            skip: already_fetched,
        })
    }

    fn finish(&mut self, refresh: ReadmeRefresh) {
        finish_readme_follow(self.emit, self.storage, refresh);
    }
}

#[cfg(test)]
mod tests;
