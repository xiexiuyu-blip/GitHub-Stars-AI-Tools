mod query;
pub(crate) mod topic;
mod vector;

use self::query::{build_ai_search_query, build_local_search_answer, conversational_query_reply};
use self::vector::{build_vector_search_scores, VectorSearchOutcome};
use crate::background::run_immediate_blocking_task_with_failure_progress;
use crate::commands::ai_config::hydrate_ai_request_config;
use crate::events::{emit_ai_stream_status, emit_task_progress, TaskProgressEvent};
use crate::storage::AppStorage;
use crate::{ai, spend_guard, storage};
use serde::Deserialize;
use std::collections::HashMap;

const AI_SEARCH_CANDIDATE_LIMIT: usize = 30;

const AI_SEARCH_FINAL_LIMIT: usize = 10;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchRepositoriesRequest {
    query: String,
    limit: Option<usize>,
    offset: Option<usize>,
    account_id: String,
    context_queries: Option<Vec<String>>,
    context_repository_ids: Option<Vec<String>>,
    ai_config: Option<ai::AiRequestConfig>,
    embedding_config: Option<ai::EmbeddingRequestConfig>,
    request_id: Option<String>,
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

fn search_repositories_worker(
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

fn retain_ai_selected_search_results(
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

fn limit_search_results(response: &mut storage::AiSearchResponseData, limit: usize) {
    response.results.truncate(limit);
    refresh_search_response_result_state(response);
}

fn refresh_search_response_result_state(response: &mut storage::AiSearchResponseData) {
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

#[cfg(test)]
mod tests;
