use crate::commands::embedding_maintenance::notify_embedding_maintenance;
use crate::storage::AppStorage;
use crate::{auth, storage};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepositoryListRequest {
    #[serde(default)]
    exact_full_name: bool,
    limit: Option<usize>,
    offset: Option<usize>,
    account_id: String,
    keyword: Option<String>,
    language: Option<String>,
    tag_id: Option<String>,
    reading_status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListTagsRequest {
    account_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateTagRequest {
    account_id: String,
    name: String,
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateTagRequest {
    account_id: String,
    tag_id: String,
    name: String,
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeleteTagRequest {
    account_id: String,
    tag_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepositoryAnnotationRequest {
    account_id: String,
    repository_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepositoryDetailRequest {
    pub(crate) account_id: String,
    pub(crate) repository_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SaveRepositoryAnnotationRequest {
    account_id: String,
    repository_id: String,
    note_markdown: String,
    reading_status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetRepositoryTagsRequest {
    account_id: String,
    repository_id: String,
    tag_ids: Vec<String>,
}

#[tauri::command]
pub(crate) fn list_repositories(
    app_handle: tauri::AppHandle,
    request: RepositoryListRequest,
) -> Result<storage::RepositoryListPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    query_repository_page(&storage, request)
}

pub(crate) fn query_repository_page(
    storage: &AppStorage,
    request: RepositoryListRequest,
) -> Result<storage::RepositoryListPage, String> {
    if request.exact_full_name {
        return storage.repository_by_full_name(
            &request.account_id,
            request.keyword.as_deref().unwrap_or_default(),
        );
    }
    storage.list_repository_page(
        request.limit.unwrap_or(1000),
        request.offset.unwrap_or(0),
        storage::RepositoryListFilters {
            account_id: Some(&request.account_id),
            keyword: request.keyword.as_deref(),
            language: request.language.as_deref(),
            tag_id: request.tag_id.as_deref(),
            reading_status: request.reading_status.as_deref(),
        },
    )
}

#[tauri::command]
pub(crate) fn list_repository_languages(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<Vec<String>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.list_repository_languages(Some(&request.account_id))
}

#[tauri::command]
pub(crate) fn get_repository_filter_counts(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<storage::RepositoryFilterCounts, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.get_repository_filter_counts(&request.account_id)
}

#[tauri::command]
pub(crate) fn get_repository_detail(
    app_handle: tauri::AppHandle,
    request: RepositoryDetailRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.get_repository_detail(&request.repository_id, &request.account_id)
}

#[tauri::command]
pub(crate) fn list_tags(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<Vec<storage::TagItem>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.list_tags(&request.account_id)
}

#[tauri::command]
pub(crate) fn create_tag(
    app_handle: tauri::AppHandle,
    request: CreateTagRequest,
) -> Result<storage::TagItem, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.create_tag(&request.account_id, &request.name, request.color.as_deref())
}

#[tauri::command]
pub(crate) fn update_tag(
    app_handle: tauri::AppHandle,
    request: UpdateTagRequest,
) -> Result<storage::TagItem, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    let tag = storage.update_tag(
        &request.account_id,
        &request.tag_id,
        &request.name,
        request.color.as_deref(),
    )?;
    notify_embedding_maintenance();
    Ok(tag)
}

#[tauri::command]
pub(crate) fn delete_tag(
    app_handle: tauri::AppHandle,
    request: DeleteTagRequest,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.delete_tag(&request.account_id, &request.tag_id)?;
    notify_embedding_maintenance();
    Ok(())
}

#[tauri::command]
pub(crate) fn get_repository_annotation(
    app_handle: tauri::AppHandle,
    request: RepositoryAnnotationRequest,
) -> Result<storage::RepositoryAnnotationView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.get_repository_annotation(&request.repository_id, &request.account_id)
}

#[tauri::command]
pub(crate) fn save_repository_annotation(
    app_handle: tauri::AppHandle,
    request: SaveRepositoryAnnotationRequest,
) -> Result<storage::RepositoryAnnotationView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.save_repository_annotation(
        &request.repository_id,
        &request.account_id,
        &request.note_markdown,
        &request.reading_status,
    )
}

#[tauri::command]
pub(crate) fn set_repository_tags(
    app_handle: tauri::AppHandle,
    request: SetRepositoryTagsRequest,
) -> Result<storage::RepositoryAnnotationView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    let annotation = storage.set_repository_tags(
        &request.repository_id,
        &request.account_id,
        &request.tag_ids,
    )?;
    notify_embedding_maintenance();
    Ok(annotation)
}

#[tauri::command]
pub(crate) fn get_dashboard_stats(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<storage::DashboardStatsData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.get_dashboard_stats(Some(&request.account_id))
}

#[tauri::command]
pub(crate) fn get_tag_network_data(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<storage::TagNetworkData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.get_tag_network_data(Some(&request.account_id))
}

#[tauri::command]
pub(crate) fn get_profile_stats(
    app_handle: tauri::AppHandle,
    request: Option<ListTagsRequest>,
) -> Result<storage::ProfileStatsData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    // 使用传入的 account_id 或尝试从 auth state 获取
    let account_id = match request {
        Some(req) => req.account_id,
        None => {
            let token = auth::require_github_token()?;
            let user = auth::verify_github_token(&token)?;
            user.id.to_string()
        }
    };
    storage.get_profile_stats(&account_id)
}
