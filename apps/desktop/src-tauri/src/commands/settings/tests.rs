use super::*;
use crate::local_api::control_file;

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

#[test]
fn atomic_replacement_retains_unknown_settings_and_serializes_nested_updates() {
    use serde_json::{json, Value};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(APP_SETTINGS_FILE);
    let read = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
    let legacy = r#"{"later":[1,2],"ai":{"unknown":"kept"},"embedding":{"enabled":false}}"#;
    let original: Value = serde_json::from_str(legacy).unwrap();
    // Windows 管理员进程新建普通文件时所有者可能是管理员组。按应用实际方式创建用户私有文件。
    #[cfg(windows)]
    control_file::write(&path, &original).unwrap();
    #[cfg(not(windows))]
    fs::write(&path, legacy).unwrap();
    assert_eq!(control_file::read(&path).unwrap(), original);
    assert_eq!(read(), original);
    std::thread::scope(|s| {
        for i in 0..16 {
            let path = &path;
            s.spawn(move || {
                let f = format!("field{i}");
                file::save(
                    path,
                    json!({"ai":{f:i,"apiKey":"fixture-settings-key"},"embedding":{"apiKey":"fixture-settings-key"}}),
                )
                .unwrap();
            });
        }
        for _ in 0..100 {
            assert_eq!(read()["later"], json!([1, 2]));
        }
    });
    let settings = read();
    for i in 0..16 {
        assert_eq!(settings["ai"][format!("field{i}")], i)
    }
    assert_eq!(settings["ai"]["unknown"], "kept");
    assert_eq!(settings["embedding"]["enabled"], false);
    assert_eq!(settings["embedding"]["apiKey"], "");
    assert_eq!(settings["ai"]["apiKey"], "");
    for patch in [Value::Null, json!({"bad":"a".repeat(1024*1024)})] {
        assert_eq!(
            file::save(&path, patch).unwrap_err(),
            "设置未保存，仍使用之前的配置。"
        );
        assert_eq!(read(), settings);
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    fs::write(&path, "{").unwrap();
    assert!(file::save(&path, json!({"theme":{}})).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "{");
    file::remove(&path).unwrap();
    assert!(!path.exists());
}

#[test]
fn settings_refuse_multiple_links_and_allow_retry_after_unlink() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(APP_SETTINGS_FILE);
    let alias = dir.path().join("alias.json");
    let original = json!({"ai":{"unknown":"kept"}});
    control_file::write(&path, &original).unwrap();
    let before = fs::read(&path).unwrap();
    fs::hard_link(&path, &alias).unwrap();
    let patch = json!({"ai":{"model":"fixture-model","apiKey":"fixture-settings-key"}});
    assert_eq!(
        file::save(&path, patch.clone()).unwrap_err(),
        "设置未保存，仍使用之前的配置。"
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read(&alias).unwrap(), before);
    fs::remove_file(alias).unwrap();
    file::save(&path, patch).unwrap();
    let settings = control_file::read(&path).unwrap();
    assert_eq!(settings["ai"]["unknown"], "kept");
    assert_eq!(settings["ai"]["model"], "fixture-model");
    assert_eq!(settings["ai"]["apiKey"], "");
}
