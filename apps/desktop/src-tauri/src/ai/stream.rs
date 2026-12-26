//! 生成结果与用量回执分别判断。断流不能抹去已读回执，也不允许再发一次。
use super::{
    build_anthropic_message_request, build_openai_chat_request, execute_sse_post,
    extract_anthropic_stream_delta, extract_openai_stream_delta, request_anthropic, request_openai,
    AiRequestConfig, AiStreamCallback, Receipt,
};
use crate::spend_guard;

#[derive(Clone, Copy)]
pub(super) enum Protocol {
    OpenAi,
    Anthropic(u16),
}

pub(super) fn request(
    config: &AiRequestConfig,
    prompt: &str,
    stage: &str,
    emit: &mut AiStreamCallback<'_>,
    protocol: Protocol,
) -> Result<String, String> {
    let (request, name) = match protocol {
        Protocol::OpenAi => (build_openai_chat_request(config, prompt, true), "OpenAI"),
        Protocol::Anthropic(max) => (
            build_anthropic_message_request(config, prompt, max, true),
            "Anthropic",
        ),
    };
    let mut receipt = Receipt::default();
    let response = execute_sse_post(
        &request.endpoint,
        &request.headers,
        &request.body,
        |data, full_text| {
            receipt.observe_event(data, matches!(protocol, Protocol::Anthropic(_)));
            let delta = match protocol {
                Protocol::OpenAi => extract_openai_stream_delta(data)?,
                Protocol::Anthropic(_) => extract_anthropic_stream_delta(data)?,
            };
            if let Some(delta) = delta {
                full_text.push_str(&delta);
                emit(stage, "delta", Some(&delta), Some(full_text), None);
            }
            Ok(())
        },
    );
    match response {
        Ok(content) => {
            spend_guard::record_receipt(
                &config.provider,
                &config.model,
                prompt,
                &content,
                receipt,
            )?;
            if content.trim().is_empty() {
                return Err(format!("{name} 流式响应中没有摘要内容"));
            }
            Ok(content)
        }
        Err(error) if spend_guard::possibly_billed() => {
            if receipt == Receipt::default() {
                spend_guard::retain_reservation();
            } else {
                spend_guard::record_receipt(&config.provider, &config.model, prompt, "", receipt)?;
            }
            Err(error)
        }
        Err(error) => {
            emit(
                stage,
                "fallback",
                None,
                None,
                Some("当前服务未返回可用的流式响应，正在改用普通请求。"),
            );
            match protocol {
                Protocol::OpenAi => request_openai(config, prompt),
                Protocol::Anthropic(max) => request_anthropic(config, prompt, max),
            }
            .map_err(|fallback| format!("{error}；普通请求也失败：{fallback}"))
        }
    }
}
