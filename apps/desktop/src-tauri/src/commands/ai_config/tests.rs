use super::*;

#[test]
fn ai_request_config_can_be_loaded_from_saved_settings_snapshot() {
    let settings = serde_json::json!({
        "ai": {
            "provider": "openai-compatible",
            "baseUrl": "https://ai.example.com/v1",
            "apiKey": "",
            "model": "custom-chat-model",
            "enableAutoSummary": true
        }
    });

    let config =
        ai_request_config_from_settings_value(&settings).expect("保存设置中应能恢复 AI 请求配置");

    assert_eq!(config.provider, "openai-compatible");
    assert_eq!(
        config.base_url.as_deref(),
        Some("https://ai.example.com/v1")
    );
    assert_eq!(config.api_key, "");
    assert_eq!(config.model, "custom-chat-model");
}

#[test]
fn ai_request_config_merges_missing_fields_from_saved_settings() {
    let saved_config = ai::AiRequestConfig {
        provider: "anthropic".to_owned(),
        api_key: String::new(),
        base_url: Some("https://api.anthropic.com/v1".to_owned()),
        model: "claude-sonnet-4-5".to_owned(),
    };
    let request_config = ai::AiRequestConfig {
        provider: "anthropic".to_owned(),
        api_key: String::new(),
        base_url: None,
        model: String::new(),
    };

    let merged = merge_ai_request_config(Some(request_config), Some(&saved_config))
        .expect("缺省字段应从保存设置补齐");

    assert_eq!(merged.provider, "anthropic");
    assert_eq!(
        merged.base_url.as_deref(),
        Some("https://api.anthropic.com/v1")
    );
    assert_eq!(merged.model, "claude-sonnet-4-5");
}
