use crate::storage::AppStorage;
use crate::{auth, community, discover, discover_feeds, web_fetch};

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
        let gateway = crate::reading::network::Github::new(token.clone());
        discover::refresh_discover_with_token(
            &gateway,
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
        let gateway = crate::reading::network::Github::new(token.clone());
        discover_feeds::refresh_discover_feed_with(
            &gateway,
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
        let gateway = crate::reading::network::Github::new(token.clone());
        discover_feeds::search_discover_github_with(
            &gateway,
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
