use crate::commands::settings::read_app_settings_value;
use crate::storage::AppStorage;
use crate::{card_handler, jobs, v2_ops};

#[tauri::command]
pub(crate) fn list_ai_jobs(app_handle: tauri::AppHandle) -> Result<Vec<v2_ops::JobRow>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::list_jobs(storage.database_path(), 40)
}

#[tauri::command]
pub(crate) fn pause_ai_queue(app_handle: tauri::AppHandle) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::set_queue_paused(storage.database_path(), true)
}

#[tauri::command]
pub(crate) fn resume_ai_queue(app_handle: tauri::AppHandle) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::set_queue_paused(storage.database_path(), false)
}

#[tauri::command]
pub(crate) fn retry_failed_ai_jobs(app_handle: tauri::AppHandle) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::retry_failed_jobs(storage.database_path())
}

#[tauri::command]
pub(crate) fn cancel_ai_job(app_handle: tauri::AppHandle, id: String) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::cancel_job(storage.database_path(), &id)
}

#[tauri::command]
pub(crate) fn set_ai_daily_budget(
    app_handle: tauri::AppHandle,
    tokens: u64,
) -> Result<u64, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::set_daily_budget(storage.database_path(), tokens)
}

#[tauri::command]
pub(crate) fn get_ai_queue_status(
    app_handle: tauri::AppHandle,
) -> Result<jobs::QueueStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    jobs::queue_status(storage.database_path())
}

#[tauri::command]
pub(crate) fn confirm_library_card(app_handle: tauri::AppHandle, id: String) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    card_handler::confirm_card(storage.database_path(), &id)
}

/// 重新整理这一张。花钱的决定只能由 Fox 本人做：界面先展开确认，确认后带 `confirmed = true`。
/// 只给这一张任务写授权，不看每天额度；暂停或没配置 AI 时拒绝。
#[tauri::command]
pub(crate) fn regenerate_library_card(
    app_handle: tauri::AppHandle,
    id: String,
    confirmed: bool,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let settings = read_app_settings_value(&app_handle)?;
    card_handler::request_regenerate(storage.database_path(), &settings, &id, confirmed)
}

#[tauri::command]
pub(crate) fn get_ai_automation(
    app_handle: tauri::AppHandle,
) -> Result<card_handler::AutomationStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let settings = read_app_settings_value(&app_handle)?;
    card_handler::automation_status(storage.database_path(), &settings)
}

#[tauri::command]
pub(crate) fn set_ai_automation(
    app_handle: tauri::AppHandle,
    daily_budget_tokens: u64,
) -> Result<card_handler::AutomationStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let settings = read_app_settings_value(&app_handle)?;
    card_handler::set_automation_budget(storage.database_path(), &settings, daily_budget_tokens)
}

#[tauri::command]
pub(crate) fn enqueue_cards_now(
    app_handle: tauri::AppHandle,
    scope: String,
) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    card_handler::enqueue_cards_for_scope(storage.database_path(), &scope)
}

/// 开始「全量整理」：这一轮不受每天额度限制（最长 48 小时，整理完自动回到每天额度）。
/// 花钱的决定只能由 Fox 本人做：界面先弹确认，确认后带 `confirmed = true` 调用，没带就拒绝。
#[tauri::command]
pub(crate) fn start_full_scan(
    preview_id: Option<String>,
    app_handle: tauri::AppHandle,
    confirmed: bool,
) -> Result<card_handler::AutomationStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let settings = read_app_settings_value(&app_handle)?;
    card_handler::confirm_scan(
        storage.database_path(),
        &settings,
        confirmed,
        preview_id.as_deref(),
    )
}

#[tauri::command]
pub(crate) fn stop_full_scan(
    app_handle: tauri::AppHandle,
) -> Result<card_handler::AutomationStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let settings = read_app_settings_value(&app_handle)?;
    card_handler::stop_full_scan(storage.database_path(), &settings)
}

#[tauri::command]
pub(crate) fn enqueue_missing_cards(app_handle: tauri::AppHandle) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::enqueue_missing_cards(storage.database_path())
}
