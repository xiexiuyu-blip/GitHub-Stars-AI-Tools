use crate::commands::ai_config::hydrate_ai_request_config;
use crate::events::{emit_ai_stream_delta, emit_ai_stream_status};
use crate::{ai, storage};

pub(super) fn conversational_query_reply(query: &str) -> Option<String> {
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

pub(super) fn build_local_search_answer(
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

pub(super) fn build_ai_search_query(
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

#[cfg(test)]
mod tests;
