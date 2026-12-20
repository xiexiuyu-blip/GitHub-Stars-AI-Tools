use crate::*;
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    #[test]
    fn sync_commit_preserves_progress_and_identifies_the_account_even_without_new_stars() {
        let mut event = TaskProgressEvent::succeeded("sync-stars", "sync", 4, 4, "完成");
        assert!(serde_json::to_value(&event)
            .unwrap()
            .get("syncCommit")
            .is_none());
        event.sync_commit = Some(StarSyncCommit {
            request_id: 7,
            account_id: "42".to_owned(),
            created_count: 0,
        });
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["taskId"], "sync-stars");
        assert_eq!(value["status"], "succeeded");
        assert_eq!(
            value["syncCommit"],
            serde_json::json!({
                "requestId": 7, "accountId": "42", "createdCount": 0
            })
        );
    }

    #[test]
    fn sync_scenario_event_and_command_fallback_use_the_desktop_contract() {
        let commit = StarSyncCommit {
            request_id: 8,
            account_id: "42".to_owned(),
            created_count: 1,
        };
        assert_eq!(SYNC_SCENARIOS_CHANGED_EVENT, "sync-scenarios-changed");
        assert_eq!(
            serde_json::to_value(&commit).unwrap(),
            serde_json::json!({"requestId": 8, "accountId": "42", "createdCount": 1})
        );
        for changed in [false, true] {
            let result = StarSyncSummary {
                account_id: commit.account_id.clone(),
                account_login: "fixture".to_owned(),
                scenarios_changed: changed,
                active_count: 5,
                created_count: commit.created_count,
                updated_count: 4,
                removed_count: 0,
                scanned_count: 5,
            };
            let value = serde_json::to_value(result).unwrap();
            assert_eq!(value["accountId"], "42");
            assert_eq!(value["scenariosChanged"], changed);
        }
    }

    #[test]
    fn the_sync_message_does_not_claim_how_many_were_updated() {
        // `updated_count` 是已有收藏的全部个数，不是信息变了的个数：这一句里不能出现「更新」
        let message = sync_complete_message(497, 14, 2);
        assert_eq!(
            message,
            "同步完成：你现在共收藏 497 个，新增 14 个，有 2 个是你在 GitHub 上取消收藏的（已从资料库隐藏）。"
        );
        assert!(!message.contains("更新"), "{message}");
    }

    #[test]
    fn the_batch_stops_after_five_failures_before_anything_has_worked() {
        // 还没成功过：连内容问题也按 5 个算——配置错了（比如模型名写错、网关回 400）不能把几百个仓库一个个试完
        let mut breaker = BatchBreaker::default();
        let own = "OpenAI 接口请求失败（HTTP 400）：Content Exists Risk";
        for _ in 0..4 {
            assert_eq!(breaker.failed(own, false), None);
        }
        assert_eq!(breaker.failed(own, false), Some(BATCH_STOP_AFTER_FAILURES));
    }

    #[test]
    fn once_a_repository_worked_its_own_problems_need_twenty_in_a_row() {
        let mut breaker = BatchBreaker::default();
        let own = "OpenAI 接口请求失败（HTTP 400）：Content Exists Risk";
        for _ in 0..19 {
            assert_eq!(breaker.failed(own, true), None);
        }
        assert_eq!(
            breaker.failed(own, true),
            Some(BATCH_STOP_AFTER_OWN_FAILURES)
        );
        // 成功一次就全部清零
        let mut breaker = BatchBreaker::default();
        for _ in 0..19 {
            assert_eq!(breaker.failed(own, true), None);
        }
        breaker.succeeded();
        for _ in 0..19 {
            assert_eq!(breaker.failed(own, true), None);
        }
    }

    #[test]
    fn engine_failures_still_stop_the_batch_after_a_success() {
        // 成功过之后密钥被撤销 / 额度没了 / 断网：连着 5 个就停
        let mut breaker = BatchBreaker::default();
        let engine = "OpenAI 接口请求失败（HTTP 401）：API Key 无效或权限不足";
        for _ in 0..4 {
            assert_eq!(breaker.failed(engine, true), None);
        }
        assert_eq!(
            breaker.failed(engine, true),
            Some(BATCH_STOP_AFTER_FAILURES)
        );
        // 夹着零星的内容问题不影响计数，也不会把引擎故障的计数清零
        let mut breaker = BatchBreaker::default();
        let own = "OpenAI 接口请求失败（HTTP 400）：Content Exists Risk";
        for _ in 0..4 {
            assert_eq!(breaker.failed(engine, true), None);
            assert_eq!(breaker.failed(own, true), None);
        }
        assert_eq!(
            breaker.failed(engine, true),
            Some(BATCH_STOP_AFTER_FAILURES)
        );
    }

    #[test]
    fn full_scan_commands_are_allowed_by_main_capability() {
        let permissions = include_str!("../permissions/gsat-commands.toml");

        assert!(permissions.contains("\"start_full_scan\""));
        assert!(permissions.contains("\"stop_full_scan\""));
    }

    #[test]
    fn recommendation_readme_commands_are_allowed_by_main_capability() {
        let permissions = include_str!("../permissions/gsat-commands.toml");

        assert!(permissions.contains("\"fetch_github_recommendation_readme\""));
        assert!(permissions.contains("\"translate_github_recommendation_readme\""));
    }

    #[test]
    fn ranking_commands_are_allowed_by_main_capability() {
        let permissions = include_str!("../permissions/gsat-commands.toml");

        assert!(permissions.contains("\"list_github_rankings\""));
        assert!(permissions.contains("\"list_personal_rankings\""));
        assert!(permissions.contains("\"fetch_github_ranking_readme\""));
        assert!(permissions.contains("\"star_github_ranking_repository\""));
    }

    #[test]
    fn embedding_commands_are_allowed_by_main_capability() {
        let permissions = include_str!("../permissions/gsat-commands.toml");

        for command in [
            "has_embedding_api_key",
            "save_embedding_api_key",
            "clear_embedding_api_key",
            "test_embedding_connection",
            "get_embedding_runtime_status",
            "enable_local_embedding",
            "disable_embedding_runtime",
            "retry_embedding_setup",
            "delete_local_embedding_model",
            "rebuild_vector_index",
            "get_vector_index_status",
        ] {
            assert!(permissions.contains(&format!("\"{command}\"")));
        }
    }

    #[test]
    fn reference_pack_v2_commands_are_allowed_by_main_capability() {
        let permissions = include_str!("../permissions/gsat-commands.toml");
        assert!(permissions.contains("\"open_data_directory\""));
        assert!(permissions.contains("\"build_reference_pack_v2\""));
        assert!(permissions.contains("\"copy_item_for_codex\""));
        let manifest = include_str!("../gen/schemas/acl-manifests.json");
        assert!(manifest.contains("\"open_data_directory\""));
        assert!(permissions.contains("\"mcp_setup_status\""));
        assert!(manifest.contains("\"mcp_setup_status\""));
        for name in [
            "preview_local_capture",
            "save_local_capture",
            "list_local_captures",
            "archive_local_capture",
            "star_local_repository",
        ] {
            let quoted = format!("\"{name}\"");
            assert!(permissions.contains(&quoted) && manifest.contains(&quoted));
        }
        assert!(manifest.contains("\"build_reference_pack_v2\""));
        assert!(manifest.contains("\"copy_item_for_codex\""));
    }

    #[test]
    fn solve_rerank_v2_command_is_allowed_by_main_capability() {
        let permissions = include_str!("../permissions/gsat-commands.toml");
        assert!(permissions.contains("\"solve_rerank_v2\""));
        let manifest = include_str!("../gen/schemas/acl-manifests.json");
        assert!(manifest.contains("\"solve_rerank_v2\""));
    }

    #[test]
    fn capture_source_commands_are_allowed_by_main_capability() {
        for command in ["star_inbox_repository", "reconcile_inbox_repository"] {
            assert!(include_str!("../permissions/gsat-commands.toml")
                .contains(&format!("\"{command}\"")));
        }
        let permissions = include_str!("../permissions/gsat-commands.toml");
        let manifest = include_str!("../gen/schemas/acl-manifests.json");
        for command in [
            "save_capture_source",
            "get_capture_source",
            "save_capture_source_body",
            "collect_capture_candidates",
        ] {
            assert!(permissions.contains(&format!("\"{command}\"")), "{command}");
            assert!(manifest.contains(&format!("\"{command}\"")), "{command}");
        }
    }

    #[test]
    fn local_api_search_token_commands_are_allowed_by_main_capability() {
        let permissions = include_str!("../permissions/gsat-commands.toml");
        let manifest = include_str!("../gen/schemas/acl-manifests.json");
        for command in [
            "get_local_api_search_token",
            "rotate_local_api_search_token",
        ] {
            assert!(permissions.contains(&format!("\"{command}\"")), "{command}");
            assert!(manifest.contains(&format!("\"{command}\"")), "{command}");
        }
    }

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
    fn embedding_api_key_requires_matching_serialized_scope() {
        let credential = StoredEmbeddingApiCredential {
            scope: "openai\nhttps://api.openai.com/v1".to_owned(),
            api_key: "fixture-secret".to_owned(),
        };
        let serialized = serde_json::to_string(&credential).expect("凭据测试数据应可序列化");

        assert_eq!(
            embedding_api_key_from_serialized(&serialized, "openai\nhttps://api.openai.com/v1")
                .as_deref(),
            Some("fixture-secret")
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

    #[test]
    fn partial_or_unreadable_vector_index_requires_restore() {
        assert!(!vector_index_needs_restore(
            false,
            Some(12),
            12,
            Some("current"),
            "current"
        ));
        assert!(vector_index_needs_restore(
            false,
            Some(3),
            12,
            Some("current"),
            "current"
        ));
        assert!(vector_index_needs_restore(
            false,
            Some(12),
            12,
            Some("stale"),
            "current"
        ));
        assert!(vector_index_needs_restore(
            false,
            Some(12),
            12,
            None,
            "current"
        ));
        assert!(vector_index_needs_restore(
            true,
            Some(12),
            12,
            Some("current"),
            "current"
        ));
    }

    #[test]
    fn embedding_runtime_only_reports_complete_snapshot_as_ready() {
        assert!(embedding_snapshot_is_ready(
            12,
            12,
            12,
            Some("current"),
            "current"
        ));
        assert!(!embedding_snapshot_is_ready(
            12,
            11,
            11,
            Some("partial"),
            "partial"
        ));
        assert!(!embedding_snapshot_is_ready(
            12,
            12,
            12,
            Some("stale"),
            "current"
        ));
    }

    #[test]
    fn ai_search_uses_broad_vector_candidates_before_strict_fallback() {
        let broad_local = vector_candidate_min_score(true, 0.72, true);
        let strict_local = vector_candidate_min_score(true, 0.72, false);
        let broad_remote = vector_candidate_min_score(false, 0.72, true);
        let strict_remote = vector_candidate_min_score(false, 0.72, false);

        assert!((broad_local - 0.70).abs() < f32::EPSILON);
        assert!((strict_local - 0.916).abs() < f32::EPSILON);
        assert_eq!(broad_remote, 0.0);
        assert_eq!(strict_remote, 0.72);
    }

    #[test]
    fn ai_selected_repositories_drive_visible_result_order() {
        let mut response = storage::AiSearchResponseData {
            query: "测试".to_owned(),
            mode: "hybrid".to_owned(),
            results: vec![
                test_search_result("owner/first", true),
                test_search_result("owner/second", false),
                test_search_result("owner/noise", true),
            ],
            total_count: 3,
            context_queries_used: Vec::new(),
            context_applied: false,
            ai_enhanced: true,
            ai_query: Some("expanded query".to_owned()),
            ai_rationale_zh: None,
            ai_error: None,
            answer_zh: None,
            retrieval_mode: "vector+keyword".to_owned(),
            vector_applied: true,
            vector_error: None,
        };

        retain_ai_selected_search_results(
            &mut response,
            &["OWNER/SECOND".to_owned(), "owner/first".to_owned()],
        );

        assert_eq!(response.total_count, 2);
        assert_eq!(
            response
                .results
                .iter()
                .map(|result| result.repository.full_name.as_str())
                .collect::<Vec<_>>(),
            vec!["owner/second", "owner/first"]
        );
        assert!(response.vector_applied);
        assert_eq!(response.mode, "hybrid");
    }

    #[test]
    fn conversational_queries_do_not_trigger_repository_retrieval() {
        for query in [
            "你好",
            "您好！",
            " hello ",
            "Hi?",
            "谢谢",
            "你是谁",
            "在吗～",
        ] {
            let reply = conversational_query_reply(query).expect("问候语应直接返回对话答复");
            assert!(reply.contains("最多返回 10 个"));
        }
        assert!(conversational_query_reply("找一个 Rust 向量数据库").is_none());
    }

    #[test]
    fn short_technical_queries_keep_exact_semantics() {
        for query in ["AI", "ai", "RAG", "UI", "Go", "Grok", "OpenAI"] {
            assert!(storage::requires_exact_ascii_query_anchor(query));
        }
        for query in [
            "grok",
            "obscure",
            "AI agent",
            "向量",
            "C++",
            "verylongquery",
        ] {
            assert!(!storage::requires_exact_ascii_query_anchor(query));
        }
    }

    fn test_search_result(
        repository_full_name: &str,
        vector_match: bool,
    ) -> storage::AiSearchResultData {
        let (owner, name) = repository_full_name
            .split_once('/')
            .expect("测试仓库名应包含 owner/name");
        storage::AiSearchResultData {
            repository: storage::RepositoryListItem {
                id: repository_full_name.to_owned(),
                account_id: "account".to_owned(),
                owner: owner.to_owned(),
                name: name.to_owned(),
                full_name: repository_full_name.to_owned(),
                description: None,
                language: None,
                topics: Vec::new(),
                html_url: format!("https://github.com/{repository_full_name}"),
                stars_count: 0,
                forks_count: 0,
                starred_at: "2026-01-01T00:00:00Z".to_owned(),
                pushed_at: None,
                reading_status: "unread".to_owned(),
                has_readme: false,
                ai_summary: None,
                ai_keywords: Vec::new(),
                suggested_tags: Vec::new(),
                tag_ids: Vec::new(),
                tag_names: Vec::new(),
                ai_generated_at: None,
            },
            score: 0.0,
            explanation_zh: String::new(),
            reasons: vector_match
                .then(|| storage::SearchMatchReasonData {
                    label: "语义相似命中".to_owned(),
                    detail: String::new(),
                })
                .into_iter()
                .collect(),
            citations: Vec::new(),
            keywords: Vec::new(),
            ai_summary: None,
        }
    }

    fn sync_states(values: &[(&str, &str)]) -> HashMap<String, String> {
        values
            .iter()
            .map(|(id, status)| ((*id).to_owned(), (*status).to_owned()))
            .collect()
    }

    fn ids(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn stored_repositories(values: &[(&str, &str)]) -> Vec<storage::StoredRepository> {
        values
            .iter()
            .map(|(id, full_name)| storage::StoredRepository {
                id: (*id).to_owned(),
                full_name: (*full_name).to_owned(),
            })
            .collect()
    }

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

        let config = ai_request_config_from_settings_value(&settings)
            .expect("保存设置中应能恢复 AI 请求配置");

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
                "apiKey": "fixture-secret",
                "model": "gpt-4o-mini"
            }
        });

        let sanitized = sanitize_app_settings_value(settings);

        assert_eq!(sanitized["ai"]["apiKey"], "");
        assert_eq!(sanitized["ai"]["provider"], "openai");
        assert_eq!(sanitized["theme"]["mode"], "dark");
    }

    #[test]
    fn runtime_check_items_use_stable_status_values() {
        // 卡 37：夹具里的句子换成现在「运行检查」里用的大白话；断言一条没少
        let passed = runtime_check_passed("能正常读取，资料库里有 3 个收藏。".to_owned(), None);
        let failed = runtime_check_failed(
            "AI 服务没连上。".to_owned(),
            Some("原因：请求超时".to_owned()),
        );
        let skipped = runtime_check_skipped(
            "资料库里还没有收藏，这一项没法检查。".to_owned(),
            Some("先点顶栏的「同步」。".to_owned()),
        );
        let failed_with_action = runtime_check_failed_with_action(
            "GitHub 令牌不能用。".to_owned(),
            Some("原因：令牌无效或权限不足".to_owned()),
            "到「设置 → GitHub」重新生成一个令牌，粘贴进去再连接。",
        );
        let skipped_with_action = runtime_check_skipped_with_action(
            "AI 还没有设置，这一项没法检查。".to_owned(),
            Some("还没有选服务商。".to_owned()),
            "到「设置 → AI 设置」选一个服务商，填好密钥和模型名，再点「测试连接」。",
        );

        assert_eq!(passed.status, "passed");
        assert_eq!(passed.message, "能正常读取，资料库里有 3 个收藏。");
        assert_eq!(passed.detail, None);
        assert_eq!(passed.action, None);
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.detail.as_deref(), Some("原因：请求超时"));
        assert_eq!(failed.action, None);
        assert_eq!(skipped.status, "skipped");
        assert_eq!(skipped.detail.as_deref(), Some("先点顶栏的「同步」。"));
        assert_eq!(skipped.action, None);
        assert_eq!(failed_with_action.status, "failed");
        assert_eq!(
            failed_with_action.action.as_deref(),
            Some("到「设置 → GitHub」重新生成一个令牌，粘贴进去再连接。")
        );
        assert_eq!(skipped_with_action.status, "skipped");
        assert_eq!(
            skipped_with_action.action.as_deref(),
            Some("到「设置 → AI 设置」选一个服务商，填好密钥和模型名，再点「测试连接」。")
        );
    }

    // ───────────── 卡 37：「运行检查」每一项的大白话 ─────────────

    /// （状态，结论，原因，建议处理）：一项检查在界面上会读到的全部文字。
    fn item_text(item: &RuntimeReadinessCheckItem) -> (&str, &str, Option<&str>, Option<&str>) {
        (
            item.status.as_str(),
            item.message.as_str(),
            item.detail.as_deref(),
            item.action.as_deref(),
        )
    }

    /// 开发口吻和旧叫法：「运行检查」的任何一项都不该再出现。
    const READINESS_JARGON: [&str; 15] = [
        "Token",
        "Stars",
        "API",
        "README",
        "SQLite",
        "仓库",
        "真实请求",
        "真实查询",
        "真实写入",
        "自检",
        "引擎",
        "标签网络",
        "相似推荐",
        "GET /",
        "JSON",
    ];

    fn assert_plain_words(item: &RuntimeReadinessCheckItem) {
        let (_, message, detail, action) = item_text(item);
        for text in [Some(message), detail, action].into_iter().flatten() {
            for word in READINESS_JARGON {
                assert!(!text.contains(word), "还在说「{word}」：{text}");
            }
        }
    }

    #[test]
    fn readiness_storage_texts_are_plain() {
        let ready = readiness_storage_ready(497);
        assert_eq!(
            item_text(&ready),
            ("passed", "能正常读取，资料库里有 497 个收藏。", None, None)
        );
        let fix = "先到「设置 → 自动整理与备份」看看有没有可以恢复的备份。没有的话，到「设置 → 通用」点「清空本机数据」后重新打开应用（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。还是不行，请检查应用的数据文件夹能不能读写。";
        let unreadable = readiness_storage_unreadable("disk I/O error".to_owned());
        assert_eq!(
            item_text(&unreadable),
            (
                "failed",
                "资料库文件读不出来。",
                Some("原因：disk I/O error"),
                Some(fix)
            )
        );
        let unopenable = readiness_storage_unopenable("迁移失败".to_owned());
        assert_eq!(
            item_text(&unopenable),
            (
                "failed",
                "打不开资料库文件。",
                Some("原因：迁移失败"),
                Some(fix)
            )
        );
        for item in [&ready, &unreadable, &unopenable] {
            assert_plain_words(item);
        }
    }

    #[test]
    fn readiness_settings_texts_are_plain() {
        let ready = readiness_settings_ready(Path::new("/tmp/fox-settings"));
        assert_eq!(
            item_text(&ready),
            (
                "passed",
                "设置能正常保存。",
                Some("设置文件夹：/tmp/fox-settings"),
                None
            )
        );
        let no_path = readiness_settings_dir_unavailable(Some("找不到应用数据目录".to_owned()));
        assert_eq!(
            item_text(&no_path),
            (
                "failed",
                "找不到保存设置的文件夹。",
                Some("原因：找不到应用数据目录"),
                Some("请检查应用的数据文件夹有没有读写权限，再重新打开应用；还不行，到「设置 → 通用」点「清空本机数据」后重新打开（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。")
            )
        );
        let no_parent = readiness_settings_dir_unavailable(None);
        assert_eq!(
            item_text(&no_parent),
            (
                "failed",
                "找不到保存设置的文件夹。",
                Some("原因：没能确定设置文件夹的位置。"),
                Some("请检查 Mac 上应用的数据文件夹能不能写入，然后重新打开应用。")
            )
        );
        let not_created = readiness_settings_dir_not_created("Permission denied".to_owned());
        assert_eq!(
            item_text(&not_created),
            (
                "failed",
                "没能建好保存设置的文件夹。",
                Some("原因：Permission denied"),
                Some("请检查应用的数据文件夹有没有读写权限；如果里面有损坏的文件夹，手动删掉它再重新打开应用。")
            )
        );
        let not_saved = readiness_settings_not_saved("Read-only file system".to_owned());
        assert_eq!(
            item_text(&not_saved),
            (
                "failed",
                "设置没能保存。",
                Some("原因：Read-only file system"),
                Some("请给应用的数据文件夹开放读写权限，然后再点一次「开始检查」。")
            )
        );
        let leftover = readiness_settings_leftover("Permission denied".to_owned());
        assert_eq!(
            item_text(&leftover),
            (
                "failed",
                "设置能保存，但检查用的临时文件没能删掉。",
                Some("原因：Permission denied"),
                Some("请检查设置文件夹的权限，删掉里面残留的临时文件后再点一次「开始检查」。")
            )
        );
        for item in [&no_path, &no_parent, &not_created, &not_saved, &leftover] {
            assert_plain_words(item);
        }
    }

    #[test]
    fn the_settings_folder_check_really_writes_and_cleans_up() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("系统时间应晚于纪元")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fsl-readiness-settings-{}-{nanos}",
            std::process::id()
        ));
        // 文件夹还不存在：检查会把它建出来，写一个临时文件再删掉
        let ready = check_runtime_settings_dir(&dir);
        assert_eq!(ready.status, "passed", "{:?}", ready.detail);
        assert_eq!(ready.message, "设置能正常保存。");
        assert_eq!(
            ready.detail.as_deref(),
            Some(format!("设置文件夹：{}", dir.display()).as_str())
        );
        assert_eq!(
            fs::read_dir(&dir).expect("文件夹应已建好").count(),
            0,
            "检查用的临时文件不能留下"
        );
        // 设置文件夹的位置被一个普通文件占着：建不出来，说人话，不 panic
        let blocker = dir.join("被文件占着");
        fs::write(&blocker, b"x").expect("应能写入占位文件");
        let blocked = check_runtime_settings_dir(&blocker.join("设置"));
        assert_eq!(
            (blocked.status.as_str(), blocked.message.as_str()),
            ("failed", "没能建好保存设置的文件夹。")
        );
        assert!(
            blocked
                .detail
                .as_deref()
                .is_some_and(|detail| detail.starts_with("原因：")),
            "{:?}",
            blocked.detail
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn readiness_github_texts_are_plain() {
        let ready = readiness_github_ready("fox");
        assert_eq!(
            item_text(&ready),
            ("passed", "GitHub 连接正常，当前账号 @fox。", None, None)
        );
        let rejected = readiness_github_rejected("GitHub 返回 401：Bad credentials".to_owned());
        assert_eq!(
            item_text(&rejected),
            (
                "failed",
                "GitHub 令牌不能用。",
                Some("原因：GitHub 返回 401：Bad credentials"),
                Some("到「设置 → GitHub」重新生成一个令牌，粘贴进去再连接。")
            )
        );
        let missing = readiness_github_missing("请先连接 GitHub 账号".to_owned());
        assert_eq!(
            item_text(&missing),
            (
                "failed",
                "还没有连接 GitHub 账号。",
                Some("原因：请先连接 GitHub 账号"),
                Some("到「设置 → GitHub」粘贴令牌，连接 GitHub 账号。")
            )
        );
        let read = readiness_stars_ready(100);
        assert_eq!(
            item_text(&read),
            (
                "passed",
                "能读到你在 GitHub 上的收藏，这次试读了 100 个。",
                None,
                None
            )
        );
        let unreadable = readiness_stars_failed("请求超时".to_owned());
        assert_eq!(
            item_text(&unreadable),
            (
                "failed",
                "读不到你在 GitHub 上的收藏。",
                Some("原因：请求超时"),
                Some("请检查网络（或代理）是否正常。如果是 GitHub 限制了请求次数，过几分钟再点「开始检查」。")
            )
        );
        let skipped_token = readiness_stars_skipped_token();
        assert_eq!(
            item_text(&skipped_token),
            (
                "skipped",
                "GitHub 令牌不能用，这一项没法检查。",
                None,
                Some("先到「设置 → GitHub」换一个能用的令牌，再点「开始检查」。")
            )
        );
        let skipped_account = readiness_stars_skipped_account();
        assert_eq!(
            item_text(&skipped_account),
            (
                "skipped",
                "还没有连接 GitHub 账号，这一项没法检查。",
                None,
                Some("先到「设置 → GitHub」连接账号，再点「开始检查」。")
            )
        );
        for item in [
            &ready,
            &rejected,
            &missing,
            &read,
            &unreadable,
            &skipped_token,
            &skipped_account,
        ] {
            assert_plain_words(item);
        }
    }

    #[test]
    fn readiness_readme_texts_are_plain() {
        let skipped_storage = readiness_readme_skipped_storage();
        assert_eq!(
            item_text(&skipped_storage),
            (
                "skipped",
                "资料库文件有问题，这一项没法检查。",
                None,
                Some("先处理上面「资料库文件」的问题，再点「开始检查」。")
            )
        );
        let skipped_github = readiness_readme_skipped_github();
        assert_eq!(
            item_text(&skipped_github),
            (
                "skipped",
                "GitHub 还没有连接好，这一项没法检查。",
                None,
                Some("先到「设置 → GitHub」连接好账号，再点「开始检查」。")
            )
        );
        let unreadable = readiness_readme_library_unreadable("no such table".to_owned());
        assert_eq!(
            item_text(&unreadable),
            (
                "failed",
                "读不到资料库里的收藏。",
                Some("原因：no such table"),
                Some("点顶栏的「同步」重新同步一次；还不行，到「设置 → 通用」点「清空本机数据」后重新连接 GitHub（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。")
            )
        );
        let empty = readiness_readme_library_empty();
        assert_eq!(
            item_text(&empty),
            (
                "skipped",
                "资料库里还没有收藏，这一项没法检查。",
                None,
                Some("先点顶栏的「同步」，同步完再点「开始检查」。")
            )
        );
        let ready = readiness_readme_ready("fox/tool");
        assert_eq!(
            item_text(&ready),
            ("passed", "能下载项目说明，这次试了 fox/tool。", None, None)
        );
        let missing = readiness_readme_missing("fox/tool");
        assert_eq!(
            item_text(&missing),
            (
                "skipped",
                "试了 fox/tool，它没有项目说明，这一项没法确认。",
                None,
                Some("不影响使用；想再确认一次，可以先同步更多收藏，再点「开始检查」。")
            )
        );
        let failed = readiness_readme_failed("GitHub 返回 403".to_owned());
        assert_eq!(
            item_text(&failed),
            (
                "failed",
                "下载项目说明失败。",
                Some("原因：GitHub 返回 403"),
                Some("请检查网络、GitHub 令牌的权限，以及这个工具的项目说明能不能打开，然后再点「开始检查」。")
            )
        );
        for item in [
            &skipped_storage,
            &skipped_github,
            &unreadable,
            &empty,
            &ready,
            &missing,
            &failed,
        ] {
            assert_plain_words(item);
        }
    }

    #[test]
    fn readiness_ai_texts_are_plain() {
        let off = readiness_ai_off();
        assert_eq!(
            item_text(&off),
            (
                "skipped",
                "AI 还没有设置，这一项没法检查。",
                None,
                Some("到「设置 → AI 设置」选一个服务商，填好密钥和模型名，再点「测试连接」。")
            )
        );
        let ready = readiness_ai_ready("deepseek-chat");
        assert_eq!(
            item_text(&ready),
            (
                "passed",
                "AI 服务连接正常，用的模型是 deepseek-chat。",
                None,
                None
            )
        );
        let failed = readiness_ai_failed("请求超时".to_owned());
        assert_eq!(
            item_text(&failed),
            (
                "failed",
                "AI 服务没连上。",
                Some("原因：请求超时"),
                Some("请检查「设置 → AI 设置」里的服务商、模型名和密钥有没有填对，账户里还有没有余额，网络（或代理）是否正常，然后再点「开始检查」。")
            )
        );
        let unreadable = readiness_ai_config_unreadable("还没有保存密钥".to_owned());
        assert_eq!(
            item_text(&unreadable),
            (
                "failed",
                "没能读到 AI 设置。",
                Some("原因：还没有保存密钥"),
                Some("到「设置 → AI 设置」重新保存一次；如果用的是本机上的 AI 服务，请确认它的请求地址能打开。")
            )
        );
        for item in [&off, &ready, &failed, &unreadable] {
            assert_plain_words(item);
        }
    }

    #[test]
    fn the_two_retired_checks_are_fixed_skipped_items_that_call_nothing() {
        let retired = readiness_retired();
        assert_eq!(
            item_text(&retired),
            (
                "skipped",
                "这一项已经不检查了。",
                Some("对应的功能在新界面里没有入口，检查它只会白白花 AI 的费用。"),
                None
            )
        );
        assert_plain_words(&retired);
    }

    #[test]
    fn the_readiness_result_keeps_the_eight_keys_the_settings_page_reads() {
        // 设置页（settings.tsx）和 types.ts 还按这 8 个键取值；两个已经不检查的键必须还在，不然设置页会读到 undefined 而崩掉
        let result = RuntimeReadinessCheckResult {
            storage: readiness_storage_ready(1),
            settings: readiness_settings_ready(Path::new("/tmp")),
            github: readiness_github_ready("fox"),
            stars: readiness_stars_ready(1),
            readme: readiness_readme_ready("fox/tool"),
            ai: readiness_ai_ready("m"),
            tag_network: readiness_retired(),
            recommendation: readiness_retired(),
        };
        let value = serde_json::to_value(&result).expect("检查结果应能转成 JSON");
        let object = value.as_object().expect("检查结果是对象");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "ai",
                "github",
                "readme",
                "recommendation",
                "settings",
                "stars",
                "storage",
                "tagNetwork"
            ]
        );
        for (key, item) in object {
            let item = item.as_object().expect("每一项是对象");
            let mut fields: Vec<&str> = item.keys().map(String::as_str).collect();
            fields.sort_unstable();
            assert_eq!(fields, ["action", "detail", "message", "status"], "{key}");
        }
        assert_eq!(value["tagNetwork"]["status"], "skipped");
        assert_eq!(value["recommendation"]["status"], "skipped");
    }

    #[test]
    fn the_readiness_check_calls_the_ai_exactly_once() {
        // 「运行检查」只许有一次 AI 探测（连接测试）。读本文件的源码确认：检查函数里没有「相似推荐」「标签网络」那两次调用，
        // 文件里也没有它们的检查函数。需要拼出来的名字都用 concat! 切开，免得这条测试自己把自己写进被检查的文字里。
        let source = include_str!("settings_commands.rs");
        let start = source
            .find(concat!("fn check_runtime_readiness_", "worker("))
            .expect("找得到检查函数");
        let rest = &source[start..];
        let end = rest[1..]
            .find("\nfn ")
            .map_or(rest.len(), |offset| offset + 1);
        let worker: String = rest[..end]
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(
            worker
                .matches(concat!("run_ai_connection_", "probe("))
                .count(),
            1,
            "只留 AI 连接这一次探测"
        );
        for forbidden in [
            concat!("generate_tag_", "network"),
            concat!("plan_github_", "recommendations"),
            concat!("search_", "repositories"),
            concat!("spend_guard::", "probe"),
            concat!("check_runtime_", "recommendation"),
            concat!("check_runtime_", "tag_network"),
        ] {
            assert!(!worker.contains(forbidden), "检查里不该再调用：{forbidden}");
        }
        for retired in [
            concat!("fn check_runtime_", "recommendation"),
            concat!("fn check_runtime_", "tag_network"),
        ] {
            assert!(!source.contains(retired), "不该再有这个检查函数：{retired}");
        }
    }

    #[test]
    fn recommendation_reference_ids_are_deduplicated_and_limited() {
        let repository_ids = vec![
            " 1001:1 ".to_owned(),
            "1001:2".to_owned(),
            "1001:1".to_owned(),
            "".to_owned(),
            "1001:3".to_owned(),
            "1001:4".to_owned(),
        ];

        let normalized_repository_ids = normalize_recommendation_reference_ids(repository_ids, 3);

        assert_eq!(
            normalized_repository_ids,
            vec![
                "1001:1".to_owned(),
                "1001:2".to_owned(),
                "1001:3".to_owned()
            ]
        );
    }

    #[test]
    fn recommendation_search_failure_reports_all_failed_queries() {
        let failures = vec![
            GithubRecommendationSearchFailure {
                query: "react animation language:TypeScript".to_owned(),
                error: "GitHub API 请求失败：网络连接中断".to_owned(),
            },
            GithubRecommendationSearchFailure {
                query: "spring animation stars:>1000".to_owned(),
                error: "GitHub API 请求失败：请求超时".to_owned(),
            },
        ];

        let message = format_recommendation_search_failure(&failures);

        assert!(message.contains("所有 GitHub 搜索式都未完成"));
        assert!(message.contains("react animation language:TypeScript"));
        assert!(message.contains("网络连接中断"));
        assert!(message.contains("请检查网络连接、GitHub Token 权限或稍后重试"));
    }

    #[test]
    fn recommendation_completion_progress_reports_partial_search_failures() {
        let progress = build_github_recommendation_completion_progress(
            3,
            12,
            1,
            "已找到 3 个 GitHub 候选项目，1 个搜索式暂未完成",
        );

        assert_eq!(progress.task_id, "recommend-github-repositories");
        assert_eq!(progress.status, "partial");
        assert_eq!(progress.stage, "partial-failure");
        assert_eq!(progress.current, 3);
        assert_eq!(progress.total, 3);
        assert!(progress.message.contains("搜索式暂未完成"));
    }

    #[test]
    fn recommendation_completion_progress_reports_success_without_search_failures() {
        let progress = build_github_recommendation_completion_progress(
            8,
            12,
            0,
            "已找到 8 个 GitHub 候选项目",
        );

        assert_eq!(progress.status, "succeeded");
        assert_eq!(progress.stage, "done");
        assert_eq!(progress.current, 8);
        assert_eq!(progress.total, 8);
    }

    #[test]
    fn readme_fetch_targets_skip_cached_repositories_when_only_missing() {
        let repositories = stored_repositories(&[
            ("1001:1", "owner/cached"),
            ("1001:2", "owner/missing"),
            ("1001:3", "owner/error"),
        ]);
        let (targets, skipped_count, failures) = partition_readme_fetch_targets(
            repositories,
            true,
            |repository_id| match repository_id {
                "1001:1" => Ok(Some("readme-hash".to_owned())),
                "1001:2" => Ok(None),
                _ => Err("SQLite README 状态读取失败".to_owned()),
            },
        );

        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].id, "1001:2");
        assert_eq!(skipped_count, 1);
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].repository_id, "1001:3");
        assert_eq!(failures[0].full_name, "owner/error");
    }

    #[test]
    fn readme_fetch_targets_include_cached_repositories_when_forced() {
        let repositories =
            stored_repositories(&[("1001:1", "owner/cached"), ("1001:2", "owner/missing")]);
        let (targets, skipped_count, failures) =
            partition_readme_fetch_targets(repositories, false, |_| {
                panic!("强制抓取时不应预先读取 README hash")
            });
        let target_ids = targets
            .iter()
            .map(|repository| repository.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(ids(&target_ids), vec!["1001:1", "1001:2"]);
        assert_eq!(skipped_count, 0);
        assert!(failures.is_empty());
    }

    #[test]
    fn repository_retry_filter_keeps_only_requested_active_repositories() {
        let repositories = stored_repositories(&[
            ("1001:1", "owner/first"),
            ("1001:2", "owner/second"),
            ("1001:3", "owner/third"),
        ]);

        let targets = filter_repositories_by_ids(
            repositories.clone(),
            Some(vec![
                "1001:3".to_owned(),
                " ".to_owned(),
                "missing".to_owned(),
                "1001:1".to_owned(),
            ]),
        );
        let target_ids = targets
            .iter()
            .map(|repository| repository.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(target_ids, vec!["1001:1", "1001:3"]);
        assert_eq!(
            filter_repositories_by_ids(repositories.clone(), None).len(),
            3
        );
        assert_eq!(
            filter_repositories_by_ids(repositories, Some(Vec::new())).len(),
            3
        );
    }

    #[test]
    fn background_tasks_wait_in_fifo_queue() {
        let events = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let (first_started_tx, first_started_rx) = mpsc::channel();
        let first_events = Arc::clone(&events);
        let second_events = Arc::clone(&events);

        let first = thread::spawn(move || {
            let _guard = acquire_background_task("测试任务一").expect("第一个任务应能启动");
            first_events.lock().expect("记录事件").push("first-start");
            first_started_tx.send(()).expect("通知第二个任务");
            thread::sleep(Duration::from_millis(80));
            first_events.lock().expect("记录事件").push("first-end");
        });

        first_started_rx.recv().expect("第一个任务应已启动");
        let second = thread::spawn(move || {
            let _guard = acquire_background_task("测试任务二").expect("第二个任务应排队等待");
            second_events.lock().expect("记录事件").push("second-start");
        });

        first.join().expect("第一个任务应结束");
        second.join().expect("第二个任务应结束");

        let events = events.lock().expect("读取事件");
        assert_eq!(&*events, &["first-start", "first-end", "second-start"]);
    }

    #[test]
    fn authoritative_star_scan_reads_until_short_page() {
        let pages = [vec!["account:1", "account:2"], vec!["account:3"]];
        let mut requested_pages = Vec::new();

        let repositories = collect_authoritative_star_pages(2, |page| {
            requested_pages.push(page);
            Ok(pages[(page - 1) as usize].clone())
        })
        .expect("完整扫描应读取到末页");

        assert_eq!(requested_pages, vec![1, 2]);
        assert_eq!(repositories, vec!["account:1", "account:2", "account:3"]);
    }

    #[test]
    fn authoritative_star_scan_requests_empty_page_after_exact_page_size() {
        let pages = [vec!["account:1", "account:2"], Vec::new()];
        let mut requested_pages = Vec::new();

        let repositories = collect_authoritative_star_pages(2, |page| {
            requested_pages.push(page);
            Ok(pages[(page - 1) as usize].clone())
        })
        .expect("满页后应继续确认末页");

        assert_eq!(requested_pages, vec![1, 2]);
        assert_eq!(repositories, vec!["account:1", "account:2"]);
    }

    #[test]
    fn authoritative_star_scan_accepts_empty_remote_list() {
        let mut requested_pages = Vec::new();

        let repositories = collect_authoritative_star_pages::<String, _>(2, |page| {
            requested_pages.push(page);
            Ok(Vec::new())
        })
        .expect("空 Stars 列表应是有效完整结果");

        assert_eq!(requested_pages, vec![1]);
        assert!(repositories.is_empty());
    }

    #[test]
    fn authoritative_star_scan_discards_partial_result_after_page_failure() {
        let result = collect_authoritative_star_pages(2, |page| match page {
            1 => Ok(vec!["account:1", "account:2"]),
            _ => Err("第二页请求失败".to_owned()),
        });

        assert_eq!(
            result.expect_err("分页失败不得返回可用于删除对账的集合"),
            "第二页请求失败"
        );
    }

    #[test]
    fn authoritative_sync_computes_only_missing_active_repositories() {
        let existing_states = sync_states(&[
            ("account:1", "active"),
            ("account:2", "active"),
            ("account:3", "removed"),
        ]);
        let incoming_ids = HashSet::from(["account:1"]);
        let mut removed_ids =
            repository_snapshot::compute_removed_repository_ids(&existing_states, &incoming_ids);
        removed_ids.sort();

        assert_eq!(removed_ids, vec!["account:2".to_owned()]);
    }

    #[test]
    fn ai_tag_assignments_are_merged_across_batches() {
        let assignments = merge_ai_tag_assignments(vec![
            storage::AiTagAssignment {
                tag_name: "React 动画".to_owned(),
                color: Some("#ec4899".to_owned()),
                repository_full_names: vec![
                    "pmndrs/react-spring".to_owned(),
                    "motiondivision/motion".to_owned(),
                ],
            },
            storage::AiTagAssignment {
                tag_name: "react 动画".to_owned(),
                color: None,
                repository_full_names: vec![
                    "pmndrs/react-spring".to_owned(),
                    "greensock/GSAP".to_owned(),
                ],
            },
            storage::AiTagAssignment {
                tag_name: " ".to_owned(),
                color: Some("#000000".to_owned()),
                repository_full_names: vec!["ignored/repo".to_owned()],
            },
        ]);

        assert_eq!(assignments.len(), 1);
        assert_eq!(assignments[0].tag_name, "React 动画");
        assert_eq!(assignments[0].color.as_deref(), Some("#ec4899"));
        assert_eq!(
            assignments[0].repository_full_names,
            vec![
                "pmndrs/react-spring".to_owned(),
                "motiondivision/motion".to_owned(),
                "greensock/GSAP".to_owned(),
            ]
        );
    }

    #[test]
    fn ai_tag_network_success_message_reports_partial_failures() {
        let summary = storage::ApplyAiTagAssignmentsSummary {
            tag_count: 6,
            linked_count: 18,
            skipped_repository_count: 0,
            failed_batch_count: 2,
            failures: vec![
                "第 2 / 4 批失败：请求超时".to_owned(),
                "第 3 / 4 批失败：响应解析失败".to_owned(),
            ],
        };

        assert_eq!(
            format_ai_tag_network_success_message(&summary),
            "AI 标签网络已生成：6 个标签，18 条仓库关联，2 个批次失败，可稍后重试补全"
        );
    }

    #[test]
    fn ai_tag_network_completion_progress_uses_partial_status_for_batch_failures() {
        let summary = storage::ApplyAiTagAssignmentsSummary {
            tag_count: 6,
            linked_count: 18,
            skipped_repository_count: 0,
            failed_batch_count: 1,
            failures: vec![
                "第 2 / 4 批失败：请求超时".to_owned(),
                "连续 3 个批次失败，已停止处理剩余 1 个批次".to_owned(),
            ],
        };

        let progress = build_ai_tag_network_completion_progress(&summary, 3, 4);

        assert_eq!(progress.task_id, "generate-ai-tag-network");
        assert_eq!(progress.status, "partial");
        assert_eq!(progress.stage, "partial-failure");
        assert_eq!(progress.current, 3);
        assert_eq!(progress.total, 4);
        assert!(progress.message.contains("可稍后重试补全"));
        assert!(progress.message.contains("1 个批次失败"));
        assert!(!progress.message.contains("2 个批次失败"));
    }

    #[test]
    fn ai_tag_network_completion_progress_uses_batch_total_for_success() {
        let summary = storage::ApplyAiTagAssignmentsSummary {
            tag_count: 6,
            linked_count: 18,
            skipped_repository_count: 0,
            failed_batch_count: 0,
            failures: Vec::new(),
        };

        let progress = build_ai_tag_network_completion_progress(&summary, 2, 2);

        assert_eq!(progress.status, "succeeded");
        assert_eq!(progress.current, 2);
        assert_eq!(progress.total, 2);
        assert!(progress.message.contains("18 条仓库关联"));
    }

    // ———————— 同步完成之后的几步：顺序、去重、收尾（假的抓取、假的时钟，不联网；本地库是真的）————————

    struct SyncDb {
        dir: std::path::PathBuf,
        path: std::path::PathBuf,
    }

    impl SyncDb {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("系统时间应晚于纪元")
                .as_nanos();
            // 每个测试一个自己的目录：队列控制文件（lastReadmeCheck）和库放在一起，不能让测试之间串
            let dir = std::env::temp_dir().join(format!(
                "fsl-sync-{nanos}-{}",
                NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            ));
            fs::create_dir_all(&dir).expect("应能建临时目录");
            let path = dir.join("fox-stars-lab.sqlite3");
            crate::db::migrations::migrate_database(&path).expect("测试库应能完成迁移");
            let db = Self { dir, path };
            db.open()
                .execute(
                    "INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test')",
                    [],
                )
                .expect("测试账号应能写入");
            db
        }

        fn open(&self) -> rusqlite::Connection {
            let conn = rusqlite::Connection::open(&self.path).expect("应能打开测试库");
            conn.execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            conn
        }

        fn storage(&self) -> AppStorage {
            AppStorage::for_test(self.path.clone())
        }

        /// 一个还在收藏里的仓库；`day` 是收藏的日子（越大越新）。
        fn repo(&self, id: &str, day: u32, pushed_at: &str, readme: Option<(&str, &str, &str)>) {
            let conn = self.open();
            conn.execute(
                "INSERT INTO repositories(id, account_id, owner, name, full_name, html_url, starred_at, pushed_at, sync_status, topics_json)
                 VALUES (?1, 'acct', 'fox', ?1, 'fox/' || ?1, 'https://github.com/fox/' || ?1, ?2, ?3, 'active', '[]')",
                rusqlite::params![id, format!("2026-10-{day:02}T00:00:00Z"), pushed_at],
            )
            .expect("仓库应能写入");
            if let Some((raw, hash, fetched_at)) = readme {
                conn.execute(
                    "INSERT INTO repo_readmes(repo_id, raw_markdown, content_hash, source_path, fetched_at)
                     VALUES (?1, ?2, ?3, 'README.md', ?4)",
                    rusqlite::params![id, raw, hash, fetched_at],
                )
                .expect("README 应能写入");
            }
        }

        fn cached_readmes(&self) -> Vec<String> {
            let conn = self.open();
            let mut statement = conn
                .prepare("SELECT repo_id FROM repo_readmes ORDER BY repo_id")
                .expect("应能准备");
            statement
                .query_map([], |row| row.get(0))
                .expect("应能查")
                .collect::<Result<Vec<String>, _>>()
                .expect("应能读")
        }

        fn queued_cards(&self) -> Vec<(String, i64)> {
            let conn = self.open();
            let mut statement = conn
                .prepare(
                    "SELECT target_id, priority FROM ai_jobs WHERE job_type = 'repo_card' AND status = 'queued' ORDER BY target_id",
                )
                .expect("应能准备");
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .expect("应能查")
                .collect::<Result<Vec<(String, i64)>, _>>()
                .expect("应能读")
        }

        fn text(&self, sql: &str) -> Option<String> {
            self.open()
                .query_row(sql, [], |row| row.get(0))
                .expect("应能读")
        }
    }

    impl Drop for SyncDb {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum FetchReply {
        Readme,
        Missing,
        Failure,
    }

    /// 假的 GitHub、假的时钟、收进列表的进度事件，加上一份按顺序记下来的时间线。
    struct SyncHarness {
        db: SyncDb,
        timeline: std::sync::Mutex<Vec<String>>,
        events: std::sync::Mutex<Vec<TaskProgressEvent>>,
        replies: HashMap<String, FetchReply>,
        /// 每抓一个，假时钟往前走这么多毫秒。
        fetch_cost_ms: u64,
        clock_ms: std::sync::atomic::AtomicU64,
        base: std::time::Instant,
    }

    impl SyncHarness {
        fn new() -> Self {
            Self {
                db: SyncDb::new(),
                timeline: std::sync::Mutex::new(Vec::new()),
                events: std::sync::Mutex::new(Vec::new()),
                replies: HashMap::new(),
                fetch_cost_ms: 0,
                clock_ms: std::sync::atomic::AtomicU64::new(0),
                base: std::time::Instant::now(),
            }
        }

        fn reply(mut self, id: &str, reply: FetchReply) -> Self {
            self.replies.insert(id.to_owned(), reply);
            self
        }

        fn mark(&self, text: impl Into<String>) {
            self.timeline.lock().unwrap().push(text.into());
        }

        fn timeline(&self) -> Vec<String> {
            self.timeline.lock().unwrap().clone()
        }

        fn position(&self, entry: &str) -> usize {
            self.timeline()
                .iter()
                .position(|line| line == entry)
                .unwrap_or_else(|| panic!("时间线里没有 {entry}：{:?}", self.timeline()))
        }

        /// 时间线里第一条以 `prefix` 开头的是哪一行（整行内容）。
        fn entry_starting_with(&self, prefix: &str) -> String {
            self.timeline()
                .into_iter()
                .find(|line| line.starts_with(prefix))
                .unwrap_or_else(|| panic!("时间线里没有以 {prefix} 开头的：{:?}", self.timeline()))
        }

        fn fetch(
            &self,
            repo_id: &str,
            _full_name: &str,
        ) -> Result<Option<github::ReadmeDocument>, String> {
            self.mark(format!("fetch:{repo_id}"));
            self.clock_ms
                .fetch_add(self.fetch_cost_ms, std::sync::atomic::Ordering::SeqCst);
            match self
                .replies
                .get(repo_id)
                .copied()
                .unwrap_or(FetchReply::Readme)
            {
                FetchReply::Readme => Ok(Some(github::ReadmeDocument {
                    repo_id: repo_id.to_owned(),
                    raw_markdown: format!("# {repo_id} 的新 README"),
                    content_hash: format!("hash-{repo_id}"),
                    source_path: "README.md".to_owned(),
                    fetched_at: "2026-10-05T08:00:00Z".to_owned(),
                })),
                FetchReply::Missing => Ok(None),
                FetchReply::Failure => Err("GitHub API 请求超时".to_owned()),
            }
        }

        fn now(&self) -> std::time::Instant {
            self.base
                + std::time::Duration::from_millis(
                    self.clock_ms.load(std::sync::atomic::Ordering::SeqCst),
                )
        }

        fn messages(&self) -> Vec<String> {
            self.events
                .lock()
                .unwrap()
                .iter()
                .map(|event| format!("{}|{}", event.status, event.message))
                .collect()
        }

        /// 真的 `PostSyncFlow`（线上用的那个），只是抓取、时钟、进度事件是假的。
        /// `limits` 是第四步（老 README）的保护；第二步（新收藏）用线上的 `FetchLimits::for_new_stars()`。
        fn with_flow<R>(
            &self,
            limits: readme_follow::FetchLimits,
            run: impl FnOnce(&mut PostSyncFlow<'_>) -> R,
        ) -> R {
            self.with_flow_limits(readme_follow::FetchLimits::for_new_stars(), limits, run)
        }

        fn with_flow_limits<R>(
            &self,
            new_star_limits: readme_follow::FetchLimits,
            limits: readme_follow::FetchLimits,
            run: impl FnOnce(&mut PostSyncFlow<'_>) -> R,
        ) -> R {
            let storage = self.db.storage();
            let emit = |event: TaskProgressEvent| self.events.lock().unwrap().push(event);
            let fetch = |repo_id: &str, full_name: &str| self.fetch(repo_id, full_name);
            let now = || self.now();
            let mut flow = PostSyncFlow {
                on_scenarios_changed: &mut || self.mark(SYNC_SCENARIOS_CHANGED_EVENT),
                storage: &storage,
                account_id: "acct",
                emit: &emit,
                fetch: &fetch,
                now: &now,
                new_star_limits,
                limits,
            };
            run(&mut flow)
        }
    }

    /// 把真的步骤包一层：每一步先在时间线上记一笔（排队那一步还记下此刻库里有哪些 README）。
    struct Recorder<'a, 'b> {
        harness: &'a SyncHarness,
        inner: &'a mut PostSyncFlow<'b>,
        /// 让第四步（老 README 的批量刷新）出意外：panic，或者提前返回「没完成」。
        old_refresh: OldRefresh,
        /// 让第二步（抓新收藏的 README）panic。
        new_fetch_panics: bool,
        finished: Option<(usize, bool)>,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum OldRefresh {
        Normal,
        Panics,
        ReturnsIncomplete,
    }

    impl PostSyncSteps for Recorder<'_, '_> {
        fn fetch_new_star_readmes(&mut self, created_ids: &[String]) -> ReadmeRefresh {
            self.harness.mark("step2:fetch-new-star-readmes");
            if self.new_fetch_panics {
                panic!("测试用：抓新收藏的 README 时出意外");
            }
            self.inner.fetch_new_star_readmes(created_ids)
        }

        fn enqueue_new_stars(&mut self, created_ids: &[String]) {
            self.harness.mark(format!(
                "step3:enqueue (README 已在库里：{})",
                self.harness.db.cached_readmes().join(",")
            ));
            self.inner.enqueue_new_stars(created_ids);
        }

        fn classify_new_stars(&mut self, created_ids: &[String]) {
            self.harness.mark("step3:classify");
            self.inner.classify_new_stars(created_ids);
        }

        fn refresh_other_readmes(&mut self, already_fetched: &HashSet<String>) -> ReadmeRefresh {
            let mut skipped: Vec<&String> = already_fetched.iter().collect();
            skipped.sort();
            self.harness
                .mark(format!("step4:refresh-old (跳过 {skipped:?})"));
            match self.old_refresh {
                OldRefresh::Normal => self.inner.refresh_other_readmes(already_fetched),
                OldRefresh::Panics => panic!("测试用：刷新老 README 时出意外"),
                OldRefresh::ReturnsIncomplete => ReadmeRefresh {
                    refreshed: 0,
                    listed: false,
                    attempted: Vec::new(),
                },
            }
        }

        fn finish(&mut self, refresh: ReadmeRefresh) {
            self.harness.mark("step5:finish");
            self.finished = Some((refresh.refreshed, refresh.listed));
            self.inner.finish(refresh);
        }
    }

    fn run_recorded(
        harness: &SyncHarness,
        created_ids: &[&str],
        old_refresh: OldRefresh,
        new_fetch_panics: bool,
    ) -> (std::thread::Result<()>, Option<(usize, bool)>) {
        let created: Vec<String> = created_ids.iter().map(|id| (*id).to_owned()).collect();
        let mut finished = None;
        let outcome = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
            let mut recorder = Recorder {
                harness,
                inner: flow,
                old_refresh,
                new_fetch_panics,
                finished: None,
            };
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_post_sync_steps(&mut recorder, &created)
            }));
            finished = recorder.finished;
            outcome
        });
        (outcome, finished)
    }

    #[test]
    fn sync_scenario_change_is_visible_before_old_readmes_and_only_notified_on_membership_change() {
        let harness = SyncHarness::new();
        harness.db.repo("new", 1, "2026-10-01T00:00:00Z", None);
        let db = harness.db.open();
        db.execute("UPDATE repositories SET description = '小红书'", [])
            .unwrap();
        let (outcome, _) = run_recorded(&harness, &["new"], OldRefresh::Normal, false);
        assert!(outcome.is_ok());
        let count = || {
            db.query_row(
                "SELECT count(*) FROM entity_scenarios WHERE entity_id = 'new'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap()
        };
        let notifications = || {
            harness
                .timeline()
                .iter()
                .filter(|line| line.as_str() == "sync-scenarios-changed")
                .count()
        };
        assert_eq!(count(), 1);
        assert_eq!(notifications(), 1);
        let change = harness.position("sync-scenarios-changed");
        assert!(harness.position("step3:classify") < change);
        assert!(change < harness.position(&harness.entry_starting_with("step4:refresh-old")));
        harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
            let ids = ["new".to_owned()];
            flow.classify_new_stars(&[]);
            flow.classify_new_stars(&ids);
            db.execute("UPDATE entity_scenarios SET confidence = 0.1", [])
                .unwrap();
            flow.classify_new_stars(&ids);
            assert_eq!(notifications(), 1, "重复命中或只改置信度不刷新");
            db.execute("UPDATE repositories SET description = ''", [])
                .unwrap();
            flow.classify_new_stars(&ids);
            assert_eq!(count(), 0);
            assert_eq!(notifications(), 2, "归类被移除也要刷新");
            db.execute_batch(
                "UPDATE repositories SET description = '小红书';
                 CREATE TRIGGER reject_link BEFORE INSERT ON entity_scenarios
                 BEGIN SELECT RAISE(ABORT, '测试回滚'); END;",
            )
            .unwrap();
            flow.classify_new_stars(&ids);
            assert_eq!(count(), 0);
            assert_eq!(notifications(), 2, "事务未提交不刷新");
        });
    }

    /// 两个新收藏（没有 README）、两个老仓库（一个有缓存但已过期、一个没缓存）、一个新鲜的。
    fn standard_library(harness: &SyncHarness) {
        let db = &harness.db;
        db.repo("new1", 5, "2026-10-04T00:00:00Z", None);
        db.repo("new2", 4, "2026-10-03T00:00:00Z", None);
        db.repo(
            "old-stale",
            3,
            "2026-10-01T00:00:00Z",
            Some(("旧的内容", "hash-old-stale", "2026-01-01T00:00:00Z")),
        );
        db.repo("old-nocache", 2, "2026-01-01T00:00:00Z", None);
        db.repo(
            "fresh",
            1,
            "2026-01-01T00:00:00Z",
            Some(("很新", "hash-fresh", "2026-09-30T00:00:00Z")),
        );
    }

    #[test]
    fn new_stars_get_their_readme_first_then_are_queued_and_the_old_readmes_are_refreshed_last() {
        let harness = SyncHarness::new();
        standard_library(&harness);
        let (outcome, finished) =
            run_recorded(&harness, &["new1", "new2"], OldRefresh::Normal, false);
        assert!(outcome.is_ok());
        let step2 = harness.position("step2:fetch-new-star-readmes");
        // 排队的那一刻库里有：原来就缓存着的（fresh、old-stale）和刚抓到的 new1、new2；还没抓的 old-nocache 不在
        let enqueue =
            harness.position("step3:enqueue (README 已在库里：fresh,new1,new2,old-stale)");
        let classify = harness.position("step3:classify");
        let step4 = harness.position("step4:refresh-old (跳过 [\"new1\", \"new2\"])");
        let finish = harness.position("step5:finish");
        // 五步的顺序
        assert!(step2 < enqueue && enqueue < classify && classify < step4 && step4 < finish);
        assert_eq!(finish, harness.timeline().len() - 1, "收尾最后做");
        // 新收藏的 README 在入队之前抓到、存进了库（排队那一步看到它们已经在库里）
        for id in ["new1", "new2"] {
            let at = harness.position(&format!("fetch:{id}"));
            assert!(step2 < at && at < enqueue, "{id} 的 README 要在入队之前抓");
        }
        // 老 README 的刷新在入队、归类之后；老的抓的是过期的和没缓存的，不含新鲜的和已经抓过的新收藏
        for id in ["old-stale", "old-nocache"] {
            assert!(harness.position(&format!("fetch:{id}")) > classify, "{id}");
        }
        let fetched: Vec<String> = harness
            .timeline()
            .into_iter()
            .filter(|line| line.starts_with("fetch:"))
            .collect();
        assert_eq!(fetched.len(), 4, "{fetched:?}：每个只抓一次，新鲜的不抓");
        assert!(!fetched.contains(&"fetch:fresh".to_owned()));
        // 新收藏已经排了队（优先级 3），而且是带着 README 排的
        assert_eq!(
            harness.db.queued_cards(),
            vec![("new1".to_owned(), 3), ("new2".to_owned(), 3)]
        );
        // 两次抓取的更新数合起来给收尾：2 个新的 + 2 个老的
        assert_eq!(finished, Some((4, true)));
        let check = jobs::read_control(&jobs::queue_control_path(&harness.db.path))
            .last_readme_check
            .expect("收尾要记下这次检查");
        assert_eq!(check.refreshed, 4);
    }

    #[test]
    fn what_the_new_star_step_already_tried_is_not_fetched_again_even_when_github_had_no_readme() {
        // new2 在 GitHub 上没有 README（404）：它仍然「没有缓存」，不排除的话第四步会把它排在最前面再抓一遍
        let harness = SyncHarness::new().reply("new2", FetchReply::Missing);
        standard_library(&harness);
        let (outcome, finished) =
            run_recorded(&harness, &["new1", "new2"], OldRefresh::Normal, false);
        assert!(outcome.is_ok());
        let fetched = harness.timeline();
        assert_eq!(
            fetched.iter().filter(|line| *line == "fetch:new2").count(),
            1,
            "{fetched:?}"
        );
        assert_eq!(
            fetched.iter().filter(|line| *line == "fetch:new1").count(),
            1
        );
        assert_eq!(
            harness.db.cached_readmes(),
            vec!["fresh", "new1", "old-nocache", "old-stale"]
        );
        assert_eq!(finished, Some((3, true)), "new2 没有 README，不算更新");
        // 没有 README 的新收藏照样排了队
        assert_eq!(harness.db.queued_cards().len(), 2);
    }

    #[test]
    fn a_failure_while_fetching_new_readmes_does_not_keep_the_new_stars_out_of_the_queue() {
        // 新收藏的 README 全抓不到（断网）：照样排队、归类，之后老 README 的刷新也因为连续失败很快停下
        let mut harness = SyncHarness::new();
        for id in ["new1", "new2", "old-stale", "old-nocache"] {
            harness = harness.reply(id, FetchReply::Failure);
        }
        standard_library(&harness);
        let (outcome, finished) =
            run_recorded(&harness, &["new1", "new2"], OldRefresh::Normal, false);
        assert!(outcome.is_ok());
        assert_eq!(
            harness.db.queued_cards(),
            vec![("new1".to_owned(), 3), ("new2".to_owned(), 3)]
        );
        assert_eq!(finished, Some((0, true)));
        assert!(
            harness.position("step5:finish")
                > harness.position("step4:refresh-old (跳过 [\"new1\", \"new2\"])")
        );
    }

    #[test]
    fn if_refreshing_the_old_readmes_blows_up_the_new_stars_are_already_queued() {
        let harness = SyncHarness::new();
        standard_library(&harness);
        let (outcome, finished) =
            run_recorded(&harness, &["new1", "new2"], OldRefresh::Panics, false);
        // 第四步 panic 一路传出来（不吞），但新收藏已经排上队了，规则归类也做完了
        assert!(outcome.is_err());
        assert_eq!(finished, None);
        assert_eq!(
            harness.db.queued_cards(),
            vec![("new1".to_owned(), 3), ("new2".to_owned(), 3)],
            "同步到一半出事，新收藏也不会丢"
        );
        assert!(harness.timeline().contains(&"step3:classify".to_owned()));
        assert!(!harness.timeline().contains(&"step5:finish".to_owned()));
    }

    #[test]
    fn if_the_old_refresh_returns_early_the_new_stars_are_queued_and_the_check_is_reported_unfinished(
    ) {
        let harness = SyncHarness::new();
        standard_library(&harness);
        let (outcome, finished) = run_recorded(
            &harness,
            &["new1", "new2"],
            OldRefresh::ReturnsIncomplete,
            false,
        );
        assert!(outcome.is_ok());
        assert_eq!(harness.db.queued_cards().len(), 2);
        // 两次抓取合起来：更新数是新收藏那一步的 2 个，「有没有列出」看后一步
        assert_eq!(finished, Some((2, false)));
        assert_eq!(
            harness.messages().last().map(String::as_str),
            Some("failed|README 跟进：这次检查没完成")
        );
    }

    #[test]
    fn a_panic_while_fetching_new_readmes_does_not_stop_the_queueing_or_the_rest() {
        let harness = SyncHarness::new();
        standard_library(&harness);
        let (outcome, finished) =
            run_recorded(&harness, &["new1", "new2"], OldRefresh::Normal, true);
        assert!(outcome.is_ok(), "第二步的意外被拦在里面，不影响后面");
        assert_eq!(
            harness.db.queued_cards(),
            vec![("new1".to_owned(), 3), ("new2".to_owned(), 3)]
        );
        assert!(harness.timeline().contains(&"step3:classify".to_owned()));
        // 第二步没抓成，第四步不知道它们抓过没有（没有排除名单）：新收藏当「没有缓存」的老仓库一起抓
        assert_eq!(finished.map(|(_, listed)| listed), Some(true));
        assert!(harness.db.cached_readmes().contains(&"new1".to_owned()));
    }

    #[test]
    fn with_no_new_stars_only_the_old_readmes_are_refreshed() {
        let harness = SyncHarness::new();
        standard_library(&harness);
        let (outcome, finished) = run_recorded(&harness, &[], OldRefresh::Normal, false);
        assert!(outcome.is_ok());
        assert_eq!(
            finished,
            Some((4, true)),
            "过期的、没缓存的，加上没有被排除的 new1 / new2（它们这次不算新收藏）"
        );
        let fetched: Vec<String> = harness
            .timeline()
            .into_iter()
            .filter(|line| line.starts_with("fetch:"))
            .collect();
        assert_eq!(fetched.len(), 4);
        assert!(
            harness.db.queued_cards().is_empty(),
            "没有新收藏就什么也不排"
        );
        // 第二步没有任何事件，第四步的事件和以前一模一样
        let messages = harness.messages();
        assert!(
            !messages.iter().any(|text| text.contains("新收藏")),
            "{messages:?}"
        );
        assert_eq!(messages[0], "running|开始检查哪些 README 需要更新");
        assert_eq!(messages[1], "running|正在检查 README，这次要重新抓取 4 个");
    }

    #[test]
    fn the_new_star_step_reports_its_own_progress_and_the_old_step_keeps_the_old_events() {
        let harness = SyncHarness::new();
        standard_library(&harness);
        let (outcome, _) = run_recorded(&harness, &["new1", "new2"], OldRefresh::Normal, false);
        assert!(outcome.is_ok());
        let messages = harness.messages();
        assert_eq!(messages[0], "running|正在抓取新收藏的 README，共 2 个");
        assert!(
            messages[1].starts_with("running|正在抓取新收藏的 README：fox/new"),
            "{messages:?}"
        );
        let old_start = messages
            .iter()
            .position(|text| text == "running|开始检查哪些 README 需要更新")
            .expect("老 README 那一步照旧先报开始");
        assert_eq!(
            messages[old_start + 1],
            "running|正在检查 README，这次要重新抓取 2 个"
        );
        assert!(messages[old_start + 2].starts_with("running|正在抓取 README：fox/old"));
        assert!(
            messages
                .last()
                .unwrap()
                .starts_with("succeeded|README 跟进：看了 "),
            "{messages:?}"
        );
    }

    #[test]
    fn the_new_star_step_fetches_at_most_150_of_the_most_recently_starred_first() {
        let harness = SyncHarness::new();
        let mut created = Vec::new();
        for index in 0..200u32 {
            let id = format!("n{index:03}");
            // 收藏的日子随编号变大（最大 28 日 + 时分用不到：用 index 当分钟拆开）
            let conn = harness.db.open();
            conn.execute(
                "INSERT INTO repositories(id, account_id, owner, name, full_name, html_url, starred_at, sync_status, topics_json)
                 VALUES (?1, 'acct', 'fox', ?1, 'fox/' || ?1, 'https://github.com/fox/' || ?1, ?2, 'active', '[]')",
                rusqlite::params![id, format!("2026-10-05T{:02}:{:02}:00Z", index / 60, index % 60)],
            )
            .expect("仓库应能写入");
            created.push(id);
        }
        let attempted = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
            flow.fetch_new_star_readmes(&created).attempted
        });
        assert_eq!(attempted.len(), 150);
        let mut sorted = attempted.clone();
        sorted.sort();
        assert_eq!(sorted.first().map(String::as_str), Some("n050"));
        assert_eq!(sorted.last().map(String::as_str), Some("n199"));
        assert_eq!(attempted[0], "n199", "最近收藏的最先抓");
    }

    #[test]
    fn the_new_star_step_stops_after_its_own_short_budget_and_the_rest_are_queued_anyway() {
        // 每抓一个假时钟走 10 秒、一批 6 个：第一批做完已经 60 秒，超过新收藏那一步自己的 30 秒时限，不开第二批——
        // 排队不能等：剩下的 6 个没抓 README 就先排了队，README 由第四步补上
        let mut harness = SyncHarness::new();
        harness.fetch_cost_ms = 10_000;
        let ids: Vec<String> = (0..12).map(|index| format!("n{index:02}")).collect();
        for (index, id) in ids.iter().enumerate() {
            harness
                .db
                .repo(id, 1 + index as u32, "2026-10-01T00:00:00Z", None);
        }
        let created: Vec<&str> = ids.iter().map(String::as_str).collect();
        let (outcome, finished) = run_recorded(&harness, &created, OldRefresh::Normal, false);
        assert!(outcome.is_ok());
        // 收藏得最近的 6 个（n06–n11）在排队之前抓到了；别的还没有 README
        assert_eq!(
            harness.entry_starting_with("step3:enqueue"),
            "step3:enqueue (README 已在库里：n06,n07,n08,n09,n10,n11)"
        );
        assert_eq!(harness.db.queued_cards().len(), 12, "12 个新收藏都排上了队");
        // 第四步（老 README 的时限是新的 120 秒）把剩下的 6 个补上：两步合起来更新了 12 个
        assert_eq!(finished, Some((12, true)));
        assert_eq!(harness.db.cached_readmes().len(), 12);
        let step4 = harness.entry_starting_with("step4:refresh-old");
        assert!(
            step4.contains("n06") && step4.contains("n11") && !step4.contains("n05"),
            "第二步抓过的不再抓：{step4}"
        );
    }

    #[test]
    fn the_old_refresh_stops_after_the_real_time_budget_and_leaves_the_rest_for_next_time() {
        // 一批 6 个，每个让假时钟走 50 秒：第一批做完已经 300 秒，超过 120 秒的总时限，不开第二批
        let mut harness = SyncHarness::new();
        harness.fetch_cost_ms = 50_000;
        for index in 0..12 {
            harness
                .db
                .repo(&format!("s{index:02}"), 1, "2026-10-01T00:00:00Z", None);
        }
        let refresh = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
            flow.refresh_other_readmes(&HashSet::new())
        });
        assert_eq!(refresh.attempted.len(), 6);
        assert_eq!(refresh.refreshed, 6);
        assert!(refresh.listed);
        assert_eq!(
            harness.db.cached_readmes().len(),
            6,
            "剩下 6 个留给下一次同步"
        );
        // 下一次同步（时钟重新开始）接着抓剩下的
        harness
            .clock_ms
            .store(0, std::sync::atomic::Ordering::SeqCst);
        let refresh = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
            flow.refresh_other_readmes(&HashSet::new())
        });
        assert_eq!(refresh.attempted.len(), 6);
        assert_eq!(harness.db.cached_readmes().len(), 12);
    }

    #[test]
    fn the_old_step_keeps_its_own_longer_budget_of_two_minutes() {
        // 每抓一个假时钟走 10 秒、一批 6 个：第一批做完是 60 秒——超过新收藏那一步的 30 秒，但没到老 README 的 120 秒：
        // 老 README 这一步还要接着开第二批（要是误用了新收藏的时限，这里就会在 6 个处停下）
        let mut harness = SyncHarness::new();
        harness.fetch_cost_ms = 10_000;
        for index in 0..12 {
            harness
                .db
                .repo(&format!("s{index:02}"), 1, "2026-10-01T00:00:00Z", None);
        }
        let refresh = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
            flow.refresh_other_readmes(&HashSet::new())
        });
        assert_eq!(refresh.attempted.len(), 12);
        assert_eq!(refresh.refreshed, 12);
        assert_eq!(harness.db.cached_readmes().len(), 12);
    }

    #[test]
    fn the_old_refresh_stops_after_five_failures_in_a_row() {
        let mut harness = SyncHarness::new();
        for index in 0..30 {
            let id = format!("s{index:02}");
            harness.db.repo(&id, 1, "2026-10-01T00:00:00Z", None);
            harness.replies.insert(id, FetchReply::Failure);
        }
        let refresh = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
            flow.refresh_other_readmes(&HashSet::new())
        });
        assert_eq!(
            refresh.attempted.len(),
            6,
            "第一批 6 个都失败：连续失败够 5 个，不开第二批"
        );
        assert_eq!(refresh.refreshed, 0);
        assert!(refresh.listed);
        assert!(harness.db.cached_readmes().is_empty());
    }

    #[test]
    fn a_fetched_readme_with_the_same_hash_only_moves_the_check_time_and_a_changed_one_is_saved() {
        let harness = SyncHarness::new();
        harness.db.repo(
            "same",
            1,
            "2026-10-01T00:00:00Z",
            Some(("原来的内容", "hash-same", "2026-01-01T00:00:00Z")),
        );
        harness.db.repo(
            "changed",
            1,
            "2026-10-01T00:00:00Z",
            Some(("原来的内容", "hash-before", "2026-01-01T00:00:00Z")),
        );
        let refresh = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
            flow.refresh_other_readmes(&HashSet::new())
        });
        assert_eq!(refresh.refreshed, 2);
        let raw = |id: &str| {
            harness.db.text(&format!(
                "SELECT raw_markdown FROM repo_readmes WHERE repo_id = '{id}'"
            ))
        };
        let fetched_at = |id: &str| {
            harness.db.text(&format!(
                "SELECT fetched_at FROM repo_readmes WHERE repo_id = '{id}'"
            ))
        };
        assert_eq!(
            raw("same").as_deref(),
            Some("原来的内容"),
            "内容没变：不整份重写"
        );
        assert_eq!(fetched_at("same").as_deref(), Some("2026-10-05T08:00:00Z"));
        assert_eq!(raw("changed").as_deref(), Some("# changed 的新 README"));
        assert_eq!(
            harness
                .db
                .text("SELECT content_hash FROM repo_readmes WHERE repo_id = 'changed'")
                .as_deref(),
            Some("hash-changed")
        );
    }

    #[test]
    fn if_the_repositories_cannot_be_listed_the_old_step_reports_it_and_asks_for_no_follow_up() {
        let harness = SyncHarness::new();
        let storage = AppStorage::for_test(harness.db.dir.join("no-such-dir").join("x.sqlite3"));
        let emit = |event: TaskProgressEvent| harness.events.lock().unwrap().push(event);
        let fetch = |repo_id: &str, full_name: &str| harness.fetch(repo_id, full_name);
        let now = || harness.now();
        let flow = PostSyncFlow {
            on_scenarios_changed: &mut || {},
            storage: &storage,
            account_id: "acct",
            emit: &emit,
            fetch: &fetch,
            now: &now,
            new_star_limits: readme_follow::FetchLimits::for_new_stars(),
            limits: readme_follow::FetchLimits::for_sync(),
        };
        let refresh = flow.refresh_stale_readmes(ReadmeScope::Stale {
            skip: &HashSet::new(),
        });
        assert!(!refresh.listed);
        assert_eq!(refresh.refreshed, 0);
        assert_eq!(
            harness.messages(),
            vec![
                "running|开始检查哪些 README 需要更新".to_owned(),
                "running|README 跟进没能列出要检查的仓库".to_owned()
            ]
        );
        // 新收藏那一步列不出来：当作没有要抓的，不报错、不发事件（排队不受影响）
        let refresh = flow.refresh_stale_readmes(ReadmeScope::NewStars(&["x".to_owned()]));
        assert!(refresh.attempted.is_empty() && refresh.listed);
        assert_eq!(harness.messages().len(), 2);
    }

    #[test]
    fn two_refreshes_are_merged_for_the_follow_up() {
        let merged = ReadmeRefresh {
            refreshed: 2,
            listed: true,
            attempted: vec!["a".to_owned(), "b".to_owned()],
        }
        .then(ReadmeRefresh {
            refreshed: 3,
            listed: false,
            attempted: vec!["c".to_owned()],
        });
        assert_eq!(merged.refreshed, 5);
        assert!(
            !merged.listed,
            "有没有列出仓库看后一次（第四步列的是全部仓库）"
        );
        assert_eq!(merged.attempted, vec!["a", "b", "c"]);
        let nothing = ReadmeRefresh::nothing();
        assert!(nothing.listed && nothing.refreshed == 0 && nothing.attempted.is_empty());
    }

    #[test]
    fn held_back_repos_are_mentioned_in_the_log_and_nothing_is_said_when_there_are_none() {
        let mut report = readme_follow::FollowReport::default();
        assert_eq!(held_back_log_line(&report), None);
        report.held_back = 3;
        let line = held_back_log_line(&report).expect("有被拦下的就该说一声");
        assert!(line.contains('3') && line.contains("24 小时"), "{line}");
    }

    /// 只记调用顺序的假步骤：看 `run_post_sync_steps` 本身的编排。
    #[derive(Default)]
    struct OrderOnly {
        calls: Vec<String>,
        skip_seen: Vec<String>,
        finished_with: Option<(usize, bool, Vec<String>)>,
    }

    impl PostSyncSteps for OrderOnly {
        fn fetch_new_star_readmes(&mut self, created_ids: &[String]) -> ReadmeRefresh {
            self.calls.push(format!("fetch-new {created_ids:?}"));
            ReadmeRefresh {
                refreshed: 2,
                listed: true,
                attempted: vec!["x".to_owned(), "y".to_owned()],
            }
        }

        fn enqueue_new_stars(&mut self, created_ids: &[String]) {
            self.calls.push(format!("enqueue {created_ids:?}"));
        }

        fn classify_new_stars(&mut self, created_ids: &[String]) {
            self.calls.push(format!("classify {created_ids:?}"));
        }

        fn refresh_other_readmes(&mut self, already_fetched: &HashSet<String>) -> ReadmeRefresh {
            self.calls.push("refresh-old".to_owned());
            let mut seen: Vec<String> = already_fetched.iter().cloned().collect();
            seen.sort();
            self.skip_seen = seen;
            ReadmeRefresh {
                refreshed: 5,
                listed: true,
                attempted: vec!["z".to_owned()],
            }
        }

        fn finish(&mut self, refresh: ReadmeRefresh) {
            self.calls.push("finish".to_owned());
            self.finished_with = Some((refresh.refreshed, refresh.listed, refresh.attempted));
        }
    }

    #[test]
    fn the_orchestration_is_fetch_new_then_enqueue_then_classify_then_refresh_old_then_finish() {
        let mut steps = OrderOnly::default();
        run_post_sync_steps(&mut steps, &["a".to_owned(), "b".to_owned()]);
        assert_eq!(
            steps.calls,
            vec![
                r#"fetch-new ["a", "b"]"#,
                r#"enqueue ["a", "b"]"#,
                r#"classify ["a", "b"]"#,
                "refresh-old",
                "finish"
            ]
        );
        assert_eq!(steps.skip_seen, vec!["x", "y"], "第二步抓过的传给第四步");
        assert_eq!(
            steps.finished_with,
            Some((
                7,
                true,
                vec!["x".to_owned(), "y".to_owned(), "z".to_owned()]
            )),
            "两次抓取合起来给收尾"
        );
    }

    #[test]
    fn updater_endpoints_are_empty_and_version_matches_mac_release() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))
            .expect("tauri.conf.json 应当能解析成 JSON");

        let endpoints = config
            .pointer("/plugins/updater/endpoints")
            .and_then(serde_json::Value::as_array)
            .expect("plugins.updater.endpoints 应当是数组");
        assert!(
            endpoints.is_empty(),
            "plugins.updater.endpoints 应当是空数组"
        );

        // 失败信息只说「应当是非空字符串」，不把公钥内容打出来。
        let pubkey_is_nonempty_string = matches!(
            config
                .pointer("/plugins/updater/pubkey")
                .and_then(serde_json::Value::as_str),
            Some(value) if !value.is_empty()
        );
        assert!(
            pubkey_is_nonempty_string,
            "plugins.updater.pubkey 应当是非空字符串"
        );

        let version = config
            .get("version")
            .and_then(serde_json::Value::as_str)
            .expect("顶层 version 应当是字符串");
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
        assert_eq!(version, "2.2.0");
    }
}
