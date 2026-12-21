use crate::ai;
use crate::background::run_immediate_blocking_task_with_failure_progress;
use crate::commands::ai_config::hydrate_ai_request_config;
use crate::events::{
    current_event_timestamp, emit_ai_stream_delta, emit_ai_stream_status, emit_task_progress,
    TaskProgressEvent,
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExplainAiSearchTopicRequest {
    topic: String,
    ai_config: ai::AiRequestConfig,
    request_id: Option<String>,
}

#[tauri::command]
pub(crate) async fn explain_ai_search_topic(
    app_handle: tauri::AppHandle,
    request: ExplainAiSearchTopicRequest,
) -> Result<String, String> {
    let progress_handle = app_handle.clone();
    run_immediate_blocking_task_with_failure_progress(
        "AI 搜索解释",
        progress_handle,
        "ai-search-explanation",
        "ai",
        move || explain_ai_search_topic_worker(app_handle, request),
    )
    .await
}

fn explain_ai_search_topic_worker(
    app_handle: tauri::AppHandle,
    request: ExplainAiSearchTopicRequest,
) -> Result<String, String> {
    let topic = request.topic.trim().to_owned();
    if topic.is_empty() {
        return Err("请选择要解释的问题".to_owned());
    }
    let request_id = request
        .request_id
        .clone()
        .unwrap_or_else(|| format!("ai-search-explain-{}", current_event_timestamp()));
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "explain",
        "started",
        "正在生成解释",
        None,
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "ai-search-explanation",
            "ai",
            "explain",
            0,
            1,
            format!("正在解释：{topic}"),
            Some(topic.clone()),
        ),
    );
    let ai_config = hydrate_ai_request_config(&app_handle, Some(request.ai_config))?;
    let stream_app_handle = app_handle.clone();
    let mut latest_stream_text = String::new();
    let content = ai::explain_search_topic_streaming(
        &ai_config,
        &topic,
        &mut |stage, status, delta, text, message| {
            if let Some(next_text) = text {
                latest_stream_text = next_text.to_owned();
            }
            match status {
                "delta" => {
                    let delta = delta.unwrap_or_default();
                    let text = text.unwrap_or(latest_stream_text.as_str());
                    emit_ai_stream_delta(
                        &stream_app_handle,
                        &request_id,
                        "ai-search",
                        stage,
                        delta,
                        text,
                        None,
                    );
                }
                _ => emit_ai_stream_status(
                    &stream_app_handle,
                    &request_id,
                    "ai-search",
                    stage,
                    status,
                    message.unwrap_or("AI 解释状态已更新"),
                    None,
                ),
            }
        },
    )?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded("ai-search-explanation", "ai", 1, 1, "解释完成"),
    );
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "done",
        "finished",
        "解释完成",
        None,
    );
    Ok(content)
}
