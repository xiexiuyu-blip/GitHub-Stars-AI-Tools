use crate::commands::ai_config::hydrate_ai_request_config;
use crate::commands::recommendations::{
    GithubRecommendationResponse, GithubRecommendationSearchFailure,
    RecommendGithubRepositoriesRequest, GITHUB_RECOMMENDATION_REFERENCE_LIMIT,
};
use crate::events::{emit_task_progress, TaskProgressEvent};
use crate::storage::AppStorage;
use crate::{ai, auth, github};
use std::collections::HashSet;

pub(crate) fn recommend_github_repositories_worker(
    app_handle: tauri::AppHandle,
    request: RecommendGithubRepositoriesRequest,
) -> Result<GithubRecommendationResponse, String> {
    let selected_repository_ids = normalize_recommendation_reference_ids(
        request.repository_ids,
        GITHUB_RECOMMENDATION_REFERENCE_LIMIT,
    );
    if selected_repository_ids.is_empty() {
        return Err("请先选择至少一个仓库".to_owned());
    }

    let token = auth::require_github_token()?;
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    let sources = storage
        .list_repository_tagging_sources_by_ids(&request.account_id, &selected_repository_ids)?;
    if sources.is_empty() {
        return Err("选中的仓库不存在或不属于当前账号".to_owned());
    }

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "recommend-github-repositories",
            "ai",
            "plan",
            0,
            sources.len(),
            "正在根据选中仓库生成 GitHub 搜索策略",
            None,
        ),
    );

    let selected_full_names = sources
        .iter()
        .map(|source| source.full_name.clone())
        .collect::<HashSet<_>>();
    let existing_full_names = storage.list_active_repository_full_names(&request.account_id)?;
    let briefs = sources
        .into_iter()
        .map(|source| ai::AiTagRepositoryBrief {
            full_name: source.full_name,
            description: source.description,
            language: source.language,
            topics: source.topics,
            ai_summary: source.ai_summary,
            suggested_tags: source.suggested_tags,
            stars_count: source.stars_count,
        })
        .collect::<Vec<_>>();
    let plan = ai::plan_github_recommendations(&ai_config, &briefs)?;
    let limit = request.limit.unwrap_or(12).clamp(1, 30);
    let per_query = ((limit + plan.queries.len()).max(6) / plan.queries.len()).clamp(5, 10);
    let mut seen_full_names = HashSet::new();
    let mut results = Vec::new();
    let mut search_failures = Vec::new();

    for (index, query) in plan.queries.iter().enumerate() {
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "recommend-github-repositories",
                "ai",
                "github-search",
                index + 1,
                plan.queries.len(),
                format!("正在搜索 GitHub：{query}"),
                None,
            ),
        );

        let repositories = match github::search_repositories(&token, query, per_query) {
            Ok(repositories) => repositories,
            Err(error) => {
                search_failures.push(GithubRecommendationSearchFailure {
                    query: query.clone(),
                    error,
                });
                continue;
            }
        };

        for repository in repositories {
            if selected_full_names.contains(&repository.full_name)
                || existing_full_names.contains(&repository.full_name)
                || !seen_full_names.insert(repository.full_name.clone())
            {
                continue;
            }

            results.push(repository);
            if results.len() >= limit {
                break;
            }
        }

        if results.len() >= limit {
            break;
        }
    }

    if results.is_empty() && search_failures.len() == plan.queries.len() {
        return Err(format_recommendation_search_failure(&search_failures));
    }

    let candidate_states = storage.replace_github_recommendation_candidates(
        &request.account_id,
        &plan.rationale_zh,
        &plan.queries,
        &results,
    )?;
    for repository in &mut results {
        if let Some(candidate_state) = candidate_states.get(&repository.full_name) {
            repository.candidate_id = Some(candidate_state.id.clone());
            repository.candidate_status = Some(candidate_state.status.clone());
        }
    }

    let completion_message = if search_failures.is_empty() {
        format!("已找到 {} 个 GitHub 候选项目", results.len())
    } else {
        format!(
            "已找到 {} 个 GitHub 候选项目，{} 个搜索式暂未完成",
            results.len(),
            search_failures.len(),
        )
    };

    let completion_progress = build_github_recommendation_completion_progress(
        results.len(),
        limit,
        search_failures.len(),
        completion_message,
    );
    emit_task_progress(&app_handle, completion_progress);

    Ok(GithubRecommendationResponse {
        rationale_zh: plan.rationale_zh,
        queries: plan.queries,
        search_failures,
        results,
    })
}

fn format_recommendation_search_failure(
    search_failures: &[GithubRecommendationSearchFailure],
) -> String {
    let first_failure = search_failures
        .first()
        .map(|failure| format!("首个失败搜索式：{}，原因：{}", failure.query, failure.error))
        .unwrap_or_else(|| "没有返回可用候选项目。".to_owned());

    format!(
        "GitHub 相似项目发现失败：所有 GitHub 搜索式都未完成。{first_failure} 请检查网络连接、GitHub Token 权限或稍后重试。"
    )
}

fn build_github_recommendation_completion_progress(
    result_count: usize,
    _limit: usize,
    search_failure_count: usize,
    message: impl Into<String>,
) -> TaskProgressEvent {
    let completed_count = result_count.max(1);
    let message = message.into();

    if search_failure_count > 0 {
        TaskProgressEvent::partial(
            "recommend-github-repositories",
            "ai",
            completed_count,
            completed_count,
            message,
        )
    } else {
        TaskProgressEvent::succeeded(
            "recommend-github-repositories",
            "ai",
            completed_count,
            completed_count,
            message,
        )
    }
}

fn normalize_recommendation_reference_ids(
    repository_ids: Vec<String>,
    limit: usize,
) -> Vec<String> {
    let mut seen_repository_ids = HashSet::new();
    let mut normalized_repository_ids = Vec::new();
    for repository_id in repository_ids {
        let repository_id = repository_id.trim().to_owned();
        if repository_id.is_empty() || !seen_repository_ids.insert(repository_id.clone()) {
            continue;
        }
        normalized_repository_ids.push(repository_id);
        if normalized_repository_ids.len() >= limit {
            break;
        }
    }

    normalized_repository_ids
}

#[cfg(test)]
mod tests;
