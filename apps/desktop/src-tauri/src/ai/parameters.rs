//! 普通、流式和卡片共用组包。只对匹配原协议和完整端点的具体型号调整参数。
use super::{
    build_endpoint, AiRequestConfig, JsonPostRequest, DEFAULT_ANTHROPIC_BASE_URL,
    DEFAULT_OPENAI_BASE_URL,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use url::Url;

fn addresses(anthropic: bool) -> (&'static str, &'static str) {
    if anthropic {
        (DEFAULT_ANTHROPIC_BASE_URL, "messages")
    } else {
        (DEFAULT_OPENAI_BASE_URL, "chat/completions")
    }
}

pub(crate) fn credential_scope(config: &AiRequestConfig) -> Option<String> {
    let provider = config.provider.trim().to_ascii_lowercase();
    let base = config.base_url.as_deref();
    if provider == "openai-compatible" && base.unwrap_or_default().trim().is_empty() {
        return None;
    }
    if !matches!(
        provider.as_str(),
        "openai" | "openai-compatible" | "anthropic"
    ) {
        return None;
    }
    let (default, suffix) = addresses(provider == "anthropic");
    let mut hash = Sha256::new();
    hash.update(provider);
    // 同时限定列模型地址，完整 chat 地址与普通基址不一定有相同的 GET 路径。
    for path in [suffix, "models"] {
        let target = Url::parse(&build_endpoint(base, default, path)).ok()?;
        if !matches!(target.scheme(), "http" | "https")
            || target.host().is_none()
            || !target.username().is_empty()
            || target.password().is_some()
            || target.fragment().is_some()
        {
            return None;
        }
        hash.update([0]);
        hash.update(target.as_str());
    }
    Some(format!("{:x}", hash.finalize()))
}

fn options(provider: &str, endpoint: &str, model: &str) -> (&'static str, bool) {
    let address = Url::parse(endpoint).ok();
    let canonical = address.as_ref().map(Url::as_str).unwrap_or_default();
    match (
        provider.trim().to_ascii_lowercase().as_str(),
        canonical,
        model,
    ) {
        (
            "openai",
            "https://api.openai.com/v1/chat/completions",
            "gpt-6-luna" | "gpt-6.1-terra" | "gpt-6.2-sol",
        ) => ("max_completion_tokens", false),
        (
            "anthropic",
            "https://api.anthropic.com/v1/messages",
            "claude-haiku-5-5" | "claude-sonnet-5-6" | "claude-opus-5-6",
        )
        | (
            "openai-compatible",
            "https://openrouter.ai/api/v1/chat/completions",
            "anthropic/claude-haiku-5.5" | "openai/gpt-6-luna" | "google/gemini-helium",
        )
        | (
            "openai-compatible",
            "https://api.deepseek.com/v1/chat/completions",
            "deepseek-flash" | "deepseek-v4-pro",
        )
        | (
            "openai-compatible",
            "https://api.moonshot.cn/v1/chat/completions",
            "kimi-k3.1-pro" | "kimi-k3" | "kimi-k3.1-pro-highspeed",
        )
        | (
            "openai-compatible",
            "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
            "qwen-plus" | "qwen4-max",
        )
        | (
            "openai-compatible",
            "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
            "gemini-helium" | "gemini-4-neon" | "gemini-3.8-flash",
        ) => ("max_tokens", false),
        _ => ("max_tokens", true),
    }
}

pub(super) fn chat_request(
    config: &AiRequestConfig,
    system: &str,
    user: &str,
    limit: Option<u32>,
    stream: bool,
    anthropic: bool,
) -> JsonPostRequest {
    let (default, path) = addresses(anthropic);
    let endpoint = build_endpoint(config.base_url.as_deref(), default, path);
    let model = config.model.trim();
    let (field, temperature) = options(&config.provider, &endpoint, model);
    let mut body =
        json!({"model":model, "stream":stream, "messages":[{"role":"user","content":user}]});
    let mut headers = vec![("Content-Type", "application/json".to_owned())];
    let key = config.api_key.trim();
    if anthropic {
        headers.insert(0, ("x-api-key", key.to_owned()));
        headers.insert(1, ("anthropic-version", "2023-06-01".to_owned()));
        body["system"] = json!(system);
    } else {
        if !key.is_empty() {
            headers.insert(0, ("Authorization", format!("Bearer {key}")));
        }
        body["messages"] =
            json!([{"role":"system", "content":system}, {"role":"user", "content":user}]);
    }
    if let Some(value) = limit {
        body[field] = json!(value);
    }
    if temperature {
        body["temperature"] = json!(0.2);
    }
    JsonPostRequest {
        endpoint,
        headers,
        body: body.to_string(),
    }
}
