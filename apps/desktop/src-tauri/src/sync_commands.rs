//! sync commands.
use crate::*;

#[tauri::command]
pub(crate) async fn sync_github_stars(
    app_handle: tauri::AppHandle,
    request_id: Option<u32>,
) -> Result<StarSyncSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Stars 同步",
        progress_handle,
        "sync-stars",
        "sync",
        move || sync_github_stars_worker(app_handle, request_id),
    )
    .await
}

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
    pub(crate) fn then(mut self, later: ReadmeRefresh) -> Self {
        self.refreshed += later.refreshed;
        self.listed = later.listed;
        self.attempted.extend(later.attempted);
        self
    }
}

pub(crate) fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) fn readme_follow_message(checked: usize, refreshed: usize, material: usize) -> String {
    if material > 0 {
        format!(
            "README 跟进：看了 {checked} 个，更新了 {refreshed} 个，有明显改动 {material} 个，已排队重新整理"
        )
    } else {
        format!("README 跟进：看了 {checked} 个，更新了 {refreshed} 个，没有明显改动")
    }
}

pub(crate) fn follow_name_label(names: &[String]) -> String {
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
pub(crate) enum ReadmeScope<'a> {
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
pub(crate) struct ReadmeFetchIo<'a> {
    pub(crate) storage: &'a AppStorage,
    pub(crate) emit: ProgressSink<'a>,
    pub(crate) fetch: ReadmeFetcher<'a>,
    pub(crate) now: Clock<'a>,
    /// 进度条上这一步叫什么（「正在抓取 README」「正在抓取新收藏的 README」）。
    pub(crate) activity: &'static str,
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
    pub(crate) fn refresh_stale_readmes(&self, scope: ReadmeScope<'_>) -> ReadmeRefresh {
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

pub(crate) fn finish_readme_follow(
    emit: ProgressSink<'_>,
    storage: &AppStorage,
    refresh: ReadmeRefresh,
) {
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
pub(crate) fn held_back_log_line(report: &readme_follow::FollowReport) -> Option<String> {
    (report.held_back > 0).then(|| {
        format!(
            "README 跟进：{} 个仓库最近 24 小时内整理失败或被取消过，这次先不重新排队",
            report.held_back
        )
    })
}

pub(crate) fn log_held_back(report: &readme_follow::FollowReport) {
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

/// 同步完成那一句。`StarSyncSummary.updated_count` 是「这次同步里已有的收藏的全部个数」，
/// 不是「信息变了的个数」（后端没有逐个比对），所以这一句不写它：只写现在共多少、新增多少、取消收藏多少。
pub(crate) fn sync_complete_message(
    active_count: usize,
    created_count: usize,
    removed_count: usize,
) -> String {
    format!(
        "同步完成：你现在共收藏 {active_count} 个，新增 {created_count} 个，有 {removed_count} 个是你在 GitHub 上取消收藏的（已从资料库隐藏）。"
    )
}

pub(crate) fn sync_github_stars_worker(
    app_handle: tauri::AppHandle,
    request_id: Option<u32>,
) -> Result<StarSyncSummary, String> {
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "sync-stars",
            "sync",
            "auth",
            0,
            0,
            "正在校验 GitHub Token",
            None,
        ),
    );
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let token = match auth::require_github_token() {
        Ok(token) => token,
        Err(error) => {
            storage.mark_github_accounts_disconnected()?;
            return Err(error);
        }
    };
    let user = verify_github_token_for_required_action(&storage, &token)?;
    let account_id = user.id.to_string();
    storage.upsert_github_account(&user)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "sync-stars",
            "sync",
            "fetch",
            0,
            0,
            "正在从 GitHub 拉取 Stars",
            None,
        ),
    );
    let mut scanned_count = 0_usize;
    let lock = github::star_reconciliation_lock(storage.database_path(), &account_id)?;
    let guard = lock.lock().map_err(|_| "收藏同步暂不可用".to_owned())?;
    let repositories = collect_authoritative_star_pages(github::starred_page_size(), |page| {
        let page_items = github::fetch_starred_repositories_page(&token, &account_id, page)?;
        let page_len = page_items.len();
        scanned_count += page_len;
        let estimated_total = if page_len < github::starred_page_size() {
            scanned_count
        } else {
            scanned_count + github::starred_page_size()
        };
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "sync-stars",
                "sync",
                "fetch",
                scanned_count,
                estimated_total,
                format!("正在读取第 {page} 页，已扫描 {scanned_count} 个 Stars"),
                None,
            ),
        );
        Ok(page_items)
    })?;
    repository_snapshot::finish(
        &storage,
        account_id.clone(),
        user.login,
        request_id,
        &repositories,
        |completed| {
            drop(guard);
            emit_task_progress(&app_handle, completed)
        },
        |created_ids, on_scenarios_changed| {
            run_post_sync_steps(
                &mut PostSyncFlow {
                    on_scenarios_changed,
                    storage: &storage,
                    account_id: &account_id,
                    emit: &|event| emit_task_progress(&app_handle, event),
                    fetch: &|repo_id, full_name| github::fetch_readme(&token, repo_id, full_name),
                    now: &std::time::Instant::now,
                    new_star_limits: readme_follow::FetchLimits::for_new_stars(),
                    limits: readme_follow::FetchLimits::for_sync(),
                },
                created_ids,
            );
        },
        |commit| {
            let _ = app_handle.emit(SYNC_SCENARIOS_CHANGED_EVENT, commit);
        },
    )
}

