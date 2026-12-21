use crate::background::run_background_task;
use crate::commands::ai_config::hydrate_ai_request_config;
use crate::events::{current_event_timestamp, emit_ai_stream_status};
use crate::{ai, spend_guard};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TestAiConnectionRequest {
    ai_config: Option<ai::AiRequestConfig>,
    request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiagnoseAiRequest {
    ai_config: Option<ai::AiRequestConfig>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListAiModelsRequest {
    ai_config: Option<ai::AiRequestConfig>,
}

#[tauri::command]
pub(crate) async fn test_ai_connection(
    app_handle: tauri::AppHandle,
    request: TestAiConnectionRequest,
) -> Result<ai::AiSummaryDocument, String> {
    run_background_task("AI 配置测试", move || {
        test_ai_connection_worker(app_handle, request)
    })
    .await
}

fn test_ai_connection_worker(
    app_handle: tauri::AppHandle,
    request: TestAiConnectionRequest,
) -> Result<ai::AiSummaryDocument, String> {
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    let request_id = request
        .request_id
        .unwrap_or_else(|| format!("ai-config-test-{}", current_event_timestamp()));
    run_ai_connection_probe(&app_handle, &request_id, &ai_config)
}

pub(crate) fn run_ai_connection_probe(
    app_handle: &tauri::AppHandle,
    request_id: &str,
    ai_config: &ai::AiRequestConfig,
) -> Result<ai::AiSummaryDocument, String> {
    emit_ai_stream_status(
        app_handle,
        request_id,
        "ai-config-test",
        "prepare",
        "started",
        "正在准备 AI 测试请求",
        None,
    );
    let result = spend_guard::probe(|| ai::connection_probe(ai_config));

    match result {
        Ok(document) => {
            emit_ai_stream_status(
                app_handle,
                request_id,
                "ai-config-test",
                "done",
                "finished",
                "AI 配置测试完成",
                None,
            );
            Ok(document)
        }
        Err(error) => {
            emit_ai_stream_status(
                app_handle,
                request_id,
                "ai-config-test",
                "error",
                "failed",
                error.clone(),
                None,
            );
            Err(error)
        }
    }
}

#[tauri::command]
pub(crate) fn diagnose_ai_request(
    app_handle: tauri::AppHandle,
    request: DiagnoseAiRequest,
) -> Result<ai::AiRequestDiagnostics, String> {
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    Ok(ai::diagnose_request_config(&ai_config))
}

#[tauri::command]
pub(crate) async fn list_ai_models(
    app_handle: tauri::AppHandle,
    request: ListAiModelsRequest,
) -> Result<Vec<ai::AiModelOption>, String> {
    run_background_task("AI 模型列表获取", move || {
        let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
        ai::list_models(&ai_config)
    })
    .await
}
