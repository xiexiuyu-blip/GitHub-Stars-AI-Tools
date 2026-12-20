//! capture commands.
use crate::*;

#[tauri::command]
pub(crate) fn get_local_api_status(
    app_handle: tauri::AppHandle,
) -> Result<local_api::LocalApiStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    Ok(local_api::status(storage.database_path()))
}

#[tauri::command]
pub(crate) fn set_local_api_enabled(
    app_handle: tauri::AppHandle,
    enabled: bool,
) -> Result<local_api::LocalApiStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::set_enabled(storage.database_path(), enabled)
}

#[tauri::command]
pub(crate) fn get_local_api_token(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::token(storage.database_path())
        .ok_or_else(|| "还没有令牌，请先开启本地 API".to_owned())
}

#[tauri::command]
pub(crate) fn rotate_local_api_token(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::rotate_token(storage.database_path())
}

/// 没有收集专用令牌时生成一把，方便工具箱直接复制。完整令牌的读取命令不会自动生成。
#[tauri::command]
pub(crate) fn get_local_api_capture_token(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::ensure_capture_token(storage.database_path())
}

#[tauri::command]
pub(crate) fn rotate_local_api_capture_token(
    app_handle: tauri::AppHandle,
) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::rotate_capture_token(storage.database_path())
}

#[tauri::command]
pub(crate) fn get_local_api_search_token(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::ensure_search_token(storage.database_path())
}

#[tauri::command]
pub(crate) fn rotate_local_api_search_token(
    app_handle: tauri::AppHandle,
) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::rotate_search_token(storage.database_path())
}

#[tauri::command]
pub(crate) fn export_library_csv(
    app_handle: tauri::AppHandle,
    destination: String,
) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::export_csv(storage.database_path(), std::path::Path::new(&destination))
}

#[tauri::command]
pub(crate) fn prepare_knowledge(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let path = storage.database_path();
    let seeded = v2_ops::seed_taxonomy(path)?;
    let classified = v2_ops::rule_classify(path)?;
    let cards = v2_ops::import_summary_cards(path)?;
    Ok(format!(
        "分类种子 {seeded}，规则归类 {classified}，旧摘要转理解卡 {cards}"
    ))
}

#[tauri::command]
pub(crate) fn commit_capture_batch(
    app_handle: tauri::AppHandle,
    text: String,
    source_context: Option<String>,
) -> Result<v2_ops::CaptureCommit, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::commit_capture(
        storage.database_path(),
        &text,
        source_context.as_deref().unwrap_or(""),
    )
}

#[tauri::command]
pub(crate) fn save_capture_source(
    app_handle: tauri::AppHandle,
    request: capture_source::SourceInput,
) -> Result<capture_source::SavedSource, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::save_source(storage.database_path(), request, "paste_batch")
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn get_capture_source(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<capture_source::SourceView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::get_source(storage.database_path(), &id)
}

#[tauri::command]
pub(crate) fn save_capture_source_body(
    app_handle: tauri::AppHandle,
    id: String,
    text: String,
) -> Result<capture_source::SourceView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::save_body(storage.database_path(), &id, &text)
}

#[tauri::command]
pub(crate) fn collect_capture_candidates(
    app_handle: tauri::AppHandle,
    id: String,
    urls: Vec<String>,
) -> Result<capture_source::CollectedCandidates, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::collect_candidates(storage.database_path(), &id, &urls)
}

#[tauri::command]
pub(crate) fn preview_capture(
    app_handle: tauri::AppHandle,
    text: String,
) -> Result<inbox_view::CapturePreview, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::preview_capture(storage.database_path(), &text)
}

#[tauri::command]
pub(crate) fn list_inbox(
    app_handle: tauri::AppHandle,
    status: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<inbox_view::InboxPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::list_inbox(storage.database_path(), status.as_deref(), limit, offset)
}

/// 读取收集箱里还没读过的公开链接。不登录、不带令牌，也不在启动时自动跑。
#[tauri::command]
pub(crate) async fn fetch_inbox_pending(
    app_handle: tauri::AppHandle,
    id: Option<String>,
) -> Result<inbox_fetch::FetchSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        inbox_fetch::fetch_pending(
            storage.database_path(),
            &inbox_fetch::SafePageFetcher,
            id.as_deref(),
            20,
        )
    })
    .await
    .map_err(|_| "收集箱读取失败".to_owned())?
}

#[tauri::command]
pub(crate) fn set_inbox_status(
    app_handle: tauri::AppHandle,
    id: String,
    status: String,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::set_inbox_status(storage.database_path(), &id, &status)
}

#[tauri::command]
pub(crate) fn set_inbox_note(
    app_handle: tauri::AppHandle,
    id: String,
    note: String,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::set_inbox_note(storage.database_path(), &id, &note)
}
