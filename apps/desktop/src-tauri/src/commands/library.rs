use crate::storage::AppStorage;
use crate::{library, library_view, v2_ops};

#[tauri::command]
pub(crate) fn get_today_overview(
    app_handle: tauri::AppHandle,
) -> Result<library::TodayOverview, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    library::today_overview(storage.database_path())
}

#[tauri::command]
pub(crate) fn list_library_cards(
    app_handle: tauri::AppHandle,
    keyword: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<library::LibraryPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let limit = limit.unwrap_or(50).clamp(1, 200);
    let offset = offset.unwrap_or(0).max(0);
    library::list_library_cards(
        storage.database_path(),
        keyword.as_deref().unwrap_or(""),
        limit,
        offset,
    )
}

#[tauri::command]
pub(crate) fn get_library_item(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<library::LibraryItem, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    library::get_library_item(storage.database_path(), &id)?
        .ok_or_else(|| "没有找到这个条目".to_owned())
}

#[tauri::command]
pub(crate) fn list_library_view(
    app_handle: tauri::AppHandle,
    filters: library_view::LibraryFilters,
) -> Result<library_view::LibraryPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    library_view::list_library_view(storage.database_path(), &filters)
}

#[tauri::command]
pub(crate) fn get_library_detail(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<library_view::LibraryDetail, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    library_view::get_library_detail(storage.database_path(), &id)
}

#[tauri::command]
pub(crate) fn set_library_reading(
    app_handle: tauri::AppHandle,
    ids: Vec<String>,
    group: String,
) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    library_view::set_library_reading(storage.database_path(), &ids, &group)
}

#[tauri::command]
pub(crate) fn get_today_view(
    app_handle: tauri::AppHandle,
) -> Result<library_view::TodayView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let now = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|_| "当前时间格式化失败".to_owned())?;
    library_view::get_today_view(storage.database_path(), &now)
}

#[tauri::command]
pub(crate) fn get_today_actions(
    app_handle: tauri::AppHandle,
) -> Result<v2_ops::TodayActions, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    // 启动时的恢复在 jobs::Worker::start 里做。这里不能再做：它会把正在跑的任务也放回队列。
    v2_ops::today_actions(storage.database_path())
}

#[tauri::command]
pub(crate) fn list_workspace_cards(
    app_handle: tauri::AppHandle,
    keyword: Option<String>,
    language: Option<String>,
    reading: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<v2_ops::WorkspacePage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::list_workspace(
        storage.database_path(),
        keyword.as_deref().unwrap_or(""),
        language.as_deref().unwrap_or(""),
        reading.as_deref().unwrap_or(""),
        limit.unwrap_or(80).clamp(1, 200),
        offset.unwrap_or(0).max(0),
    )
}

#[tauri::command]
pub(crate) fn get_workspace_detail(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<v2_ops::WorkspaceDetail, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::workspace_detail(storage.database_path(), &id)
}

#[tauri::command]
pub(crate) fn search_command_palette(
    app_handle: tauri::AppHandle,
    query: String,
) -> Result<Vec<v2_ops::PaletteHit>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::palette_search(storage.database_path(), &query)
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

use crate::storage::trial::{Snapshot, TrialChange};

#[tauri::command]
pub(crate) fn save_trial_record(
    app_handle: tauri::AppHandle,
    request: TrialChange,
) -> Result<Snapshot, String> {
    AppStorage::from_app_handle(&app_handle)?.save_trial_record(&request)
}
