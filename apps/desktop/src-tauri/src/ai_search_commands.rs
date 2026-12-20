//! ai search commands.
use crate::*;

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

pub(crate) fn batch_generate_repository_ai_documents_worker(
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
pub(crate) const BATCH_STOP_AFTER_FAILURES: usize = 5;
pub(crate) const BATCH_STOP_AFTER_OWN_FAILURES: usize = 20;

#[derive(Default)]
pub(crate) struct BatchBreaker {
    failures: usize,
    own_failures: usize,
}

impl BatchBreaker {
    pub(crate) fn succeeded(&mut self) {
        self.failures = 0;
        self.own_failures = 0;
    }

    /// 记一次失败。该停了就返回触发的上限（连续多少个）。`proven`：这一批里已经成功过。
    pub(crate) fn failed(&mut self, error: &str, proven: bool) -> Option<usize> {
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

pub(crate) enum BatchItemOutcome {
    Generated,
    Skipped,
    MissingReadme,
}

#[tauri::command]
pub(crate) async fn search_repositories(
    app_handle: tauri::AppHandle,
    request: SearchRepositoriesRequest,
) -> Result<storage::AiSearchResponseData, String> {
    let progress_handle = app_handle.clone();
    run_immediate_blocking_task_with_failure_progress(
        "本地知识搜索",
        progress_handle,
        "ai-search",
        "ai",
        move || search_repositories_worker(app_handle, request),
    )
    .await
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

pub(crate) fn explain_ai_search_topic_worker(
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

pub(crate) fn search_repositories_worker(
    app_handle: tauri::AppHandle,
    request: SearchRepositoriesRequest,
) -> Result<storage::AiSearchResponseData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let original_query = request.query.trim().to_owned();
    if let Some(answer) = conversational_query_reply(&original_query) {
        return Ok(storage::AiSearchResponseData {
            query: original_query,
            mode: "conversation".to_owned(),
            results: Vec::new(),
            total_count: 0,
            context_queries_used: Vec::new(),
            context_applied: false,
            ai_enhanced: false,
            ai_query: None,
            ai_rationale_zh: Some("当前内容是对话问候，不应触发仓库召回。".to_owned()),
            ai_error: None,
            answer_zh: Some(answer),
            retrieval_mode: "none".to_owned(),
            vector_applied: false,
            vector_error: None,
        });
    }
    let request_id = request
        .request_id
        .clone()
        .unwrap_or_else(|| format!("ai-search-{}", original_query));
    let context_queries = request.context_queries.unwrap_or_default();
    let context_repository_ids = request.context_repository_ids.unwrap_or_default();
    let ai_config = request.ai_config.clone();
    let progress_total = if ai_config.is_some() { 4 } else { 3 };
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "plan",
        "started",
        if ai_config.is_some() {
            "正在理解你的搜索问题"
        } else {
            "正在准备本地知识搜索"
        },
        None,
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "ai-search",
            "ai",
            "plan",
            0,
            progress_total,
            if ai_config.is_some() {
                "正在理解搜索问题并准备 AI 增强"
            } else {
                "正在准备本地知识搜索"
            },
            Some(original_query.clone()),
        ),
    );
    let (effective_query, metadata) = build_ai_search_query(
        &app_handle,
        &request_id,
        original_query.clone(),
        &context_queries,
        ai_config.clone(),
    )?;
    let should_ai_filter = metadata.ai_enhanced && ai_config.is_some();
    let fallback_metadata = metadata.clone();

    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "vector",
        "started",
        "正在从本地向量索引召回候选仓库",
        None,
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "ai-search",
            "ai",
            "vector",
            progress_total.saturating_sub(2),
            progress_total,
            "正在执行向量召回与严格相关度过滤",
            Some(original_query.clone()),
        ),
    );
    let vector_search = match build_vector_search_scores(
        &app_handle,
        &storage,
        &request.account_id,
        &effective_query,
        request.embedding_config,
        should_ai_filter,
    ) {
        Ok(result) => result,
        Err(error) => VectorSearchOutcome {
            scores: HashMap::new(),
            strict_scores: HashMap::new(),
            error: Some(format!("向量检索已降级：{error}")),
            max_results: 8,
        },
    };
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "vector",
        "finished",
        format!(
            "向量召回完成，获得 {} 个候选仓库",
            vector_search.scores.len()
        ),
        None,
    );

    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "analyze",
        "started",
        "正在核对仓库名称、描述、Topics 和本地摘要",
        None,
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "ai-search",
            "ai",
            "analyze",
            progress_total.saturating_sub(1),
            progress_total,
            "正在融合向量、Stars 元数据、README、AI 摘要、标签和笔记",
            Some(original_query.clone()),
        ),
    );
    let search_limit = if should_ai_filter {
        AI_SEARCH_CANDIDATE_LIMIT
    } else {
        request.limit.unwrap_or(vector_search.max_results)
    };
    let search_max_results = if should_ai_filter {
        AI_SEARCH_CANDIDATE_LIMIT
    } else {
        vector_search.max_results
    };
    let mut response = storage.search_repositories(storage::RepositorySearchOptions {
        query: &effective_query,
        context_queries: &context_queries,
        context_repository_ids: &context_repository_ids,
        limit: search_limit,
        offset: if should_ai_filter {
            0
        } else {
            request.offset.unwrap_or(0)
        },
        max_results: search_max_results,
        candidate_limit: should_ai_filter.then_some(AI_SEARCH_CANDIDATE_LIMIT),
        account_id: Some(&request.account_id),
        vector_scores: &vector_search.scores,
        vector_error: vector_search.error.clone(),
        metadata: Some(metadata),
    })?;
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "analyze",
        "finished",
        format!(
            "本地证据核对完成，保留 {} 个待筛选候选",
            response.total_count
        ),
        None,
    );
    let mut ai_answer_applied = false;
    let mut ai_answer_error = None;
    if response.ai_enhanced && !response.results.is_empty() {
        if let Some(config) = ai_config {
            emit_ai_stream_status(
                &app_handle,
                &request_id,
                "ai-search",
                "answer",
                "started",
                "正在根据检索结果生成回答",
                None,
            );
            let evidence = response
                .results
                .iter()
                .map(|result| ai::AiSearchEvidence {
                    repository_full_name: result.repository.full_name.clone(),
                    description: result.repository.description.clone(),
                    topics: result.repository.topics.clone(),
                    summary_zh: result.ai_summary.clone(),
                })
                .collect::<Vec<_>>();
            match hydrate_ai_request_config(&app_handle, Some(config))
                .and_then(|config| ai::answer_search_results(&config, &original_query, &evidence))
            {
                Ok(answer) => {
                    retain_ai_selected_search_results(&mut response, &answer.repository_full_names);
                    response.answer_zh = Some(answer.answer_zh);
                    ai_answer_applied = true;
                    emit_ai_stream_status(
                        &app_handle,
                        &request_id,
                        "ai-search",
                        "answer",
                        "finished",
                        "已根据检索结果生成回答",
                        None,
                    );
                }
                Err(error) => {
                    eprintln!("AI 搜索筛选失败，已降级到本地证据：{error}");
                    // 被额度拒绝（用完 / 暂停 / 额度是 0）时，原因就是那句话；「去测试 AI 连接」是错的建议
                    let answer_error = if spend_guard::is_refusal(&error) {
                        format!("AI 筛选没有进行，已改用本地证据生成结果。{error}")
                    } else {
                        "AI 筛选未完成，已改用本地证据生成结果。可在设置中测试 AI 连接后重试。"
                            .to_owned()
                    };
                    ai_answer_error = Some(answer_error.clone());
                    emit_ai_stream_status(
                        &app_handle,
                        &request_id,
                        "ai-search",
                        "answer",
                        "fallback",
                        answer_error,
                        None,
                    );
                }
            }
        }
    }
    if !ai_answer_applied {
        if should_ai_filter && ai_answer_error.is_some() {
            response = storage.search_repositories(storage::RepositorySearchOptions {
                query: &effective_query,
                context_queries: &context_queries,
                context_repository_ids: &context_repository_ids,
                limit: request.limit.unwrap_or(vector_search.max_results),
                offset: request.offset.unwrap_or(0),
                max_results: vector_search.max_results,
                candidate_limit: None,
                account_id: Some(&request.account_id),
                vector_scores: &vector_search.strict_scores,
                vector_error: vector_search.error.clone(),
                metadata: Some(fallback_metadata),
            })?;
        }
        if let Some(answer_error) = ai_answer_error {
            response.ai_error = Some(match response.ai_error.take() {
                Some(existing) => format!("{existing}；{answer_error}"),
                None => answer_error,
            });
        }
        limit_search_results(&mut response, AI_SEARCH_FINAL_LIMIT);
        response.answer_zh = Some(build_local_search_answer(&original_query, &response));
    }
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "ai-search",
            "ai",
            progress_total,
            progress_total,
            format!("搜索完成：找到 {} 个匹配仓库", response.total_count),
        ),
    );
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "done",
        "finished",
        format!("搜索完成：找到 {} 个匹配仓库", response.total_count),
        None,
    );
    Ok(response)
}

