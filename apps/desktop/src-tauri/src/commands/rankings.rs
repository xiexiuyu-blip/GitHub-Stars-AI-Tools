use crate::background::run_background_task;
use crate::commands::recommendations::{
    github_recommendation_readme_response, GithubRecommendationReadme,
};
use crate::storage::AppStorage;
use crate::{auth, github, ranking_query, rankings_live, storage, v2_ops};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListGithubRankingsRequest {
    account_id: String,
    kind: String,
    language: Option<String>,
    page: Option<usize>,
    limit: Option<usize>,
    force_refresh: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListPersonalRankingsRequest {
    account_id: String,
    kind: String,
    language: Option<String>,
    page: Option<usize>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FetchGithubRankingReadmeRequest {
    account_id: String,
    full_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StarGithubRankingRepositoryRequest {
    account_id: String,
    full_name: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RankingItem {
    full_name: String,
    description: Option<String>,
    language: Option<String>,
    topics: Vec<String>,
    html_url: String,
    stars_count: u64,
    forks_count: u64,
    pushed_at: Option<String>,
    starred_at: Option<String>,
    is_starred: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RankingPage {
    kind: String,
    items: Vec<RankingItem>,
    total_count: usize,
    page: usize,
    limit: usize,
    has_more: bool,
    generated_at: String,
    is_stale: bool,
    from_cache: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RankingStarResult {
    full_name: String,
    is_starred: bool,
}

#[tauri::command]
pub(crate) fn list_ranking_board(
    app_handle: tauri::AppHandle,
) -> Result<Vec<v2_ops::RankingRow>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::list_ranking_board(storage.database_path())
}

#[tauri::command]
pub(crate) fn refresh_ranking_sources(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    rankings_live::refresh_default_sources(storage.database_path())
}

#[tauri::command]
pub(crate) async fn list_github_rankings(
    app_handle: tauri::AppHandle,
    request: ListGithubRankingsRequest,
) -> Result<RankingPage, String> {
    run_background_task("加载开源榜单", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let page = request.page.unwrap_or(1).max(1);
        let limit = request.limit.unwrap_or(20).clamp(1, 50);
        let language = request
            .language
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let cache_key = format!(
            "{}:{}:{}:{}:{}",
            request.account_id,
            request.kind.trim(),
            language.unwrap_or("all"),
            page,
            limit,
        );
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let cached = storage.get_github_ranking_cache(&cache_key)?;
        let starred_full_names = storage.list_active_repository_full_names(&request.account_id)?;

        if !request.force_refresh.unwrap_or(false) {
            if let Some(cache) = cached.as_ref() {
                if ranking_query::is_ranking_cache_fresh(cache.fetched_at, now) {
                    return parse_cached_ranking_page(cache, false, &starred_full_names);
                }
            }
        }

        let thirty_days_ago = (time::OffsetDateTime::now_utc() - time::Duration::days(30))
            .date()
            .to_string();
        let ninety_days_ago = (time::OffsetDateTime::now_utc() - time::Duration::days(90))
            .date()
            .to_string();
        let one_year_ago = (time::OffsetDateTime::now_utc() - time::Duration::days(365))
            .date()
            .to_string();
        let query = ranking_query::build_global_ranking_query(
            request.kind.trim(),
            language,
            ranking_query::RankingDateThresholds {
                thirty_days_ago: &thirty_days_ago,
                ninety_days_ago: &ninety_days_ago,
                one_year_ago: &one_year_ago,
            },
        )?;
        let token = auth::require_github_token()?;
        match github::search_repository_page(&token, &query, "stars", "desc", page, limit) {
            Ok(result) => {
                let accessible_total = result.total_count.min(1_000);
                let response = RankingPage {
                    kind: request.kind.trim().to_owned(),
                    items: result
                        .items
                        .into_iter()
                        .map(|repository| RankingItem {
                            is_starred: starred_full_names.contains(&repository.full_name),
                            full_name: repository.full_name,
                            description: repository.description,
                            language: repository.language,
                            topics: repository.topics,
                            html_url: repository.html_url,
                            stars_count: repository.stars_count,
                            forks_count: repository.forks_count,
                            pushed_at: repository.pushed_at,
                            starred_at: None,
                        })
                        .collect(),
                    total_count: accessible_total,
                    page,
                    limit,
                    has_more: page.saturating_mul(limit) < accessible_total,
                    generated_at: current_ranking_timestamp()?,
                    is_stale: false,
                    from_cache: false,
                };
                let payload_json = serde_json::to_string(&response)
                    .map_err(|error| format!("GitHub 排行榜缓存序列化失败：{error}"))?;
                storage.save_github_ranking_cache(&cache_key, &payload_json, now)?;
                Ok(response)
            }
            Err(error) => match cached.as_ref() {
                Some(cache) => parse_cached_ranking_page(cache, true, &starred_full_names),
                None => Err(error),
            },
        }
    })
    .await
}

#[tauri::command]
pub(crate) fn list_personal_rankings(
    app_handle: tauri::AppHandle,
    request: ListPersonalRankingsRequest,
) -> Result<RankingPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let page = request.page.unwrap_or(1).max(1);
    let limit = request.limit.unwrap_or(20).clamp(1, 50);
    let repository_page = storage.list_personal_ranking_page(
        limit,
        (page - 1).saturating_mul(limit),
        &request.account_id,
        request.language.as_deref(),
        request.kind.trim(),
    )?;
    let total_count = repository_page.total_count;

    Ok(RankingPage {
        kind: request.kind.trim().to_owned(),
        items: repository_page
            .items
            .into_iter()
            .map(|repository| RankingItem {
                full_name: repository.full_name,
                description: repository.description,
                language: repository.language,
                topics: repository.topics,
                html_url: repository.html_url,
                stars_count: repository.stars_count,
                forks_count: repository.forks_count,
                pushed_at: repository.pushed_at,
                starred_at: Some(repository.starred_at),
                is_starred: true,
            })
            .collect(),
        total_count,
        page,
        limit,
        has_more: page.saturating_mul(limit) < total_count,
        generated_at: current_ranking_timestamp()?,
        is_stale: false,
        from_cache: false,
    })
}

#[tauri::command]
pub(crate) async fn fetch_github_ranking_readme(
    app_handle: tauri::AppHandle,
    request: FetchGithubRankingReadmeRequest,
) -> Result<GithubRecommendationReadme, String> {
    run_background_task("读取排行榜项目介绍", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let full_name = request.full_name.trim().to_owned();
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
pub(crate) async fn star_github_ranking_repository(
    app_handle: tauri::AppHandle,
    request: StarGithubRankingRepositoryRequest,
) -> Result<RankingStarResult, String> {
    run_background_task("加入 GitHub Stars", move || {
        let token = auth::require_github_token()?;
        let user = auth::verify_github_token(&token)?;
        if request.account_id != user.id.to_string() {
            return Err("当前 GitHub 账号与排行榜所属账号不一致，请重新连接后再操作。".to_owned());
        }
        let full_name = request.full_name.trim().to_owned();
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let lock = github::star_reconciliation_lock(storage.database_path(), &request.account_id)?;
        let _guard = lock.lock().map_err(|_| "收藏同步暂不可用".to_owned())?;
        github::star_repository(&token, &full_name)?;
        Ok(RankingStarResult {
            full_name,
            is_starred: true,
        })
    })
    .await
}

fn parse_cached_ranking_page(
    cache: &storage::GithubRankingCacheEntry,
    is_stale: bool,
    starred_full_names: &HashSet<String>,
) -> Result<RankingPage, String> {
    let mut response = serde_json::from_str::<RankingPage>(&cache.payload_json)
        .map_err(|error| format!("GitHub 排行榜缓存内容解析失败：{error}"))?;
    response.from_cache = true;
    response.is_stale = is_stale;
    for repository in &mut response.items {
        repository.is_starred = starred_full_names.contains(&repository.full_name);
    }
    Ok(response)
}

fn current_ranking_timestamp() -> Result<String, String> {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|error| format!("排行榜生成时间格式化失败：{error}"))
}
