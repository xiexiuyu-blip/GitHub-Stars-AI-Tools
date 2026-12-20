//! repository commands.
use crate::*;

#[tauri::command]
pub(crate) fn list_repositories(
    app_handle: tauri::AppHandle,
    request: RepositoryListRequest,
) -> Result<storage::RepositoryListPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    query_repository_page(&storage, request)
}

pub(crate) fn query_repository_page(
    storage: &AppStorage,
    request: RepositoryListRequest,
) -> Result<storage::RepositoryListPage, String> {
    if request.exact_full_name {
        return storage.repository_by_full_name(
            &request.account_id,
            request.keyword.as_deref().unwrap_or_default(),
        );
    }
    storage.list_repository_page(
        request.limit.unwrap_or(1000),
        request.offset.unwrap_or(0),
        storage::RepositoryListFilters {
            account_id: Some(&request.account_id),
            keyword: request.keyword.as_deref(),
            language: request.language.as_deref(),
            tag_id: request.tag_id.as_deref(),
            reading_status: request.reading_status.as_deref(),
        },
    )
}

#[tauri::command]
pub(crate) fn list_repository_languages(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<Vec<String>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.list_repository_languages(Some(&request.account_id))
}

#[tauri::command]
pub(crate) fn get_repository_filter_counts(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<storage::RepositoryFilterCounts, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.get_repository_filter_counts(&request.account_id)
}

#[tauri::command]
pub(crate) fn get_repository_detail(
    app_handle: tauri::AppHandle,
    request: RepositoryDetailRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.get_repository_detail(&request.repository_id, &request.account_id)
}

#[tauri::command]
pub(crate) fn list_tags(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<Vec<storage::TagItem>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.list_tags(&request.account_id)
}

#[tauri::command]
pub(crate) fn create_tag(
    app_handle: tauri::AppHandle,
    request: CreateTagRequest,
) -> Result<storage::TagItem, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.create_tag(&request.account_id, &request.name, request.color.as_deref())
}

#[tauri::command]
pub(crate) fn update_tag(
    app_handle: tauri::AppHandle,
    request: UpdateTagRequest,
) -> Result<storage::TagItem, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    let tag = storage.update_tag(
        &request.account_id,
        &request.tag_id,
        &request.name,
        request.color.as_deref(),
    )?;
    notify_embedding_maintenance();
    Ok(tag)
}

#[tauri::command]
pub(crate) fn delete_tag(
    app_handle: tauri::AppHandle,
    request: DeleteTagRequest,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.delete_tag(&request.account_id, &request.tag_id)?;
    notify_embedding_maintenance();
    Ok(())
}

#[tauri::command]
pub(crate) fn get_repository_annotation(
    app_handle: tauri::AppHandle,
    request: RepositoryAnnotationRequest,
) -> Result<storage::RepositoryAnnotationView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.get_repository_annotation(&request.repository_id, &request.account_id)
}

#[tauri::command]
pub(crate) fn save_repository_annotation(
    app_handle: tauri::AppHandle,
    request: SaveRepositoryAnnotationRequest,
) -> Result<storage::RepositoryAnnotationView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.save_repository_annotation(
        &request.repository_id,
        &request.account_id,
        &request.note_markdown,
        &request.reading_status,
    )
}

#[tauri::command]
pub(crate) fn set_repository_tags(
    app_handle: tauri::AppHandle,
    request: SetRepositoryTagsRequest,
) -> Result<storage::RepositoryAnnotationView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    let annotation = storage.set_repository_tags(
        &request.repository_id,
        &request.account_id,
        &request.tag_ids,
    )?;
    notify_embedding_maintenance();
    Ok(annotation)
}

#[tauri::command]
pub(crate) fn get_dashboard_stats(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<storage::DashboardStatsData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.get_dashboard_stats(Some(&request.account_id))
}

#[tauri::command]
pub(crate) fn get_tag_network_data(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<storage::TagNetworkData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.get_tag_network_data(Some(&request.account_id))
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

pub(crate) fn generate_ai_tag_network_worker(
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

pub(crate) fn build_ai_tag_network_completion_progress(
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

pub(crate) fn format_ai_tag_network_success_message(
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

pub(crate) fn merge_ai_tag_assignments(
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

#[tauri::command]
pub(crate) fn get_profile_stats(
    app_handle: tauri::AppHandle,
    request: Option<ListTagsRequest>,
) -> Result<storage::ProfileStatsData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    // 使用传入的 account_id 或尝试从 auth state 获取
    let account_id = match request {
        Some(req) => req.account_id,
        None => {
            let token = auth::require_github_token()?;
            let user = auth::verify_github_token(&token)?;
            user.id.to_string()
        }
    };
    storage.get_profile_stats(&account_id)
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

pub(crate) fn generate_repository_ai_document_worker(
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
