use crate::background::{run_background_task, run_background_task_with_failure_progress};
use crate::commands::ai_config::hydrate_ai_request_config;
use crate::commands::recommendation_plan::recommend_github_repositories_worker;
use crate::events::{emit_task_progress, TaskProgressEvent};
use crate::storage::AppStorage;
use crate::{ai, auth, github, storage};
use serde::{Deserialize, Serialize};

pub(crate) const GITHUB_RECOMMENDATION_REFERENCE_LIMIT: usize = 8;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecommendGithubRepositoriesRequest {
    pub(crate) account_id: String,
    pub(crate) repository_ids: Vec<String>,
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
    pub(crate) limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListGithubRecommendationCandidatesRequest {
    account_id: String,
    status: Option<String>,
    category: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateGithubRecommendationCandidateRequest {
    account_id: String,
    full_name: String,
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StarGithubRecommendationCandidateRequest {
    account_id: String,
    full_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FetchGithubRecommendationReadmeRequest {
    account_id: String,
    full_name: String,
    force_refresh: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TranslateGithubRecommendationReadmeRequest {
    account_id: String,
    full_name: String,
    ai_config: Option<ai::AiRequestConfig>,
    force_refresh: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GithubRecommendationResponse {
    pub(crate) rationale_zh: String,
    pub(crate) queries: Vec<String>,
    pub(crate) search_failures: Vec<GithubRecommendationSearchFailure>,
    pub(crate) results: Vec<github::GitHubRepositoryRecommendation>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GithubRecommendationPage {
    rationale_zh: String,
    queries: Vec<String>,
    results: Vec<github::GitHubRepositoryRecommendation>,
    total_count: usize,
    limit: usize,
    offset: usize,
    categories: Vec<storage::GithubRecommendationCategoryCount>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GithubRecommendationReadme {
    pub(crate) full_name: String,
    pub(crate) raw_markdown: String,
    pub(crate) source_path: String,
    pub(crate) fetched_at: String,
    pub(crate) from_cache: bool,
    pub(crate) translation: Option<ai::AiReadmeTranslation>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GithubRecommendationSearchFailure {
    pub(crate) query: String,
    pub(crate) error: String,
}

#[tauri::command]
pub(crate) async fn recommend_github_repositories(
    app_handle: tauri::AppHandle,
    request: RecommendGithubRepositoriesRequest,
) -> Result<GithubRecommendationResponse, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "GitHub 相似项目发现",
        progress_handle,
        "recommend-github-repositories",
        "ai",
        move || recommend_github_repositories_worker(app_handle, request),
    )
    .await
}

#[tauri::command]
pub(crate) fn list_github_recommendation_candidates(
    app_handle: tauri::AppHandle,
    request: ListGithubRecommendationCandidatesRequest,
) -> Result<GithubRecommendationPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let candidates = storage.list_github_recommendation_candidates(
        &request.account_id,
        request.status.as_deref(),
        request.category.as_deref(),
        request.limit.unwrap_or(12),
        request.offset.unwrap_or(0),
    )?;

    Ok(GithubRecommendationPage {
        rationale_zh: candidates.rationale_zh,
        queries: candidates.queries,
        results: candidates.repositories,
        total_count: candidates.total_count,
        limit: candidates.limit,
        offset: candidates.offset,
        categories: candidates.categories,
    })
}

#[tauri::command]
pub(crate) fn update_github_recommendation_candidate_status(
    app_handle: tauri::AppHandle,
    request: UpdateGithubRecommendationCandidateRequest,
) -> Result<storage::GithubRecommendationCandidateState, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.update_github_recommendation_candidate_status(
        &request.account_id,
        &request.full_name,
        &request.status,
    )
}

#[tauri::command]
pub(crate) async fn fetch_github_recommendation_readme(
    app_handle: tauri::AppHandle,
    request: FetchGithubRecommendationReadmeRequest,
) -> Result<GithubRecommendationReadme, String> {
    run_background_task("读取推荐项目介绍", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let full_name = request.full_name.trim().to_owned();
        ensure_github_recommendation_candidate(&storage, &request.account_id, &full_name)?;

        if !request.force_refresh.unwrap_or(false) {
            if let Some(readme) =
                storage.get_github_recommendation_readme(&request.account_id, &full_name)?
            {
                return github_recommendation_readme_response(
                    &storage,
                    &request.account_id,
                    &full_name,
                    readme,
                    true,
                );
            }
        }

        let token = auth::require_github_token()?;
        let readme = github::fetch_readme(&token, &full_name, &full_name)?
            .ok_or_else(|| format!("{full_name} 暂未提供 README"))?;
        storage.save_github_recommendation_readme(&request.account_id, &full_name, &readme)?;
        github_recommendation_readme_response(
            &storage,
            &request.account_id,
            &full_name,
            readme,
            false,
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn translate_github_recommendation_readme(
    app_handle: tauri::AppHandle,
    request: TranslateGithubRecommendationReadmeRequest,
) -> Result<ai::AiReadmeTranslation, String> {
    run_background_task("翻译推荐项目介绍", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let full_name = request.full_name.trim().to_owned();
        ensure_github_recommendation_candidate(&storage, &request.account_id, &full_name)?;
        let readme = storage
            .get_github_recommendation_readme(&request.account_id, &full_name)?
            .ok_or_else(|| "请先加载项目 README，再生成中文翻译。".to_owned())?;
        if !request.force_refresh.unwrap_or(false) {
            if let Some(translation) = storage.get_github_recommendation_translation(
                &request.account_id,
                &full_name,
                &readme.content_hash,
            )? {
                return Ok(cached_github_translation_response(translation));
            }
        }

        let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
        let translation = ai::translate_readme(&ai_config, &full_name, &readme.raw_markdown)?;
        storage.save_github_recommendation_translation(
            &request.account_id,
            &full_name,
            &readme.content_hash,
            &translation.markdown_zh,
            &translation.model,
            translation.input_tokens,
            translation.output_tokens,
            translation.source_char_count,
            translation.translated_char_count,
            translation.is_truncated,
        )?;
        Ok(translation)
    })
    .await
}

fn ensure_github_recommendation_candidate(
    storage: &AppStorage,
    account_id: &str,
    full_name: &str,
) -> Result<(), String> {
    let candidate_exists = storage
        .list_github_recommendation_candidate_states(account_id, &[full_name.to_owned()])?
        .contains_key(full_name);
    if candidate_exists {
        Ok(())
    } else {
        Err("推荐候选项目不存在，请刷新发现列表后重试。".to_owned())
    }
}

pub(crate) fn github_recommendation_readme_response(
    storage: &AppStorage,
    account_id: &str,
    full_name: &str,
    readme: github::ReadmeDocument,
    from_cache: bool,
) -> Result<GithubRecommendationReadme, String> {
    let translation = storage
        .get_github_recommendation_translation(account_id, full_name, &readme.content_hash)?
        .map(cached_github_translation_response);
    Ok(GithubRecommendationReadme {
        full_name: full_name.to_owned(),
        raw_markdown: readme.raw_markdown,
        source_path: readme.source_path,
        fetched_at: readme.fetched_at,
        from_cache,
        translation,
    })
}

fn cached_github_translation_response(
    translation: storage::GithubRecommendationCachedTranslation,
) -> ai::AiReadmeTranslation {
    ai::AiReadmeTranslation {
        markdown_zh: translation.markdown_zh,
        model: translation.model,
        input_tokens: translation.input_tokens,
        output_tokens: translation.output_tokens,
        source_char_count: translation.source_char_count,
        translated_char_count: translation.translated_char_count,
        is_truncated: translation.is_truncated,
    }
}

#[tauri::command]
pub(crate) async fn star_github_recommendation_candidate(
    app_handle: tauri::AppHandle,
    request: StarGithubRecommendationCandidateRequest,
) -> Result<storage::GithubRecommendationCandidateState, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "加入 GitHub Stars",
        progress_handle,
        "star-github-recommendation-candidate",
        "sync",
        move || star_github_recommendation_candidate_worker(app_handle, request),
    )
    .await
}

fn star_github_recommendation_candidate_worker(
    app_handle: tauri::AppHandle,
    request: StarGithubRecommendationCandidateRequest,
) -> Result<storage::GithubRecommendationCandidateState, String> {
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    if request.account_id != account_id {
        return Err(
            "当前 GitHub 账号与候选项目所属账号不一致，请重新连接账号后再操作。".to_owned(),
        );
    }

    let storage = AppStorage::from_app_handle(&app_handle)?;
    let full_name = request.full_name.trim().to_owned();
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "star-github-recommendation-candidate",
            "sync",
            "github-star",
            0,
            2,
            format!("正在确认推荐候选 {}", full_name),
            Some(full_name.clone()),
        ),
    );
    let candidate = storage
        .list_github_recommendation_candidate_states(&account_id, std::slice::from_ref(&full_name))?
        .remove(&full_name)
        .ok_or_else(|| "推荐候选项目不存在，请重新发现后再操作。".to_owned())?;

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "star-github-recommendation-candidate",
            "sync",
            "github-star",
            1,
            2,
            format!("正在加入 {} 到 GitHub Stars", candidate.full_name),
            Some(candidate.full_name.clone()),
        ),
    );
    let lock = github::star_reconciliation_lock(storage.database_path(), &account_id)?;
    let _guard = lock.lock().map_err(|_| "收藏同步暂不可用".to_owned())?;
    github::star_repository(&token, &full_name)?;
    let next_candidate = storage.update_github_recommendation_candidate_status(
        &account_id,
        &candidate.full_name,
        "starred",
    )?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "star-github-recommendation-candidate",
            "sync",
            2,
            2,
            format!("{} 已加入 GitHub Stars", candidate.full_name),
        ),
    );

    Ok(next_candidate)
}
