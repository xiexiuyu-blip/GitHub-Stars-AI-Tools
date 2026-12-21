use crate::commands::credentials::{read_ai_api_key_for_provider, read_embedding_api_key};
use crate::commands::settings::app_settings_path;
use crate::{ai, embedding};
use std::fs;

pub(crate) fn hydrate_ai_request_config(
    app_handle: &tauri::AppHandle,
    config: Option<ai::AiRequestConfig>,
) -> Result<ai::AiRequestConfig, String> {
    let saved_config = load_saved_ai_request_config(app_handle)?;
    let mut config = merge_ai_request_config(config, saved_config.as_ref())?;
    if config.api_key.trim().is_empty() && !config.provider.trim().eq_ignore_ascii_case("none") {
        let can_use_keyless_local_ai = can_use_ai_without_api_key(&config);
        match read_ai_api_key_for_provider(&config.provider) {
            Ok(Some(api_key)) if !api_key.trim().is_empty() => config.api_key = api_key,
            Ok(_) => {}
            Err(_) if can_use_keyless_local_ai => {}
            Err(error) => return Err(error),
        }
    }
    Ok(config)
}

pub(crate) fn hydrate_embedding_request_config(
    app_handle: &tauri::AppHandle,
    config: Option<ai::EmbeddingRequestConfig>,
) -> Result<Option<ai::EmbeddingRequestConfig>, String> {
    let saved_config = load_saved_embedding_request_config(app_handle)?;
    let Some(config) = config.or(saved_config) else {
        return Ok(None);
    };
    if !config.enabled || config.provider.trim().eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    if config
        .provider
        .trim()
        .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
    {
        let mut local = config;
        local.api_key.clear();
        local.base_url = None;
        local.model = embedding::LOCAL_MODEL_ID.to_owned();
        local.dimensions = embedding::LOCAL_DIMENSIONS;
        local.min_score = local.min_score.clamp(0.0, 1.0);
        local.max_results = local.max_results.clamp(1, 10);
        return Ok(Some(local));
    }
    let mut config = config;
    if config.api_key.trim().is_empty() {
        let can_use_keyless_local = config
            .provider
            .trim()
            .eq_ignore_ascii_case("openai-compatible")
            && config.base_url.as_deref().is_some_and(is_local_ai_base_url);
        match read_embedding_api_key(&config.provider, config.base_url.as_deref()) {
            Ok(Some(api_key)) if !api_key.trim().is_empty() => config.api_key = api_key,
            Ok(_) => {}
            Err(_) if can_use_keyless_local => {}
            Err(error) => return Err(error),
        }
    }
    config.max_results = config.max_results.clamp(1, 10);
    config.min_score = config.min_score.clamp(0.0, 1.0);
    Ok(Some(config))
}

pub(crate) fn embedding_storage_model(config: &ai::EmbeddingRequestConfig) -> String {
    embedding::profile_for_config(config).profile_id()
}

pub(crate) fn embedding_storage_version(config: &ai::EmbeddingRequestConfig) -> String {
    embedding::profile_for_config(config).knowledge_text_version
}

pub(crate) fn embedding_display_model(config: &ai::EmbeddingRequestConfig) -> String {
    embedding::profile_for_config(config).model
}

pub(crate) fn can_use_ai_without_api_key(config: &ai::AiRequestConfig) -> bool {
    config
        .provider
        .trim()
        .eq_ignore_ascii_case("openai-compatible")
        && config.base_url.as_deref().is_some_and(is_local_ai_base_url)
}

fn is_local_ai_base_url(base_url: &str) -> bool {
    let normalized = base_url.trim().to_ascii_lowercase();
    let Some(host_with_port) = normalized
        .strip_prefix("http://")
        .or_else(|| normalized.strip_prefix("https://"))
        .and_then(|rest| rest.split(['/', '?', '#']).next())
    else {
        return false;
    };
    if host_with_port.is_empty() || host_with_port.contains('@') {
        return false;
    }

    let host = if let Some(rest) = host_with_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host_with_port.split(':').next().unwrap_or("")
    };

    matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0" | "::1")
}

fn load_saved_ai_request_config(
    app_handle: &tauri::AppHandle,
) -> Result<Option<ai::AiRequestConfig>, String> {
    let settings_path = app_settings_path(app_handle)?;
    if !settings_path.exists() {
        return Ok(None);
    }

    let content =
        fs::read_to_string(settings_path).map_err(|error| format!("应用设置读取失败：{error}"))?;
    let settings = serde_json::from_str::<serde_json::Value>(&content)
        .map_err(|error| format!("应用设置解析失败：{error}"))?;
    Ok(ai_request_config_from_settings_value(&settings))
}

