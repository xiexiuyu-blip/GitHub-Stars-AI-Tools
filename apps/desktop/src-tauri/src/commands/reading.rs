use super::capture_inbox::{local, StarInboxRepositoryResult};
use crate::{
    reading::{
        media,
        network::Github,
        scheduler::{self, ReadRequest, ReadingView as Document, Reply},
        source::{self, SourceRef, EXPIRED},
    },
    storage::AppStorage,
};
use base64::{engine::general_purpose::STANDARD, Engine};

pub(crate) async fn work<T: Send + 'static>(
    app_handle: tauri::AppHandle,
    f: impl FnOnce(&AppStorage) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || f(&AppStorage::from_app_handle(&app_handle)?))
        .await
        .map_err(|_| "读取失败，请重试。")?
}

#[tauri::command]
pub(crate) async fn open_reading(
    app_handle: tauri::AppHandle,
    source_ref: SourceRef,
) -> Result<Document, String> {
    work(app_handle, move |s| {
        scheduler::view(
            s.database_path(),
            source::open(s.database_path(), &source_ref)?.as_ref(),
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn load_reading_image(
    app_handle: tauri::AppHandle,
    document_id: String,
    revision: String,
    index: usize,
) -> Result<String, String> {
    work(app_handle, move |s| {
        let doc = source::require(s.database_path(), &document_id, &revision)?;
        let png = media::load(&doc, index)?;
        source::require(s.database_path(), &document_id, &revision)?;
        Ok(STANDARD.encode(png))
    })
    .await
}

#[tauri::command]
pub(crate) async fn star_reading_project(
    app_handle: tauri::AppHandle,
    document_id: String,
    revision: String,
    account_id: String,
    confirmed: bool,
    repair: bool,
) -> Result<StarInboxRepositoryResult, String> {
    crate::run_background_task("收藏公开项目", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let doc = source::require(storage.database_path(), &document_id, &revision)?;
        if !confirmed
            || doc.offline
            || doc.owner.as_ref() != Some(&account_id)
            || doc.library_id.is_some()
        {
            return Err(EXPIRED.into());
        }
        local::from_reading(&storage, &account_id, &doc.source, repair)
    })
    .await
}

#[tauri::command]
pub(crate) async fn clear_reading_cache(
    app_handle: tauri::AppHandle,
    confirmed: bool,
) -> Result<(), String> {
    work(app_handle, move |s| {
        if confirmed {
            crate::reading::invalidate();
        }
        crate::reading::cache::clear(s.database_path(), confirmed)
    })
    .await
}

#[tauri::command]
pub(crate) async fn read_segments(
    app_handle: tauri::AppHandle,
    request: ReadRequest,
) -> Result<Vec<Reply>, String> {
    request.validate()?;
    let handle = app_handle.clone();
    work(app_handle, move |s| {
        let model = crate::load_card_ai_config(&handle)?;
        scheduler::read(
            s.database_path(),
            request,
            &Github::current(s.database_path())?,
            &model,
        )
    })
    .await
}
#[tauri::command]
pub(crate) fn cancel_reading(request_id: String) -> Result<bool, String> {
    if request_id.is_empty() || request_id.len() > 128 {
        return Err("无效的阅读请求。".into());
    }
    Ok(scheduler::cancel(request_id))
}
