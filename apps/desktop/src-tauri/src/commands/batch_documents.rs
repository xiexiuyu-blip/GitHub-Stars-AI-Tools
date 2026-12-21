use crate::background::run_background_task_with_failure_progress;
use crate::commands::ai_config::hydrate_ai_request_config;
use crate::commands::readmes::filter_repositories_by_ids;
use crate::events::{emit_task_progress, progress_current, TaskProgressEvent};
use crate::storage::AppStorage;
use crate::{ai, auth, github, spend_guard, storage};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BatchGenerateAiDocumentsRequest {
    ai_config: Option<ai::AiRequestConfig>,
    limit: Option<usize>,
    only_missing: Option<bool>,
    repository_ids: Option<Vec<String>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BatchAiDocumentSummary {
    total_count: usize,
    generated_count: usize,
    skipped_count: usize,
    missing_readme_count: usize,
    failed_count: usize,
    failures: Vec<BatchAiDocumentFailure>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchAiDocumentFailure {
    repository_id: String,
    full_name: String,
    error: String,
}

#[tauri::command]
pub(crate) async fn batch_generate_repository_ai_documents(
    app_handle: tauri::AppHandle,
    request: BatchGenerateAiDocumentsRequest,
) -> Result<BatchAiDocumentSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "增量 AI 摘要生成",
        progress_handle,
        "batch-generate-ai-documents",
        "ai",
        move || batch_generate_repository_ai_documents_worker(app_handle, request),
    )
    .await
}

fn batch_generate_repository_ai_documents_worker(
    app_handle: tauri::AppHandle,
    request: BatchGenerateAiDocumentsRequest,
) -> Result<BatchAiDocumentSummary, String> {
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let BatchGenerateAiDocumentsRequest {
        ai_config,
        limit,
        only_missing,
        repository_ids,
    } = request;
    let ai_config = hydrate_ai_request_config(&app_handle, ai_config)?;
    let only_missing = only_missing.unwrap_or(true);
    let repositories = filter_repositories_by_ids(
        if only_missing {
            storage.list_repositories_requiring_ai_document(&account_id)?
        } else {
            storage.list_active_repositories(Some(&account_id))?
        },
        repository_ids,
    );
    let processing_limit = limit.map(|value| value.clamp(1, 1000));
    let progress_total = processing_limit
        .map(|limit| limit.min(repositories.len()))
        .unwrap_or(repositories.len());
    let mut scanned_count = 0_usize;
    let mut generated_count = 0_usize;
    let mut skipped_count = 0_usize;
    let mut missing_readme_count = 0_usize;
    let mut failures = Vec::new();
    let mut stopped_by_budget: Option<String> = None;
    let mut breaker = BatchBreaker::default();

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "batch-generate-ai-documents",
            "ai",
            "batch",
            0,
            progress_total,
            if only_missing {
                "正在增量解析缺失或内容已更新的 README"
            } else if processing_limit.is_some() {
                "正在按本次上限批量解析 README"
            } else {
                "正在批量解析全部 Stars 的 README"
            },
            None,
        ),
    );

    for repository in repositories.into_iter().take(progress_total) {
        let repository_name = repository.full_name.clone();
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "batch-generate-ai-documents",
                "ai",
                "check",
                progress_current(scanned_count, progress_total),
                progress_total,
                format!("正在检查 {}", repository_name),
                Some(repository_name.clone()),
            ),
        );
        let result = (|| -> Result<BatchItemOutcome, String> {
            if storage.has_card_document(&repository.id)? {
                return Ok(BatchItemOutcome::Skipped);
            }
            let mut source = storage.get_repository_ai_source(&repository.id, Some(&account_id))?;
            if only_missing {
                if let Some(readme) = source.readme.as_ref() {
                    if storage.get_ai_document_source_hash(&source.id)?.as_deref()
                        == Some(readme.content_hash.as_str())
                    {
                        return Ok(BatchItemOutcome::Skipped);
                    }
                }
            }

            emit_task_progress(
                &app_handle,
                TaskProgressEvent::running(
                    "batch-generate-ai-documents",
                    "ai",
                    "analyze",
                    progress_current(scanned_count, progress_total),
                    progress_total,
                    format!("正在分析 {}", source.full_name),
                    Some(source.full_name.clone()),
                ),
            );
            let readme = match source.readme.take() {
                Some(readme) => readme,
                None => {
                    emit_task_progress(
                        &app_handle,
                        TaskProgressEvent::running(
                            "batch-generate-ai-documents",
                            "ai",
                            "fetch-readme",
                            progress_current(scanned_count, progress_total),
                            progress_total,
                            format!("正在抓取 {} 的 README", source.full_name),
                            Some(source.full_name.clone()),
                        ),
                    );
                    let Some(fetched) =
                        github::fetch_readme(&token, &source.id, &source.full_name)?
                    else {
                        return Ok(BatchItemOutcome::MissingReadme);
                    };
                    let readme_view = storage::RepositoryReadmeView {
                        raw_markdown: fetched.raw_markdown.clone(),
                        content_hash: fetched.content_hash.clone(),
                        source_path: fetched.source_path.clone(),
                        fetched_at: fetched.fetched_at.clone(),
                    };
                    storage.save_readme(&fetched)?;
                    readme_view
                }
            };

            if only_missing
                && storage.get_ai_document_source_hash(&source.id)?.as_deref()
                    == Some(readme.content_hash.as_str())
            {
                return Ok(BatchItemOutcome::Skipped);
            }

            emit_task_progress(
                &app_handle,
                TaskProgressEvent::running(
                    "batch-generate-ai-documents",
                    "ai",
                    "summarize",
                    progress_current(scanned_count, progress_total),
                    progress_total,
                    format!("正在让 AI 解析 {}", source.full_name),
                    Some(source.full_name.clone()),
                ),
            );
            let document = ai::summarize_readme(
                &ai_config,
                &source.full_name,
                source.description.as_deref(),
                &readme.raw_markdown,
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
            Ok(BatchItemOutcome::Generated)
        })();

        match result {
            Ok(BatchItemOutcome::Generated) => {
                generated_count += 1;
                breaker.succeeded();
            }
            Ok(BatchItemOutcome::Skipped) => skipped_count += 1,
            Ok(BatchItemOutcome::MissingReadme) => missing_readme_count += 1,
            // 额度用完（或被暂停）：后面的每一个都会被同样拒绝，不要把整批都记成失败，到这里停下。
            Err(error) if spend_guard::is_refusal(&error) => {
                stopped_by_budget = Some(error);
                break;
            }
            Err(error) => {
                failures.push(BatchAiDocumentFailure {
                    repository_id: repository.id,
                    full_name: repository.full_name,
                    error: error.clone(),
                });
                if let Some(limit) = breaker.failed(&error, generated_count > 0) {
                    stopped_by_budget = Some(format!(
                        "连续 {limit} 个仓库都失败了，先停下（最后一个错误：{error}）。请检查 AI 引擎设置、账户余额和网络后再试。"
                    ));
                    // 这一个已经试过了，要算进「已处理」
                    scanned_count += 1;
                    break;
                }
            }
        }
        scanned_count += 1;
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "batch-generate-ai-documents",
                "ai",
                "save",
                progress_current(scanned_count, progress_total),
                progress_total,
                format!("已处理 {}", repository_name),
                Some(repository_name),
            ),
        );
    }
    let completion_message = if let Some(reason) = stopped_by_budget.as_deref() {
        format!("已停止：已生成 {generated_count} 个，跳过 {skipped_count} 个。{reason}")
    } else if skipped_count == progress_total {
        "中文说明已经是最新的，不用再整理。".to_owned()
    } else {
        format!(
            "增量 AI 完成：生成 {generated_count} 个，跳过 {skipped_count} 个，缺少 README {missing_readme_count} 个，失败 {} 个",
            failures.len(),
        )
    };
    let completion_progress = if failures.is_empty() && stopped_by_budget.is_none() {
        TaskProgressEvent::succeeded(
            "batch-generate-ai-documents",
            "ai",
            progress_current(scanned_count, progress_total),
            progress_total,
            completion_message,
        )
    } else {
        TaskProgressEvent::partial(
            "batch-generate-ai-documents",
            "ai",
            progress_current(scanned_count, progress_total),
            progress_total,
            completion_message,
        )
    };
    emit_task_progress(&app_handle, completion_progress);

    Ok(BatchAiDocumentSummary {
        total_count: scanned_count,
        generated_count,
        skipped_count,
        missing_readme_count,
        failed_count: failures.len(),
        failures,
    })
}

