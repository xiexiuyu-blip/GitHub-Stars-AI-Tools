use crate::background::run_background_task_with_failure_progress;
use crate::commands::ai_config::hydrate_ai_request_config;
use crate::events::{emit_task_progress, TaskProgressEvent};
use crate::storage::AppStorage;
use crate::{ai, storage};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GenerateAiTagNetworkRequest {
    account_id: String,
    ai_config: Option<ai::AiRequestConfig>,
    limit: Option<usize>,
}

#[tauri::command]
pub(crate) async fn generate_ai_tag_network(
    app_handle: tauri::AppHandle,
    request: GenerateAiTagNetworkRequest,
) -> Result<storage::ApplyAiTagAssignmentsSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "AI 标签网络生成",
        progress_handle,
        "generate-ai-tag-network",
        "ai",
        move || generate_ai_tag_network_worker(app_handle, request),
    )
    .await
}

fn generate_ai_tag_network_worker(
    app_handle: tauri::AppHandle,
    request: GenerateAiTagNetworkRequest,
) -> Result<storage::ApplyAiTagAssignmentsSummary, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    let limit = request.limit.map(|value| value.clamp(1, 1000));
    let sources = storage.list_repository_tagging_sources(&request.account_id, limit)?;

    let repositories = sources
        .into_iter()
        .map(|source| ai::AiTagRepositoryBrief {
            full_name: source.full_name,
            description: source.description,
            language: source.language,
            topics: source.topics,
            ai_summary: source.ai_summary,
            suggested_tags: source.suggested_tags,
            stars_count: source.stars_count,
        })
        .collect::<Vec<_>>();
    if repositories.is_empty() {
        return Err("没有可用于生成标签网络的 Stars 仓库".to_owned());
    }

    let batch_total = repositories
        .chunks(ai::MAX_TAG_NETWORK_REPOSITORIES)
        .count()
        .max(1);
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "generate-ai-tag-network",
            "ai",
            "analyze",
            0,
            batch_total,
            format!(
                "正在基于 {} 个 Stars 简略信息生成标签网络，预计分 {} 批处理",
                repositories.len(),
                batch_total
            ),
            None,
        ),
    );

    let mut assignments = Vec::new();
    let mut failures = Vec::new();
    let mut failed_batch_count = 0_usize;
    let mut consecutive_failures = 0_usize;
    let mut processed_batch_count = 0_usize;
    for (batch_index, batch) in repositories
        .chunks(ai::MAX_TAG_NETWORK_REPOSITORIES)
        .enumerate()
    {
        processed_batch_count = batch_index + 1;
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "generate-ai-tag-network",
                "ai",
                "analyze",
                batch_index,
                batch_total,
                format!(
                    "正在分析第 {} / {} 批 Stars 简略信息（本批 {} 个仓库）",
                    batch_index + 1,
                    batch_total,
                    batch.len()
                ),
                None,
            ),
        );

        match ai::generate_tag_network(&ai_config, batch) {
            Ok(suggestions) => {
                consecutive_failures = 0;
                assignments.extend(suggestions.into_iter().map(|suggestion| {
                    storage::AiTagAssignment {
                        tag_name: suggestion.tag_name,
                        color: suggestion.color,
                        repository_full_names: suggestion.repository_full_names,
                    }
                }));
            }
            Err(error) => {
                failed_batch_count += 1;
                consecutive_failures += 1;
                let failure_message =
                    format!("第 {} / {} 批失败：{error}", batch_index + 1, batch_total);
                failures.push(failure_message.clone());
                emit_task_progress(
                    &app_handle,
                    TaskProgressEvent::running(
                        "generate-ai-tag-network",
                        "ai",
                        "partial-failure",
                        batch_index + 1,
                        batch_total,
                        format!("{failure_message}。已记录失败并继续处理后续批次"),
                        None,
                    ),
                );

                if consecutive_failures >= 3 {
                    let remaining_batch_count = batch_total.saturating_sub(batch_index + 1);
                    if remaining_batch_count > 0 {
                        failures.push(format!(
                            "连续 3 个批次失败，已停止处理剩余 {remaining_batch_count} 个批次"
                        ));
                    }
                    break;
                }
            }
        }
    }

    let assignments = merge_ai_tag_assignments(assignments);
    if assignments.is_empty() {
        let failure_summary = if failures.is_empty() {
            "AI 未返回可用的标签网络结果".to_owned()
        } else {
            failures.join("；")
        };
        return Err(format!("AI 标签网络生成失败：{failure_summary}"));
    }
    let summary = storage.apply_ai_tag_assignments(&request.account_id, &assignments)?;
    if summary.linked_count == 0 {
        return Err(format!(
            "AI 标签网络生成失败：模型返回的仓库名称未匹配到本地 Stars，已跳过 {} 个仓库引用。请重试，或先同步 Stars 后再生成。",
            summary.skipped_repository_count
        ));
    }
    let summary = storage::ApplyAiTagAssignmentsSummary {
        failed_batch_count,
        failures,
        ..summary
    };

    emit_task_progress(
        &app_handle,
        build_ai_tag_network_completion_progress(&summary, processed_batch_count, batch_total),
    );

    Ok(summary)
}