pub(crate) fn collect_authoritative_star_pages<T, FetchPage>(
    page_size: usize,
    mut fetch_page: FetchPage,
) -> Result<Vec<T>, String>
where
    FetchPage: FnMut(u32) -> Result<Vec<T>, String>,
{
    if page_size == 0 {
        return Err("GitHub Stars 分页大小必须大于 0".to_owned());
    }

    let mut repositories = Vec::new();
    let mut page = 1_u32;
    loop {
        let page_items = fetch_page(page)?;
        let page_len = page_items.len();
        repositories.extend(page_items);
        if page_len < page_size {
            return Ok(repositories);
        }
        page = page
            .checked_add(1)
            .ok_or_else(|| "GitHub Stars 分页数量超出支持范围".to_owned())?;
    }
}

#[tauri::command]
pub(crate) async fn fetch_repository_readmes(
    app_handle: tauri::AppHandle,
    request: Option<FetchReadmesRequest>,
) -> Result<ReadmeFetchSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "README 抓取",
        progress_handle,
        "fetch-readmes",
        "readme",
        move || fetch_repository_readmes_worker(app_handle, request),
    )
    .await
}

#[tauri::command]
pub(crate) async fn fetch_repository_readme(
    app_handle: tauri::AppHandle,
    request: RepositoryDetailRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "单仓库 README 抓取",
        progress_handle,
        "fetch-repository-readme",
        "readme",
        move || fetch_repository_readme_worker(app_handle, request),
    )
    .await
}

pub(crate) fn fetch_repository_readme_worker(
    app_handle: tauri::AppHandle,
    request: RepositoryDetailRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let token = auth::require_github_token()?;
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let source =
        storage.get_repository_ai_source(&request.repository_id, Some(&request.account_id))?;

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "fetch-repository-readme",
            "readme",
            "fetch",
            0,
            1,
            format!("正在抓取 {} 的 README", source.full_name),
            Some(source.full_name.clone()),
        ),
    );

    let readme = github::fetch_readme(&token, &source.id, &source.full_name)?
        .ok_or_else(|| format!("{} 没有可缓存的 README", source.full_name))?;
    storage.save_readme(&readme)?;

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "fetch-repository-readme",
            "readme",
            1,
            1,
            format!("{} 的 README 已缓存", source.full_name),
        ),
    );

    storage.get_repository_detail(&source.id, &source.account_id)
}

