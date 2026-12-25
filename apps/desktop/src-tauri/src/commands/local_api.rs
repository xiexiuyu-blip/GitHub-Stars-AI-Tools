use crate::local_api;
use crate::storage::AppStorage;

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

/// 只在用户点击自检时验证自有监听器。切换世代后旧请求不能借用新库。
#[tauri::command]
pub(crate) async fn check_local_search(app_handle: tauri::AppHandle) -> Result<(), String> {
    let path = AppStorage::database_path_from_app_handle(&app_handle)?;
    let generation = crate::storage::DatabaseGeneration::capture(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = generation.enter()?;
        local_api::check_search(&path)
    })
    .await
    .map_err(|_| "暂时无法完成自检，请稍后重试。")?
}
