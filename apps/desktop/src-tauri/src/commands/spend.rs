use crate::{
    jobs,
    spend_guard::ledger::{self, SpendSnapshot},
    spend_guard::review::{review, Review},
    storage::AppStorage,
};

#[tauri::command]
pub(crate) fn get_ai_spend_snapshot(app_handle: tauri::AppHandle) -> Result<SpendSnapshot, String> {
    ledger::snapshot(AppStorage::from_app_handle(&app_handle)?.database_path())
}

#[tauri::command]
pub(crate) fn set_ai_on_demand_budget(
    app_handle: tauri::AppHandle,
    tokens: u64,
) -> Result<SpendSnapshot, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let path = storage.database_path();
    jobs::set_on_demand_budget(&jobs::queue_control_path(path), tokens)?;
    ledger::snapshot(path)
}

#[tauri::command]
pub(crate) fn set_all_paid_ai_paused(
    app_handle: tauri::AppHandle,
    paused: bool,
) -> Result<SpendSnapshot, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let path = storage.database_path();
    jobs::set_all_paid_paused(&jobs::queue_control_path(path), paused)?;
    ledger::snapshot(path)
}

#[tauri::command]
pub(crate) fn review_ai_estimates(
    app_handle: tauri::AppHandle,
    preview_id: Option<String>,
    confirmed: bool,
) -> Result<Review, String> {
    review(
        AppStorage::from_app_handle(&app_handle)?.database_path(),
        preview_id,
        confirmed,
    )
}
