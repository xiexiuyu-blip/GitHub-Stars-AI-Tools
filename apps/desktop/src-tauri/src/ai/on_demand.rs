//! 按需入口只发一次，不走流式回退、同源跳转或 JSON 修复。
use super::*;
use crate::spend_guard::{self, Demand};
pub(crate) fn ask(
    config: &AiRequestConfig,
    purpose: Demand,
    system: &str,
    user: &str,
    cap: u32,
    live: &dyn Fn() -> Result<(), String>,
) -> Result<String, String> {
    tracked(config, purpose, system, user, cap, live, &|| {})
}
pub(crate) fn tracked(
    config: &AiRequestConfig,
    purpose: Demand,
    system: &str,
    user: &str,
    cap: u32,
    live: &dyn Fn() -> Result<(), String>,
    on_send: &dyn Fn(),
) -> Result<String, String> {
    let provider = validate_request_config(config)?;
    let anthropic = provider == "anthropic";
    if !anthropic && provider != "openai" {
        return Err("暂不支持此接口。".into());
    }
    let prompt = format!("{system}\n{user}");
    let request = parameters::chat_request(config, system, user, Some(cap), false, anthropic);
    let options = AiCallOptions {
        max_tokens: Some(cap),
        timeout_secs: 60,
        max_attempts: 1,
        single_request: true,
        bill_slow_failures: true,
    };
    live()?;
    let _permit = spend_guard::on_demand(&prompt, purpose, cap)?;
    let response = execute_gated_post(
        &request.endpoint,
        &request.headers,
        &request.body,
        &options,
        live,
        on_send,
    )?;
    if !response.status_success {
        return Err("模型请求未成功。".into());
    }
    let parsed = if anthropic {
        card_chat::parse_anthropic_reply(&response.body)
    } else {
        card_chat::parse_openai_chat_reply(&response.body)
    };
    // 业务内容无效时也优先按响应中的真实回执结算。
    let usage = serde_json::from_str::<serde_json::Value>(&response.body)
        .ok()
        .and_then(|v| {
            if anthropic {
                usage_from_json(&v["usage"], "input_tokens", "output_tokens")
            } else {
                usage_from_json(&v["usage"], "prompt_tokens", "completion_tokens")
            }
        });
    spend_guard::record_after_request(
        &config.provider,
        &config.model,
        &prompt,
        parsed.as_ref().map(|r| r.content.as_str()).unwrap_or(""),
        usage,
    )?;
    parsed
        .map(|r| r.content)
        .map_err(|_| "模型返回格式异常。".into())
}
#[cfg(test)]
mod tests;
