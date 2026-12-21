use crate::storage::AppStorage;
use crate::{capture, capture_source, inbox_fetch, inbox_view, v2_ops};

#[tauri::command]
pub(crate) fn extract_links_from_text(text: String) -> Vec<capture::ExtractedLink> {
    capture::extract_links_from_text(&text)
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