pub(crate) fn retain_ai_selected_search_results(
    response: &mut storage::AiSearchResponseData,
    repository_full_names: &[String],
) {
    let selected_order = repository_full_names
        .iter()
        .enumerate()
        .map(|(index, name)| (name.to_ascii_lowercase(), index))
        .collect::<HashMap<_, _>>();
    response.results.retain(|result| {
        selected_order.contains_key(&result.repository.full_name.to_ascii_lowercase())
    });
    response.results.sort_by_key(|result| {
        selected_order
            .get(&result.repository.full_name.to_ascii_lowercase())
            .copied()
            .unwrap_or(usize::MAX)
    });
    refresh_search_response_result_state(response);
}

pub(crate) fn limit_search_results(response: &mut storage::AiSearchResponseData, limit: usize) {
    response.results.truncate(limit);
    refresh_search_response_result_state(response);
}

pub(crate) fn refresh_search_response_result_state(response: &mut storage::AiSearchResponseData) {
    response.total_count = response.results.len();
    response.context_applied = response.results.iter().any(|result| {
        result
            .reasons
            .iter()
            .any(|reason| reason.label.starts_with("上下文") || reason.label == "上一轮结果命中")
    });
    response.vector_applied = response.results.iter().any(|result| {
        result
            .reasons
            .iter()
            .any(|reason| reason.label == "语义相似命中")
    });
    response.retrieval_mode = if response.vector_applied {
        "vector+keyword".to_owned()
    } else {
        "keyword".to_owned()
    };
    response.mode = if response.vector_applied && response.ai_enhanced {
        "hybrid".to_owned()
    } else if response.vector_applied {
        "vector".to_owned()
    } else if response.ai_enhanced {
        "ai_enhanced".to_owned()
    } else {
        "local_knowledge".to_owned()
    };
}