fn build_ai_tag_network_completion_progress(
    summary: &storage::ApplyAiTagAssignmentsSummary,
    processed_batch_count: usize,
    batch_total: usize,
) -> TaskProgressEvent {
    let total = batch_total.max(1);
    let current = processed_batch_count.min(total);
    let message = format_ai_tag_network_success_message(summary);

    if summary.failed_batch_count > 0 {
        TaskProgressEvent::partial("generate-ai-tag-network", "ai", current, total, message)
    } else {
        TaskProgressEvent::succeeded("generate-ai-tag-network", "ai", total, total, message)
    }
}

fn format_ai_tag_network_success_message(
    summary: &storage::ApplyAiTagAssignmentsSummary,
) -> String {
    let base_message = format!(
        "AI 标签网络已生成：{} 个标签，{} 条仓库关联",
        summary.tag_count, summary.linked_count
    );
    if summary.failed_batch_count > 0 {
        format!(
            "{base_message}，{} 个批次失败，可稍后重试补全",
            summary.failed_batch_count
        )
    } else {
        base_message
    }
}

fn merge_ai_tag_assignments(
    assignments: Vec<storage::AiTagAssignment>,
) -> Vec<storage::AiTagAssignment> {
    struct AssignmentAccumulator {
        tag_name: String,
        color: Option<String>,
        repository_full_names: Vec<String>,
        seen_repositories: HashSet<String>,
    }

    let mut order = Vec::new();
    let mut merged: HashMap<String, AssignmentAccumulator> = HashMap::new();
    for assignment in assignments {
        let tag_name = assignment.tag_name.trim();
        if tag_name.is_empty() {
            continue;
        }

        let key = tag_name.to_ascii_lowercase();
        if !merged.contains_key(&key) {
            order.push(key.clone());
        }

        let entry = merged.entry(key).or_insert_with(|| AssignmentAccumulator {
            tag_name: tag_name.to_owned(),
            color: assignment.color.clone(),
            repository_full_names: Vec::new(),
            seen_repositories: HashSet::new(),
        });
        if entry.color.is_none() {
            entry.color = assignment.color;
        }

        for full_name in assignment.repository_full_names {
            let normalized_full_name = full_name.trim();
            if normalized_full_name.is_empty() {
                continue;
            }
            if entry
                .seen_repositories
                .insert(normalized_full_name.to_owned())
            {
                entry
                    .repository_full_names
                    .push(normalized_full_name.to_owned());
            }
        }
    }

    order
        .into_iter()
        .filter_map(|key| merged.remove(&key))
        .filter(|entry| !entry.repository_full_names.is_empty())
        .map(|entry| storage::AiTagAssignment {
            tag_name: entry.tag_name,
            color: entry.color,
            repository_full_names: entry.repository_full_names,
        })
        .collect()
}

#[cfg(test)]
mod tests;
