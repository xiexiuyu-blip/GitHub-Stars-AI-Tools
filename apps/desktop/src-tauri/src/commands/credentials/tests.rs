use super::*;

#[test]
fn embedding_api_key_scope_is_bound_to_provider_and_endpoint() {
    let openai_scope = embedding_api_key_scope("openai", Some("https://api.openai.com/v1/"))
        .expect("OpenAI 凭据作用域应有效");
    assert_eq!(
        openai_scope,
        embedding_api_key_scope(" OPENAI ", Some("https://api.openai.com/v1"))
            .expect("末尾斜杠不应改变凭据作用域")
    );
    assert_eq!(
        openai_scope,
        embedding_api_key_scope("openai", None)
            .expect("OpenAI 默认地址应与显式官方地址使用同一作用域")
    );
    assert_ne!(
        openai_scope,
        embedding_api_key_scope(
            "openai-compatible",
            Some("https://embedding.example.com/v1")
        )
        .expect("兼容接口凭据作用域应有效")
    );
}

#[test]
fn provider_keys_keep_the_persisted_account_names_without_opening_a_keychain() {
    assert_eq!(
        AI_KEY_PROVIDERS,
        ["openai", "openai-compatible", "anthropic"]
    );
    for provider in AI_KEY_PROVIDERS {
        let input = format!(" {} ", provider.to_ascii_uppercase());
        let slot = ai_api_key_account(&input).unwrap();
        assert_eq!(slot.split_once(':'), Some(("ai-api-key", *provider)));
    }
    assert_eq!(
        embedding_keychain_account().split_once(':'),
        Some(("embedding-api-key", "openai-compatible"))
    );
    assert_eq!(
        ai_api_key_account("unknown").unwrap_err(),
        "AI Key 只能保存到 OpenAI、OpenAI 兼容接口或 Anthropic 配置。"
    );
}

#[test]
fn embedding_api_key_requires_matching_serialized_scope() {
    let credential = StoredEmbeddingApiCredential {
        scope: "openai\nhttps://api.openai.com/v1".to_owned(),
        api_key: "fixture-embedding-key".to_owned(),
    };
    let serialized = serde_json::to_string(&credential).expect("凭据测试数据应可序列化");

    assert_eq!(
        embedding_api_key_from_serialized(&serialized, "openai\nhttps://api.openai.com/v1")
            .as_deref(),
        Some("fixture-embedding-key")
    );
    assert!(embedding_api_key_from_serialized(
        &serialized,
        "openai-compatible\nhttps://embedding.example.com/v1"
    )
    .is_none());
    assert!(embedding_api_key_from_serialized(
        "legacy-unscoped-secret",
        "openai\nhttps://api.openai.com/v1"
    )
    .is_none());
}