pub(crate) fn conversational_query_reply(query: &str) -> Option<String> {
    let normalized = query
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|character| !character.is_whitespace() && !"，。！？,.!?~～".contains(*character))
        .collect::<String>();
    let is_greeting = matches!(
        normalized.as_str(),
        "你好"
            | "您好"
            | "嗨"
            | "哈喽"
            | "hello"
            | "hi"
            | "hey"
            | "谢谢"
            | "感谢"
            | "你是谁"
            | "在吗"
    );
    is_greeting.then(|| {
        "你好！这里用于精准查找你的 GitHub Stars。请描述你想找的项目能力，例如“支持离线缓存的 Rust HTTP 客户端”，我会最多返回 10 个高相关结果。".to_owned()
    })
}

pub(crate) struct VectorSearchOutcome {
    scores: HashMap<String, f64>,
    strict_scores: HashMap<String, f64>,
    error: Option<String>,
    max_results: usize,
}

pub(crate) fn build_vector_search_scores(
    app_handle: &tauri::AppHandle,
    storage: &AppStorage,
    account_id: &str,
    query: &str,
    embedding_config: Option<ai::EmbeddingRequestConfig>,
    allow_broad_candidates: bool,
) -> Result<VectorSearchOutcome, String> {
    let Some(config) = hydrate_embedding_request_config(app_handle, embedding_config)? else {
        return Ok(VectorSearchOutcome {
            scores: HashMap::new(),
            strict_scores: HashMap::new(),
            error: None,
            max_results: 8,
        });
    };
    let cache_dir = app_handle
        .path()
        .app_cache_dir()
        .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
    let service = embedding::EmbeddingService::new(config.clone(), cache_dir);
    service.prepare(&|_| {})?;
    let query_vector = service.embed_query(query)?;
    let storage_model = embedding_storage_model(&config);
    let storage_version = embedding_storage_version(&config);
    let index = vector_index::ZvecRepositoryIndex::from_app_handle(app_handle)?;
    let is_local = config
        .provider
        .trim()
        .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID);
    let request = vector_index::VectorSearchRequest {
        account_id: account_id.to_owned(),
        model: storage_model.clone(),
        vector: query_vector,
        limit: AI_SEARCH_CANDIDATE_LIMIT,
        min_score: vector_candidate_min_score(is_local, config.min_score, allow_broad_candidates),
    };
    let sqlite_state = storage.get_repository_embedding_state(
        account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    let zvec_count = index
        .count(account_id, &storage_model, config.dimensions)
        .ok();
    let zvec_fingerprint = index
        .bucket_fingerprint(account_id, &storage_model, config.dimensions)
        .ok()
        .flatten();
    let mut hits = index.search(&request);
    let should_restore = vector_index_needs_restore(
        hits.is_err(),
        zvec_count,
        sqlite_state.count,
        zvec_fingerprint.as_deref(),
        &sqlite_state.fingerprint,
    );
    if should_restore {
        if sqlite_state.count == 0 {
            index.replace_bucket(account_id, &storage_model, config.dimensions, &[])?;
            hits = Ok(Vec::new());
        } else {
            let stored = storage.list_stored_repository_embeddings(
                account_id,
                &storage_model,
                config.dimensions,
                &storage_version,
            )?;
            let records = stored
                .into_iter()
                .map(|record| vector_index::RepositoryVectorRecord {
                    account_id: record.account_id,
                    repo_id: record.repo_id,
                    source_hash: record.source_hash,
                    model: record.model,
                    vector: record.vector,
                })
                .collect::<Vec<_>>();
            index.replace_bucket(account_id, &storage_model, config.dimensions, &records)?;
            hits = index.search(&request);
        }
    }
    let hits = hits?;
    let scores = hits
        .into_iter()
        .map(|hit| {
            let score = if is_local {
                embedding::normalize_local_similarity(hit.score)
            } else {
                hit.score
            };
            (hit.repo_id, f64::from(score))
        })
        .collect::<HashMap<_, _>>();
    let strict_scores = scores
        .iter()
        .filter(|(_, score)| **score >= f64::from(config.min_score))
        .map(|(repo_id, score)| (repo_id.clone(), *score))
        .collect::<HashMap<_, _>>();
    let message = scores
        .is_empty()
        .then(|| "向量索引尚无达到阈值的候选，已使用严格关键词检索。".to_owned());
    Ok(VectorSearchOutcome {
        scores,
        strict_scores,
        error: message,
        max_results: config.max_results.clamp(1, 10),
    })
}

