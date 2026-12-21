use crate::background::run_background_task_with_failure_progress;
use crate::commands::ai_config::hydrate_ai_request_config;
use crate::events::{
    emit_ai_stream_delta, emit_ai_stream_status, emit_task_progress, TaskProgressEvent,
};
use crate::storage::AppStorage;
use crate::{ai, auth, github, storage};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GenerateAiDocumentRequest {
    repository_id: String,
    account_id: Option<String>,
    ai_config: Option<ai::AiRequestConfig>,
    request_id: Option<String>,
}

#[tauri::command]
pub(crate) async fn generate_repository_ai_document(
    app_handle: tauri::AppHandle,
    request: GenerateAiDocumentRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "AI 摘要生成",
        progress_handle,
        "generate-ai-document",
        "ai",
        move || generate_repository_ai_document_worker(app_handle, request),
    )
    .await
}

fn generate_repository_ai_document_worker(
    app_handle: tauri::AppHandle,
    request: GenerateAiDocumentRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    if storage.has_card_document(&request.repository_id)? {
        return Err("这个收藏已经有新版说明了，旧的「生成中文说明」不会再覆盖它，也不会花 token。（以后会提供「重新整理这一张」。）".to_owned());
    }
    let request_id = request
        .request_id
        .unwrap_or_else(|| format!("repository-ai-{}", request.repository_id));
    let account_id = match request.account_id {
        Some(account_id) => account_id,
        None => {
            let token = auth::require_github_token()?;
            let user = auth::verify_github_token(&token)?;
            user.id.to_string()
        }
    };
    let mut source = storage.get_repository_ai_source(&request.repository_id, Some(&account_id))?;
    let needs_readme_fetch = source.readme.is_none();
    let progress_total = if needs_readme_fetch { 2 } else { 1 };
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "repository-ai-document",
        "prepare",
        "started",
        format!("正在准备解析 {}", source.full_name),
        Some(&source.id),
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "generate-ai-document",
            "ai",
            "prepare",
            0,
            progress_total,
            format!("正在准备 {}", source.full_name),
            Some(source.full_name.clone()),
        ),
    );
    let readme = match source.readme.take() {
        Some(readme) => readme,
        None => {
            let token = auth::require_github_token()?;
            emit_ai_stream_status(
                &app_handle,
                &request_id,
                "repository-ai-document",
                "fetch-readme",
                "started",
                format!("正在补抓 {} 的 README", source.full_name),
                Some(&source.id),
            );
            emit_task_progress(
                &app_handle,
                TaskProgressEvent::running(
                    "generate-ai-document",
                    "ai",
                    "fetch-readme",
                    0,
                    progress_total,
                    format!("正在补抓 {} 的 README", source.full_name),
                    Some(source.full_name.clone()),
                ),
            );
            let fetched = github::fetch_readme(&token, &source.id, &source.full_name)?
                .ok_or_else(|| "该仓库没有可用于 AI 摘要的 README".to_owned())?;
            let content_hash = fetched.content_hash.clone();
            let raw_markdown = fetched.raw_markdown.clone();
            let source_path = fetched.source_path.clone();
            let fetched_at = fetched.fetched_at.clone();
            storage.save_readme(&fetched)?;
            storage::RepositoryReadmeView {
                raw_markdown,
                content_hash,
                source_path,
                fetched_at,
            }
        }
    };
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "repository-ai-document",
        "summarize",
        "started",
        format!("正在生成 {} 的中文解析", source.full_name),
        Some(&source.id),
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "generate-ai-document",
            "ai",
            "summarize",
            progress_total.saturating_sub(1),
            progress_total,
            format!("正在生成 {} 的 AI 摘要", source.full_name),
            Some(source.full_name.clone()),
        ),
    );
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    let stream_app_handle = app_handle.clone();
    let stream_request_id = request_id.clone();
    let stream_repository_id = source.id.clone();
    let mut latest_stream_text = String::new();
    let document = ai::summarize_readme_streaming(
        &ai_config,
        &source.full_name,
        source.description.as_deref(),
        &readme.raw_markdown,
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
                        &stream_request_id,
                        "repository-ai-document",
                        stage,
                        delta,
                        text,
                        Some(&stream_repository_id),
                    );
                }
                _ => emit_ai_stream_status(
                    &stream_app_handle,
                    &stream_request_id,
                    "repository-ai-document",
                    stage,
                    status,
                    message.unwrap_or("AI 解析状态已更新"),
                    Some(&stream_repository_id),
                ),
            }
        },
    )?;

    storage.save_repository_ai_document(storage::RepositoryAiDocumentInput {
        repository_id: &source.id,
        summary_zh: &document.summary_zh,
        readme_zh: document.readme_zh.as_deref(),
        keywords: &document.keywords,
        suggested_tags: &document.suggested_tags,
        model: &document.model,
        prompt_version: &document.prompt_version,
        source_hash: &readme.content_hash,
        input_tokens: document.input_tokens,
        output_tokens: document.output_tokens,
    })?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "generate-ai-document",
            "ai",
            progress_total,
            progress_total,
            format!("{} 的 AI 摘要已生成", source.full_name),
        ),
    );
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "repository-ai-document",
        "done",
        "finished",
        format!("{} 的 AI 解析已生成", source.full_name),
        Some(&source.id),
    );
    storage.get_repository_detail(&source.id, &source.account_id)
}