/// 整批解析的断路器：连续失败太多就停下，别把几百个仓库一个个试完。
/// - 连续 5 个失败：多半是配置的问题（密钥 / 模型 / 额度 / 网络），不是某个仓库的问题；
/// - 成功过一次之后，某个仓库自己的问题（README 太长、内容被服务商拒绝）只按更宽的 20 个算：
///   一小撮特殊仓库不该让每次「增量」都卡在它们前面，但连着 20 个都被拒绝也不对劲（比如账户余额没了）。
const BATCH_STOP_AFTER_FAILURES: usize = 5;

const BATCH_STOP_AFTER_OWN_FAILURES: usize = 20;

#[derive(Default)]
struct BatchBreaker {
    failures: usize,
    own_failures: usize,
}

impl BatchBreaker {
    fn succeeded(&mut self) {
        self.failures = 0;
        self.own_failures = 0;
    }

    /// 记一次失败。该停了就返回触发的上限（连续多少个）。`proven`：这一批里已经成功过。
    fn failed(&mut self, error: &str, proven: bool) -> Option<usize> {
        if proven && ai::is_repository_specific_failure(error) {
            self.own_failures += 1;
            (self.own_failures >= BATCH_STOP_AFTER_OWN_FAILURES)
                .then_some(BATCH_STOP_AFTER_OWN_FAILURES)
        } else {
            self.failures += 1;
            (self.failures >= BATCH_STOP_AFTER_FAILURES).then_some(BATCH_STOP_AFTER_FAILURES)
        }
    }
}

enum BatchItemOutcome {
    Generated,
    Skipped,
    MissingReadme,
}

#[cfg(test)]
mod tests;
