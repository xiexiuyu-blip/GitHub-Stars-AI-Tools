use super::*;

#[test]
fn external_url_validation_allows_only_http_and_https() {
    assert_eq!(
        normalize_external_url(" https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools ")
            .expect("https 链接应允许"),
        "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools"
    );
    assert_eq!(
        normalize_external_url("http://example.com/readme").expect("http 链接应允许"),
        "http://example.com/readme"
    );
    assert!(normalize_external_url("javascript:alert(1)").is_err());
    assert!(normalize_external_url("file:///etc/passwd").is_err());
    assert!(normalize_external_url("https://example.com/\nnext").is_err());
}

#[test]
fn app_settings_sanitization_removes_ai_api_key() {
    let settings = serde_json::json!({
        "theme": { "mode": "dark" },
        "ai": {
            "provider": "openai",
            "baseUrl": "https://api.openai.com/v1",
            "apiKey": "fixture-settings-key",
            "model": "gpt-4o-mini"
        }
    });

    let sanitized = sanitize_app_settings_value(settings);

    assert_eq!(sanitized["ai"]["apiKey"], "");
    assert_eq!(sanitized["ai"]["provider"], "openai");
    assert_eq!(sanitized["theme"]["mode"], "dark");
}
