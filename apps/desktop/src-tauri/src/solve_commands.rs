//! solve commands.
use crate::*;

#[tauri::command]
pub(crate) fn get_graph_overview(
    app_handle: tauri::AppHandle,
) -> Result<Vec<v2_ops::CategoryBlock>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::seed_taxonomy(storage.database_path())?;
    v2_ops::rule_classify(storage.database_path())?;
    v2_ops::graph_overview(storage.database_path())
}

#[tauri::command]
pub(crate) fn solve_problem(
    app_handle: tauri::AppHandle,
    question: String,
) -> Result<v2_ops::SolveAnswer, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::solve_problem(storage.database_path(), &question)
}

#[tauri::command]
pub(crate) fn solve_v2(
    app_handle: tauri::AppHandle,
    query: String,
) -> Result<solve::SolveResult, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    solve::solve_query(storage.database_path(), &query)
}

/// 找方案的 AI 精选。本地结果已经先返回；这里最多等 `solve_rerank::WAIT_SECONDS`（95 秒），失败都折成结果里的 status。
/// 95 秒比一次模型请求的时限（`ai::SOLVE_RERANK_TIMEOUT_SECONDS`，90 秒，整个请求合计，不重试）略大：工作线程先自己结束
/// （只剩数据库、钥匙串偶尔的等待可能拖过这 5 秒），这个等待只是兜底，不会再出现「这里已经报超时、后台线程还在悄悄重试、结果进了缓存」。
#[tauri::command]
pub(crate) async fn solve_rerank_v2(
    app_handle: tauri::AppHandle,
    request: solve_rerank::RerankRequest,
) -> Result<solve_rerank::RerankResult, String> {
    let task =
        tauri::async_runtime::spawn_blocking(move || solve_rerank_v2_worker(app_handle, request));
    match tokio::time::timeout(Duration::from_secs(solve_rerank::WAIT_SECONDS), task).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Ok(solve_rerank::RerankResult::failed(
            "AI 精选没成功，这次按本地排序",
        )),
        Err(_) => Ok(solve_rerank::RerankResult::failed(
            "AI 精选超时了，这次按本地排序",
        )),
    }
}

pub(crate) fn solve_rerank_v2_worker(
    app_handle: tauri::AppHandle,
    request: solve_rerank::RerankRequest,
) -> Result<solve_rerank::RerankResult, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let config = match load_card_ai_config(&app_handle) {
        Ok(config) => config,
        Err(_) => {
            return Ok(solve_rerank::RerankResult::skipped(
                "还没配置 AI 服务，这次按本地排序",
            ))
        }
    };
    Ok(solve_rerank::rerank_with(
        storage.database_path(),
        &request,
        &config.model,
        |prompt| ai::complete_solve_rerank(&config, prompt),
    ))
}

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

pub(crate) fn open_pack_database(
    app_handle: &tauri::AppHandle,
) -> Result<rusqlite::Connection, String> {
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
