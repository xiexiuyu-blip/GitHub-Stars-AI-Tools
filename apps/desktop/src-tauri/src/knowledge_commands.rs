//! knowledge commands.
use crate::*;

#[tauri::command]
pub(crate) fn export_library_markdown(
    app_handle: tauri::AppHandle,
    destination: String,
) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::export_markdown(storage.database_path(), std::path::Path::new(&destination))
}

#[tauri::command]
pub(crate) fn log_repository_usage(
    app_handle: tauri::AppHandle,
    entity_id: String,
    verdict: String,
    note: Option<String>,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::log_usage(
        storage.database_path(),
        &entity_id,
        &verdict,
        note.as_deref().unwrap_or(""),
        "ui",
    )
}

#[tauri::command]
pub(crate) fn list_ranking_board(
    app_handle: tauri::AppHandle,
) -> Result<Vec<v2_ops::RankingRow>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::list_ranking_board(storage.database_path())
}

#[tauri::command]
pub(crate) fn get_health_summary(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::health_summary(storage.database_path())
}

#[tauri::command]
pub(crate) fn refresh_ranking_sources(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    rankings_live::refresh_default_sources(storage.database_path())
}

#[tauri::command]
pub(crate) fn set_repository_reading_status(
    app_handle: tauri::AppHandle,
    ids: Vec<String>,
    status: String,
) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::set_reading_statuses(storage.database_path(), &ids, &status)
}

#[tauri::command]
pub(crate) fn merge_knowledge_concepts(
    app_handle: tauri::AppHandle,
    source_id: String,
    target_id: String,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::merge_named_concepts(storage.database_path(), &source_id, &target_id)
}

#[tauri::command]
pub(crate) fn search_library_semantic(
    app_handle: tauri::AppHandle,
    query: String,
) -> Result<Vec<v2_ops::SolveHit>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::semantic_search(storage.database_path(), &query)
}

#[tauri::command]
pub(crate) fn enqueue_missing_cards(app_handle: tauri::AppHandle) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::enqueue_missing_cards(storage.database_path())
}

#[tauri::command]
pub(crate) fn list_scenarios(
    app_handle: tauri::AppHandle,
) -> Result<Vec<scenarios::ScenarioSummary>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    // 只补种子，不在打开列表时做全库归类。
    scenarios::seed_scenarios(storage.database_path())?;
    scenarios::list_scenarios_summary(storage.database_path())
}

#[tauri::command]
pub(crate) fn reclassify_scenarios(
    app_handle: tauri::AppHandle,
) -> Result<scenarios::ClassifyStats, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    scenarios::seed_scenarios(storage.database_path())?;
    scenarios::classify_repositories(storage.database_path(), None)
}

#[tauri::command]
pub(crate) fn set_repository_scenario(
    app_handle: tauri::AppHandle,
    repo_id: String,
    scenario_id: String,
    status: String,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    scenarios::set_repository_scenario(storage.database_path(), &repo_id, &scenario_id, &status)
}

#[tauri::command]
pub(crate) fn list_discover(
    app_handle: tauri::AppHandle,
    scenario_id: Option<String>,
) -> Result<discover::DiscoverView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    discover::list_discover_view(storage.database_path(), scenario_id.as_deref())
}

/// 联网刷新使用阻塞请求，整段放进 spawn_blocking，避免卡住界面。
#[tauri::command]
pub(crate) async fn refresh_discover(
    app_handle: tauri::AppHandle,
    scenario_id: String,
) -> Result<discover::DiscoverRefreshReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let token = auth::optional_github_token();
        discover::refresh_discover_with_token(
            &web_fetch::ReqwestFetcher,
            storage.database_path(),
            &scenario_id,
            now,
            token.as_deref(),
        )
    })
    .await
    .map_err(|_| "发现刷新失败".to_owned())?
}

#[tauri::command]
pub(crate) fn list_discover_feed(
    app_handle: tauri::AppHandle,
    feed_id: String,
    language: Option<String>,
) -> Result<discover_feeds::DiscoverFeedView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    discover_feeds::list_discover_feed(storage.database_path(), &feed_id, language.as_deref())
}

#[tauri::command]
pub(crate) async fn refresh_discover_feed(
    app_handle: tauri::AppHandle,
    feed_id: String,
    language: Option<String>,
) -> Result<discover_feeds::DiscoverFeedRefreshReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let token = auth::optional_github_token();
        discover_feeds::refresh_discover_feed_with(
            &web_fetch::ReqwestFetcher,
            storage.database_path(),
            &feed_id,
            language.as_deref(),
            now,
            token.as_deref(),
        )
    })
    .await
    .map_err(|_| "发现榜单刷新失败".to_owned())?
}

#[tauri::command]
pub(crate) async fn search_discover_github(
    app_handle: tauri::AppHandle,
    query: String,
    time_range: Option<String>,
    sort: Option<String>,
    language: Option<String>,
) -> Result<discover_feeds::DiscoverSearchResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let token = auth::optional_github_token();
        discover_feeds::search_discover_github_with(
            &web_fetch::ReqwestFetcher,
            storage.database_path(),
            &query,
            time_range.as_deref(),
            sort.as_deref(),
            language.as_deref(),
            now,
            token.as_deref(),
        )
    })
    .await
    .map_err(|_| "发现搜索失败".to_owned())?
}

/// 社区信息。无论刷不刷新都走 spawn_blocking；不刷新时不会发起请求。
#[tauri::command]
pub(crate) async fn get_repo_community(
    app_handle: tauri::AppHandle,
    id: String,
    refresh: Option<bool>,
) -> Result<community::RepoCommunity, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        community::get_repo_community_with(
            &web_fetch::ReqwestFetcher,
            storage.database_path(),
            &id,
            refresh.unwrap_or(false),
            now,
        )
    })
    .await
    .map_err(|_| "社区信息读取失败".to_owned())?
}
