use crate::background::run_background_task_with_failure_progress;
use crate::commands::accounts::verify_github_token_for_required_action;
use crate::commands::post_sync::{run_post_sync_steps, PostSyncFlow};
use crate::events::{emit_task_progress, TaskProgressEvent, SYNC_SCENARIOS_CHANGED_EVENT};
use crate::storage::AppStorage;
use crate::{auth, github, readme_follow, repository_snapshot};
use serde::Serialize;
use tauri::Emitter;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StarSyncSummary {
    pub(crate) account_id: String,
    pub(crate) scenarios_changed: bool,
    pub(crate) account_login: String,
    pub(crate) active_count: usize,
    pub(crate) created_count: usize,
    pub(crate) updated_count: usize,
    pub(crate) removed_count: usize,
    pub(crate) scanned_count: usize,
}

#[tauri::command]
pub(crate) async fn sync_github_stars(
    app_handle: tauri::AppHandle,
    request_id: Option<u32>,
) -> Result<StarSyncSummary, String> {
    let storage = sync_handle(AppStorage::from_app_handle(&app_handle)?)?;
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Stars 同步",
        progress_handle,
        "sync-stars",
        "sync",
        move || sync_github_stars_worker(app_handle, request_id, storage),
    )
    .await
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

fn sync_github_stars_worker(
    app_handle: tauri::AppHandle,
    request_id: Option<u32>,
    storage: AppStorage,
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
    storage.check_github()?;
    let token = match auth::require_github_token() {
        Ok(token) => token,
        Err(error) => {
            storage.mark_github_accounts_disconnected()?;
            return Err(error);
        }
    };
    let user = verify_github_token_for_required_action(&storage, &token)?;
    let account_id = user.id.to_string();
    if storage.check_github()? != account_id {
        return Err("GitHub 身份已变化，请重新连接。".into());
    }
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
        storage.check_github()?;
        let page_items = github::fetch_starred_repositories_page(&token, &account_id, page)?;
        storage.check_github()?;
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
    // 后处理仍有按路径使用的读写器。分页等待期间不阻塞换库，进入写入与后处理后持有本代凭证。
    let _active = storage.generation().enter()?;
    let result = repository_snapshot::finish(
        &storage,
        account_id.clone(),
        user.login,
        request_id,
        &repositories,
        |completed| {
            drop(guard);
            if storage.check_github().is_ok() {
                emit_task_progress(&app_handle, completed)
            }
        },
        |created_ids, on_scenarios_changed| {
            if storage.check_github().is_err() {
                return;
            }
            run_post_sync_steps(
                &mut PostSyncFlow {
                    on_scenarios_changed,
                    storage: &storage,
                    account_id: &account_id,
                    emit: &|event| {
                        if storage.check_github().is_ok() {
                            emit_task_progress(&app_handle, event)
                        }
                    },
                    fetch: &|repo_id, full_name| {
                        storage.check_github()?;
                        let response = github::fetch_readme(&token, repo_id, full_name);
                        storage.check_github()?;
                        response
                    },
                    now: &std::time::Instant::now,
                    new_star_limits: readme_follow::FetchLimits::for_new_stars(),
                    limits: readme_follow::FetchLimits::for_sync(),
                },
                created_ids,
            );
        },
        |commit| {
            if storage.check_github().is_ok() {
                let _ = app_handle.emit(SYNC_SCENARIOS_CHANGED_EVENT, commit);
            }
        },
    )?;
    storage.check_github()?;
    Ok(result)
}

fn sync_handle(storage: AppStorage) -> Result<AppStorage, String> {
    storage.bind_github()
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

#[cfg(test)]
mod tests;
