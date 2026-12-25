use crate::commands::ai_config::load_card_ai_config;
use crate::storage::AppStorage;
use crate::{ai, solve, solve_rerank, v2_ops};
use std::time::Duration;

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
    let deadline = std::time::Instant::now() + Duration::from_secs(solve_rerank::WAIT_SECONDS);
    let task = tauri::async_runtime::spawn_blocking(move || {
        solve_rerank_v2_worker(app_handle, request, deadline)
    });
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

fn solve_rerank_v2_worker(
    app_handle: tauri::AppHandle,
    request: solve_rerank::RerankRequest,
    deadline: std::time::Instant,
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
        |prompt| {
            let mut options = ai::AiCallOptions::SOLVE_RERANK;
            options.timeout_secs = options.timeout_secs.min(
                deadline
                    .saturating_duration_since(std::time::Instant::now())
                    .as_secs(),
            );
            if options.timeout_secs == 0 {
                return Err("AI 精选超时了，这次按本地排序".into());
            }
            let reply = if options.timeout_secs == ai::AiCallOptions::SOLVE_RERANK.timeout_secs {
                ai::complete_solve_rerank(&config, prompt)
            } else {
                ai::complete_solve_rerank_with(&config, prompt, &options)
            }?;
            if std::time::Instant::now() >= deadline {
                return Err("AI 精选超时了，这次按本地排序".into());
            }
            Ok(reply)
        },
    ))
}

use crate::storage::trial::Feedback;
#[tauri::command]
pub(crate) fn get_solve_feedback(
    app_handle: tauri::AppHandle,
    ids: Vec<String>,
) -> Result<Vec<Feedback>, String> {
    AppStorage::from_app_handle(&app_handle)?.solve_feedback(&ids)
}