pub(crate) fn fetch_repository_readmes_worker(
    app_handle: tauri::AppHandle,
    request: Option<FetchReadmesRequest>,
) -> Result<ReadmeFetchSummary, String> {
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let request = request.unwrap_or(FetchReadmesRequest {
        only_missing: None,
        repository_ids: None,
    });
    let repositories = filter_repositories_by_ids(
        storage.list_active_repositories(Some(&account_id))?,
        request.repository_ids,
    );
    let only_missing = request.only_missing.unwrap_or(true);
    let total_count = repositories.len();
    let mut fetched_count = 0_usize;
    let mut skipped_count = 0_usize;
    let mut missing_count = 0_usize;
    let mut failures = Vec::new();

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "fetch-readmes",
            "readme",
            "fetch",
            0,
            total_count,
            if total_count == 0 {
                "没有需要处理的 README 任务".to_owned()
            } else {
                format!("正在并发抓取仓库 README（最多 {README_FETCH_CONCURRENCY} 个并行请求）")
            },
            None,
        ),
    );

    let (fetch_targets, cached_skipped_count, mut preflight_failures) =
        partition_readme_fetch_targets(repositories, only_missing, |repository_id| {
            storage.get_readme_hash(repository_id)
        });
    skipped_count += cached_skipped_count;
    failures.append(&mut preflight_failures);

    let mut processed_count = skipped_count + failures.len();
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "fetch-readmes",
            "readme",
            "fetch",
            processed_count,
            total_count,
            format!(
                "README 解析准备完成：已跳过 {skipped_count} 个缓存项，待处理 {} 个",
                total_count.saturating_sub(processed_count)
            ),
            None,
        ),
    );
    let mut repository_iter = fetch_targets.into_iter();

    loop {
        let batch = repository_iter
            .by_ref()
            .take(README_FETCH_CONCURRENCY)
            .collect::<Vec<_>>();

        if batch.is_empty() {
            break;
        }

        let batch_label = format_repository_batch_label(&batch);
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "fetch-readmes",
                "readme",
                "fetch",
                processed_count,
                total_count,
                format!("正在抓取 README：{batch_label}"),
                None,
            ),
        );

        let handles = batch
            .into_iter()
            .map(|repository| {
                let token = token.clone();
                thread::spawn(move || {
                    let result =
                        github::fetch_readme(&token, &repository.id, &repository.full_name);
                    (repository, result)
                })
            })
            .collect::<Vec<_>>();

        for handle in handles {
            let (repository, result) = match handle.join() {
                Ok(output) => output,
                Err(_) => {
                    processed_count += 1;
                    failures.push(ReadmeFetchFailure {
                        repository_id: "unknown".to_owned(),
                        full_name: "未知仓库".to_owned(),
                        error: "README 抓取线程异常退出".to_owned(),
                    });
                    emit_task_progress(
                        &app_handle,
                        TaskProgressEvent::running(
                            "fetch-readmes",
                            "readme",
                            "fetch",
                            processed_count,
                            total_count,
                            "README 抓取线程异常退出，已记录失败并继续处理后续仓库",
                            None,
                        ),
                    );
                    continue;
                }
            };

            processed_count += 1;
            emit_task_progress(
                &app_handle,
                TaskProgressEvent::running(
                    "fetch-readmes",
                    "readme",
                    "fetch",
                    processed_count,
                    total_count,
                    format!("已处理 {}", repository.full_name),
                    Some(repository.full_name.clone()),
                ),
            );

            match result {
                Ok(Some(readme)) => match storage.get_readme_hash(&repository.id) {
                    Ok(existing_hash)
                        if existing_hash.as_deref() == Some(readme.content_hash.as_str()) =>
                    {
                        skipped_count += 1;
                    }
                    Ok(_) => match storage.save_readme(&readme) {
                        Ok(()) => fetched_count += 1,
                        Err(error) => failures.push(ReadmeFetchFailure {
                            repository_id: repository.id,
                            full_name: repository.full_name,
                            error,
                        }),
                    },
                    Err(error) => failures.push(ReadmeFetchFailure {
                        repository_id: repository.id,
                        full_name: repository.full_name,
                        error,
                    }),
                },
                Ok(None) => missing_count += 1,
                Err(error) => failures.push(ReadmeFetchFailure {
                    repository_id: repository.id,
                    full_name: repository.full_name,
                    error,
                }),
            }
        }
    }
    let completion_message = format!(
        "README 处理完成：更新 {fetched_count} 个，跳过 {skipped_count} 个，缺失 {missing_count} 个，失败 {} 个",
        failures.len()
    );
    let completion_progress = if failures.is_empty() {
        TaskProgressEvent::succeeded(
            "fetch-readmes",
            "readme",
            total_count,
            total_count,
            completion_message,
        )
    } else {
        TaskProgressEvent::partial(
            "fetch-readmes",
            "readme",
            total_count,
            total_count,
            completion_message,
        )
    };
    emit_task_progress(&app_handle, completion_progress);
    record_manual_readme_follow(&storage, fetched_count);

    let failed_count = failures.len();
    Ok(ReadmeFetchSummary {
        total_count,
        fetched_count,
        skipped_count,
        missing_count,
        failed_count,
        failures,
    })
}

pub(crate) fn partition_readme_fetch_targets<F>(
    repositories: Vec<storage::StoredRepository>,
    only_missing: bool,
    mut readme_hash_for: F,
) -> (
    Vec<storage::StoredRepository>,
    usize,
    Vec<ReadmeFetchFailure>,
)
where
    F: FnMut(&str) -> Result<Option<String>, String>,
{
    if !only_missing {
        return (repositories, 0, Vec::new());
    }

    let mut fetch_targets = Vec::new();
    let mut skipped_count = 0_usize;
    let mut failures = Vec::new();

    for repository in repositories {
        match readme_hash_for(&repository.id) {
            Ok(Some(_)) => skipped_count += 1,
            Ok(None) => fetch_targets.push(repository),
            Err(error) => failures.push(ReadmeFetchFailure {
                repository_id: repository.id,
                full_name: repository.full_name,
                error,
            }),
        }
    }

    (fetch_targets, skipped_count, failures)
}

pub(crate) fn format_repository_batch_label(repositories: &[storage::StoredRepository]) -> String {
    let names = repositories
        .iter()
        .take(3)
        .map(|repository| repository.full_name.as_str())
        .collect::<Vec<_>>()
        .join("、");
    let remaining_count = repositories.len().saturating_sub(3);

    if remaining_count > 0 {
        format!("{names}，另 {remaining_count} 个")
    } else {
        names
    }
}

pub(crate) fn filter_repositories_by_ids(
    repositories: Vec<storage::StoredRepository>,
    repository_ids: Option<Vec<String>>,
) -> Vec<storage::StoredRepository> {
    let Some(repository_ids) = repository_ids else {
        return repositories;
    };
    let requested_ids = repository_ids
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect::<HashSet<_>>();
    if requested_ids.is_empty() {
        return repositories;
    }

    repositories
        .into_iter()
        .filter(|repository| requested_ids.contains(repository.id.as_str()))
        .collect()
}

pub(crate) fn progress_current(current: usize, total: usize) -> usize {
    if total == 0 {
        current
    } else {
        current.min(total)
    }
}
