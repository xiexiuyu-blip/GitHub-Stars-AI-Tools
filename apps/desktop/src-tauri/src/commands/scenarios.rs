use crate::scenarios;
use crate::storage::AppStorage;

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
