use super::*;
use serde_json::json;

#[test]
fn same_slot_is_not_consent_to_another_recipient_after_save_or_restart() {
    let a = "https://api.deepseek.com/v1";
    let b = "https://generativelanguage.googleapis.com/v1beta/openai";
    let address = |url: &str| json!({"provider":"openai-compatible", "baseUrl": url});
    let cfg = |url: &str| parse(&address(url).to_string()).unwrap();
    for (source, other) in [(a, b), (b, a)] {
        let original = original_scope(&json!({"ai":address(source)})).unwrap();
        let record = serialize(&cfg(source), "synthetic").unwrap();
        for changed in [
            other,
            "https://api.deepseek.com:8443/v1",
            "https://example.org/v1",
            "https://api.deepseek.com/v2",
            "http://localhost:11434/v1",
        ] {
            let restarted = original_scope(&json!({(LEGACY):original, "ai":address(changed)}));
            let scope = ai::credential_scope(&cfg(changed)).unwrap();
            assert_eq!(restarted.as_deref(), Some(original.as_str()));
            for raw in ["synthetic", record.as_str()] {
                assert!(resolve(raw, &scope, restarted.as_deref()).is_none());
                assert_eq!(
                    resolve(
                        raw,
                        &ai::credential_scope(&cfg(&format!("{source}/"))).unwrap(),
                        restarted.as_deref()
                    )
                    .as_deref(),
                    Some("synthetic")
                );
            }
        }
        assert!(resolve("synthetic", &original, None).is_none());
        assert!(resolve("fsl-ai-v1:broken", &original, Some(&original)).is_none());
        assert_eq!(
            original_scope(&json!({(LEGACY):null, "ai":address(source)})),
            None
        );
    }
}

#[test]
fn rc2_unreadable_then_valid_settings_keep_original_endpoint() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefs.json");
    std::fs::create_dir(&path).unwrap();
    observe_settings(&path);
    assert_eq!(legacy_scope(), None);
    std::fs::remove_dir(&path).unwrap();
    let stored =
        json!({"ai":{"provider":"openai-compatible","baseUrl":"https://api.deepseek.com/v1"}});
    crate::local_api::control_file::write(&path, &stored).unwrap();
    observe_settings(&path);
    assert_eq!(
        legacy_scope(),
        Some(original_scope(&stored).unwrap().as_str())
    );
}
