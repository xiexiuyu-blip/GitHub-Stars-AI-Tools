use super::*;
use crate::commands::{ai_config::fill_secret, credentials};
use serde_json::{json, Value};

fn configured(provider: &str, base: &str, model: &str) -> AiRequestConfig {
    AiRequestConfig {
        provider: provider.into(),
        api_key: "fixture-model".into(),
        base_url: Some(base.into()),
        model: model.into(),
    }
}

#[test]
fn strict_model_matrix_uses_actual_builders_and_exact_loopback_payloads() {
    let rows: Vec<Value> =
        serde_json::from_str(include_str!("../../../../src/test/model-presets.json")).unwrap();
    let mut count = 0;
    for row in rows {
        let anthropic = row["provider"] == "anthropic";
        for model in ["modelSuggestions", "manual"]
            .into_iter()
            .flat_map(|k| row[k].as_array().unwrap())
        {
            let base = row["baseUrl"].as_str().unwrap();
            let cfg = configured(
                row["provider"].as_str().unwrap(),
                &format!("{base}/"),
                model.as_str().unwrap(),
            );
            let path = if anthropic {
                "messages"
            } else {
                "chat/completions"
            };
            for (limit, stream, card) in [
                (32, false, false),
                (4096, false, false),
                (8192, false, true),
                (4096, false, true),
                (2048, false, true),
                (16384, false, true),
                (0, false, false),
                (0, true, false),
            ] {
                let cap = if limit == 0 && anthropic {
                    Some(1600)
                } else if limit == 0 {
                    None
                } else {
                    Some(limit)
                };
                let req = if card {
                    parameters::chat_request(
                        &cfg,
                        AI_SYSTEM_PROMPT,
                        "question",
                        cap,
                        stream,
                        anthropic,
                    )
                } else if anthropic {
                    build_anthropic_message_request(&cfg, "question", cap.unwrap() as u16, stream)
                } else {
                    build_openai_chat_request_with(&cfg, "question", stream, cap)
                };
                let mut expected = json!({"messages":[{"role":"user","content":"question"}],"model":model,"stream":stream});
                if anthropic {
                    expected["system"] = json!(AI_SYSTEM_PROMPT);
                } else {
                    expected["messages"] = json!([{"role":"system","content":AI_SYSTEM_PROMPT},{"role":"user","content":"question"}]);
                }
                if row["temperature"] == true {
                    expected["temperature"] = json!(0.2);
                }
                if let Some(n) = cap {
                    expected[row["limit"].as_str().unwrap()] = json!(n);
                }
                assert_eq!(req.endpoint, format!("{base}/{path}"));
                assert_eq!(serde_json::from_str::<Value>(&req.body).unwrap(), expected);
                if limit == 8192 || limit == 32 || stream {
                    // 只替换传输目标，保持原路径、请求头和完整序列化字节。
                    let (target, receiver) = spawn_http_server("200 OK", "{}");
                    let path = url::Url::parse(&req.endpoint).unwrap().path().to_string();
                    execute_json_post(
                        &format!("{}{path}", target.trim_end_matches("/test")),
                        &req.headers,
                        &req.body,
                    )
                    .unwrap();
                    let received = receiver.join().unwrap();
                    assert!(received.starts_with(&format!("POST {path} ")));
                    let lower = received.to_ascii_lowercase();
                    if anthropic {
                        assert!(
                            lower.contains("anthropic-version: 2023-06-01")
                                && lower.contains("x-api-key: fixture-model")
                        );
                    } else {
                        assert!(lower.contains("authorization: bearer fixture-model"));
                    }
                    assert_eq!(request_json_body(&received), expected);
                }
                count += 1;
            }
        }
    }
    assert_eq!(count, 25 * 8);
}