pub(crate) fn vector_candidate_min_score(
    is_local: bool,
    configured_min_score: f32,
    allow_broad_candidates: bool,
) -> f32 {
    if allow_broad_candidates && is_local {
        embedding::raw_local_similarity_threshold(0.0)
    } else if allow_broad_candidates {
        0.0
    } else if is_local {
        embedding::raw_local_similarity_threshold(configured_min_score)
    } else {
        configured_min_score
    }
}

pub(crate) fn vector_index_needs_restore(
    search_failed: bool,
    zvec_count: Option<usize>,
    sqlite_count: usize,
    zvec_fingerprint: Option<&str>,
    sqlite_fingerprint: &str,
) -> bool {
    search_failed
        || zvec_count != Some(sqlite_count)
        || zvec_fingerprint != Some(sqlite_fingerprint)
}

pub(crate) fn build_local_search_answer(
    query: &str,
    response: &storage::AiSearchResponseData,
) -> String {
    if response.results.is_empty() {
        return format!(
            "没有找到与“{query}”达到相关度门槛的仓库。可以补充技术栈、使用场景或关键能力后再试。"
        );
    }
    let recommendations = response
        .results
        .iter()
        .take(3)
        .map(|result| {
            let summary = result
                .ai_summary
                .as_deref()
                .or(result.repository.description.as_deref())
                .unwrap_or("暂无摘要");
            format!(
                "- {}：{}",
                result.repository.full_name,
                summary.chars().take(100).collect::<String>()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "为“{query}”筛选出 {} 个高相关仓库，优先建议：\n{}",
        response.total_count, recommendations
    )
}

pub(crate) fn build_ai_search_query(
    app_handle: &tauri::AppHandle,
    request_id: &str,
    original_query: String,
    context_queries: &[String],
    ai_config: Option<ai::AiRequestConfig>,
) -> Result<(String, storage::AiSearchMetadata), String> {
    let mut metadata = storage::AiSearchMetadata {
        original_query: original_query.clone(),
        ai_enhanced: false,
        ai_query: None,
        ai_rationale_zh: None,
        ai_error: None,
    };
    let Some(ai_config) = ai_config else {
        return Ok((original_query, metadata));
    };
    if ai_config.provider.trim().eq_ignore_ascii_case("none") {
        return Ok((original_query, metadata));
    }
    if storage::requires_exact_ascii_query_anchor(&original_query) {
        metadata.ai_enhanced = true;
        metadata.ai_query = Some(original_query.clone());
        metadata.ai_rationale_zh =
            Some("短技术词使用完整词精确检索，避免 AI 扩写引入宽泛或无关候选。".to_owned());
        return Ok((original_query, metadata));
    }

    let stream_app_handle = app_handle.clone();
    let mut latest_stream_text = String::new();
    match hydrate_ai_request_config(app_handle, Some(ai_config)).and_then(|config| {
        ai::plan_search_query_streaming(
            &config,
            &original_query,
            context_queries,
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
                            request_id,
                            "ai-search",
                            stage,
                            delta,
                            text,
                            None,
                        );
                    }
                    _ => emit_ai_stream_status(
                        &stream_app_handle,
                        request_id,
                        "ai-search",
                        stage,
                        status,
                        message.unwrap_or("AI 搜索状态已更新"),
                        None,
                    ),
                }
            },
        )
    }) {
        Ok(plan) => {
            let mut terms = vec![plan.search_query.clone()];
            terms.extend(plan.keywords.iter().cloned());
            let effective_query = terms
                .into_iter()
                .map(|term| term.trim().to_owned())
                .filter(|term| !term.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            metadata.ai_enhanced = true;
            metadata.ai_query = Some(effective_query.clone());
            metadata.ai_rationale_zh = Some(plan.rationale_zh);
            emit_ai_stream_status(
                app_handle,
                request_id,
                "ai-search",
                "plan",
                "finished",
                "已经理解问题，开始匹配本地知识库",
                None,
            );
            Ok((effective_query, metadata))
        }
        Err(error) => {
            metadata.ai_error = Some(format!("AI 搜索增强失败，已改用本地知识搜索：{error}"));
            emit_ai_stream_status(
                app_handle,
                request_id,
                "ai-search",
                "plan",
                "failed",
                format!("AI 理解失败，已改用本地知识搜索：{error}"),
                None,
            );
            Ok((original_query, metadata))
        }
    }
}
