use crate::storage::AppStorage;
use crate::{packs, v2_ops};
use std::time::Duration;

#[tauri::command]
pub(crate) fn create_reference_pack(
    app_handle: tauri::AppHandle,
    title: String,
    problem: String,
    question: String,
    format: Option<String>,
) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let answer = v2_ops::solve_problem(storage.database_path(), &question)?;
    let markdown = v2_ops::render_pack(&title, &problem, &answer.owned);
    let content = match format.as_deref().unwrap_or("markdown") {
        "json" => serde_json::json!({
            "title": title,
            "problem": problem,
            "owned": answer.owned,
            "instruction": "只使用列出的仓库和原文摘要，不要补充未给出的安装步骤。"
        })
        .to_string(),
        "agents" => format!("# AGENTS.md\n\n只使用下面列出的仓库和原文摘要，不要补充未给出的安装步骤。\n\n{markdown}"),
        _ => markdown.clone(),
    };
    let id = v2_ops::save_pack(storage.database_path(), &title, &problem, &markdown)?;
    Ok(format!("{id}\n\n{content}"))
}

fn open_pack_database(app_handle: &tauri::AppHandle) -> Result<rusqlite::Connection, String> {
    let storage = AppStorage::from_app_handle(app_handle)?;
    let connection = rusqlite::Connection::open_with_flags(
        storage.database_path(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|error| format!("数据库打开失败：{error}"))?;
    connection
        .busy_timeout(Duration::from_millis(5000))
        .map_err(|error| format!("数据库参数设置失败：{error}"))?;
    Ok(connection)
}

#[tauri::command]
pub(crate) fn build_reference_pack_v2(
    app_handle: tauri::AppHandle,
    request: packs::PackRequest,
    format: packs::PackFormat,
    generated_on: Option<String>,
) -> Result<packs::PackOutput, String> {
    let connection = open_pack_database(&app_handle)?;
    let generated_on = packs::resolve_generated_on(generated_on.as_deref());
    packs::build_pack(&connection, &request, format, &generated_on)
}

#[tauri::command]
pub(crate) fn copy_item_for_codex(
    app_handle: tauri::AppHandle,
    repo_id: String,
    problem: Option<String>,
) -> Result<String, String> {
    let connection = open_pack_database(&app_handle)?;
    packs::render_item_for_codex_with(&connection, &repo_id, problem.as_deref())
}