#[test]
fn exact_target_or_old_protocol_and_unsupported_field_never_downgrades() {
    let mut config = configured("openai", "", "gpt-6-luna");
    for (base, exact) in [
        ("", true),
        ("https://api.openai.com:443/v1/", true),
        ("https://api.openai.com/v1/chat/completions", true),
        ("https://api.openai.com.evil.invalid/v1", false),
        ("https://api.openai.com:1443/v1", false),
        ("https://api.openai.com/custom", false),
        ("http://api.openai.com/v1", false),
    ] {
        config.base_url = Some(base.into());
        let req = build_openai_chat_request_with(&config, "x", false, Some(32));
        assert_eq!(req.body.contains("max_completion_tokens"), exact);
        assert_eq!(req.body.contains("temperature"), !exact);
    }
    for (provider, model) in [
        ("openai-compatible", "gpt-6-luna"),
        ("openai", "gpt-6-luna-local"),
    ] {
        let custom = configured(provider, DEFAULT_OPENAI_BASE_URL, model);
        let req = build_openai_chat_request_with(&custom, "x", false, Some(32));
        assert!(req.body.contains("max_tokens") && req.body.contains("temperature"));
    }
    for msg in [
        "max_tokens is not supported, use max_completion_tokens for the limit",
        "unknown parameter max_tokens, maximum context",
        "不支持 max_tokens 最大上限",
    ] {
        let err = card_chat::classify_http_failure(400, msg, None);
        assert!(matches!(err.kind, card_chat::ChatErrorKind::Other));
        assert!(!err.message.contains(OUTPUT_LIMIT_REJECTED));
        assert!(!is_token_limit_error(Some(400), msg));
    }
}

#[test]
fn list_probe_rerank_and_card_are_bound_to_their_real_recipient() {
    let dir = crate::spend_guard::testing::Dir::new();
    dir.control(SPEND_BUDGET);
    let _scope = dir.use_in_this_thread();
    let a = "https://api.deepseek.com/v1";
    let b = "https://generativelanguage.googleapis.com/v1beta/openai";
    let stored =
        credentials::serialize(&configured("openai-compatible", a, "a"), "fixture-a").unwrap();
    let google =
        credentials::serialize(&configured("openai-compatible", b, "b"), "fixture-b").unwrap();
    for (base, record, expected) in [
        (a, &stored, "fixture-a"),
        (b, &stored, ""),
        (a, &google, ""),
        (b, &google, "fixture-b"),
        ("https://example.invalid/v1", &stored, ""),
    ] {
        let receiver = CountingServer::start(vec![
            Reply::Full("200 OK", r#"{"data":[{"id":"models/one"}]}"#),
            Reply::Full("200 OK", SPEND_REPLY),
        ]);
        let mut cfg = configured("openai-compatible", base, "fixture-model");
        cfg.api_key.clear();
        let path = url::Url::parse(base).unwrap().path().to_owned();
        let target = receiver.url.trim_end_matches("/test");
        for op in 0..4 {
            let mut request = cfg.clone();
            let ready = fill_secret(&mut request, |cfg| {
                Ok(credentials::resolve(
                    record,
                    &credential_scope(cfg).unwrap(),
                    None,
                ))
            });
            assert_eq!(ready.is_err(), expected.is_empty());
            if ready.is_err() {
                continue;
            }
            request.base_url = Some(format!("{target}{path}/"));
            match op {
                0 => assert_eq!(list_models(&request).unwrap()[0].id, "models/one"),
                1 => {
                    crate::spend_guard::probe(|| connection_probe(&request)).unwrap();
                }
                2 => {
                    complete_solve_rerank(&request, "fixture").unwrap();
                }
                _ => {
                    card_chat::chat_json(&request, "s", "u", 8192, &|| Ok(())).unwrap();
                }
            }
        }
        let requests = receiver.finish();
        assert_eq!(requests.len(), if expected.is_empty() { 0 } else { 4 });
        for (i, raw) in requests.iter().enumerate() {
            assert!(raw
                .to_ascii_lowercase()
                .contains(&format!("authorization: bearer {expected}")));
            if i == 0 {
                assert!(raw.starts_with(&format!("GET {path}/models ")));
            } else {
                assert!(raw.starts_with(&format!("POST {path}/chat/completions ")));
                assert_eq!(request_json_body(raw)["max_tokens"], [0, 32, 4096, 8192][i]);
            }
        }
    }
    let mut local = configured("openai-compatible", "http://127.0.0.1:11434/v1", "qwen3");
    local.api_key.clear();
    fill_secret(&mut local, |_| panic!("本机免密不借云密钥")).unwrap();
}

#[test]
fn only_reasoning_is_not_a_successful_probe_and_never_resends() {
    let server = CountingServer::start(vec![Reply::Full(
        "200 OK",
        r#"{"choices":[{"message":{"reasoning_content":"thinking","content":""}}],"usage":{"prompt_tokens":10,"completion_tokens":32}}"#,
    )]);
    let config = loopback_config(server.url.clone());
    assert!(crate::spend_guard::probe(|| connection_probe(&config)).is_err());
    assert_eq!(server.finish().len(), 1);
}