pub(crate) fn load_saved_embedding_request_config(
    app_handle: &tauri::AppHandle,
) -> Result<Option<ai::EmbeddingRequestConfig>, String> {
    let settings_path = app_settings_path(app_handle)?;
    if !settings_path.exists() {
        return Ok(None);
    }
    let content =
        fs::read_to_string(settings_path).map_err(|error| format!("应用设置读取失败：{error}"))?;
    let settings = serde_json::from_str::<serde_json::Value>(&content)
        .map_err(|error| format!("应用设置解析失败：{error}"))?;
    Ok(embedding_request_config_from_settings_value(&settings))
}

fn merge_ai_request_config(
    config: Option<ai::AiRequestConfig>,
    saved_config: Option<&ai::AiRequestConfig>,
) -> Result<ai::AiRequestConfig, String> {
    let Some(mut config) = config.or_else(|| saved_config.cloned()) else {
        return Err("请先在设置中配置 AI 服务".to_owned());
    };
    if config.provider.trim().eq_ignore_ascii_case("none") {
        return Ok(config);
    }

    if let Some(saved_config) = saved_config {
        if config.provider.trim().is_empty() {
            config.provider = saved_config.provider.clone();
        }
        if config.base_url.as_deref().unwrap_or("").trim().is_empty() {
            config.base_url = saved_config.base_url.clone();
        }
        if config.model.trim().is_empty() {
            config.model = saved_config.model.clone();
        }
    }

    Ok(config)
}

/// 理解卡任务被领走时才调用。启动和同步都不走这里，所以不会在启动时读钥匙串。
pub(crate) fn load_card_ai_config(
    app_handle: &tauri::AppHandle,
) -> Result<ai::AiRequestConfig, String> {
    let saved = load_saved_ai_request_config(app_handle)?;
    let mut config = merge_ai_request_config(None, saved.as_ref())?;
    if config.provider.trim().is_empty() || config.provider.trim().eq_ignore_ascii_case("none") {
        return Err("请先在设置中配置 AI 服务".to_owned());
    }
    if config.model.trim().is_empty() {
        return Err("请先在设置中配置模型".to_owned());
    }
    if config.api_key.trim().is_empty() && !can_use_ai_without_api_key(&config) {
        match read_ai_api_key_for_provider(&config.provider)? {
            Some(api_key) if !api_key.trim().is_empty() => config.api_key = api_key,
            _ => return Err("还没有保存 AI 密钥".to_owned()),
        }
    }
    Ok(config)
}

fn ai_request_config_from_settings_value(
    settings: &serde_json::Value,
) -> Option<ai::AiRequestConfig> {
    let ai_settings = settings.get("ai")?.as_object()?;
    Some(ai::AiRequestConfig {
        provider: json_string_field(ai_settings, "provider").unwrap_or_else(|| "none".to_owned()),
        api_key: String::new(),
        base_url: json_string_field(ai_settings, "baseUrl")
            .filter(|value| !value.trim().is_empty()),
        model: json_string_field(ai_settings, "model").unwrap_or_default(),
    })
}

fn embedding_request_config_from_settings_value(
    settings: &serde_json::Value,
) -> Option<ai::EmbeddingRequestConfig> {
    let embedding = settings.get("embedding")?.as_object()?;
    let mut provider = json_string_field(embedding, "provider")
        .unwrap_or_else(|| embedding::LOCAL_PROVIDER_ID.to_owned());
    let legacy_disabled = provider.eq_ignore_ascii_case("none");
    if legacy_disabled {
        provider = embedding::LOCAL_PROVIDER_ID.to_owned();
    }
    let enabled = embedding
        .get("enabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
        && !legacy_disabled;
    let dimensions = embedding
        .get("dimensions")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or_else(|| {
            if provider.eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID) {
                embedding::LOCAL_DIMENSIONS
            } else {
                1536
            }
        });
    let min_score = embedding
        .get("minScore")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.80) as f32;
    let max_results = embedding
        .get("maxResults")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(8);
    Some(ai::EmbeddingRequestConfig {
        enabled,
        provider,
        download_source: json_string_field(embedding, "downloadSource"),
        api_key: String::new(),
        base_url: json_string_field(embedding, "baseUrl").filter(|value| !value.trim().is_empty()),
        model: json_string_field(embedding, "model").unwrap_or_default(),
        dimensions,
        min_score,
        max_results,
    })
}

fn json_string_field(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<String> {
    object
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .map(str::to_owned)
}

#[cfg(test)]
mod tests;
