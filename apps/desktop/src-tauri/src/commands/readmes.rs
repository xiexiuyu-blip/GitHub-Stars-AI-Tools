use crate::background::run_background_task_with_failure_progress;
use crate::commands::post_sync::record_manual_readme_follow;
use crate::commands::repositories::RepositoryDetailRequest;
use crate::events::{emit_task_progress, TaskProgressEvent};
use crate::storage::AppStorage;
use crate::{auth, github, storage};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::thread;

pub(crate) const README_FETCH_CONCURRENCY: usize = 6;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReadmeFetchSummary {
    total_count: usize,
    fetched_count: usize,
    skipped_count: usize,
    missing_count: usize,
    failed_count: usize,
    failures: Vec<ReadmeFetchFailure>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadmeFetchFailure {
    repository_id: String,
    full_name: String,
    error: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FetchReadmesRequest {
    only_missing: Option<bool>,
    repository_ids: Option<Vec<String>>,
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

fn fetch_repository_readme_worker(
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

fn fetch_repository_readmes_worker(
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

fn partition_readme_fetch_targets<F>(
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

fn format_repository_batch_label(repositories: &[storage::StoredRepository]) -> String {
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

#[cfg(test)]
mod tests;
