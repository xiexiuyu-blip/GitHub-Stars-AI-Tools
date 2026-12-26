#[test]
fn full_scan_commands_are_allowed_by_main_capability() {
    let permissions = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/permissions/gsat-commands.toml"
    ));

    assert!(permissions.contains("\"start_full_scan\""));
    assert!(permissions.contains("\"stop_full_scan\""));
    for command in [
        "get_ai_spend_snapshot",
        "set_ai_on_demand_budget",
        "set_all_paid_ai_paused",
        "review_ai_estimates",
        "restart_for_pending_restore",
    ] {
        assert_eq!(permissions.matches(&format!("\"{command}\"")).count(), 1);
    }
}

#[test]
fn recommendation_readme_commands_are_allowed_by_main_capability() {
    let permissions = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/permissions/gsat-commands.toml"
    ));

    assert!(permissions.contains("\"fetch_github_recommendation_readme\""));
    assert!(permissions.contains("\"translate_github_recommendation_readme\""));
}

#[test]
fn ranking_commands_are_allowed_by_main_capability() {
    let permissions = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/permissions/gsat-commands.toml"
    ));

    assert!(permissions.contains("\"list_github_rankings\""));
    assert!(permissions.contains("\"list_personal_rankings\""));
    assert!(permissions.contains("\"fetch_github_ranking_readme\""));
    assert!(permissions.contains("\"star_github_ranking_repository\""));
}

#[test]
fn embedding_commands_are_allowed_by_main_capability() {
    let permissions = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/permissions/gsat-commands.toml"
    ));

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
    let permissions = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/permissions/gsat-commands.toml"
    ));
    assert!(permissions.contains("\"open_data_directory\""));
    assert!(permissions.contains("\"build_reference_pack_v2\""));
    assert!(permissions.contains("\"copy_item_for_codex\""));
    let manifest = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/gen/schemas/acl-manifests.json"
    ));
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
    let permissions = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/permissions/gsat-commands.toml"
    ));
    assert!(permissions.contains("\"solve_rerank_v2\""));
    let manifest = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/gen/schemas/acl-manifests.json"
    ));
    assert!(manifest.contains("\"solve_rerank_v2\""));
}

#[test]
fn capture_source_commands_are_allowed_by_main_capability() {
    for command in ["star_inbox_repository", "reconcile_inbox_repository"] {
        assert!(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/permissions/gsat-commands.toml"
        ))
        .contains(&format!("\"{command}\"")));
    }
    let permissions = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/permissions/gsat-commands.toml"
    ));
    let manifest = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/gen/schemas/acl-manifests.json"
    ));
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
    let permissions = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/permissions/gsat-commands.toml"
    ));
    let manifest = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/gen/schemas/acl-manifests.json"
    ));
    for command in [
        "get_local_api_search_token",
        "rotate_local_api_search_token",
    ] {
        assert!(permissions.contains(&format!("\"{command}\"")), "{command}");
        assert!(manifest.contains(&format!("\"{command}\"")), "{command}");
    }
}

#[test]
fn reading_main_window_only_once() {
    let rules = include_str!("../../permissions/gsat-commands.toml");
    for name in ["open_reading", "load_reading_image", "star_reading_project"] {
        assert_eq!(rules.matches(&format!("\"{name}\"")).count(), 1);
    }
}

#[test]
fn clear_reading_main_window_only_once() {
    let rules = include_str!("../../permissions/gsat-commands.toml");
    for name in ["clear_reading_cache"] {
        assert_eq!(rules.matches(&format!("\"{name}\"")).count(), 1);
    }
}

#[test]
fn translate_main_window_only_once() {
    let rules = include_str!("../../permissions/gsat-commands.toml");
    for name in ["read_segments", "cancel_reading"] {
        assert_eq!(rules.matches(&format!("\"{name}\"")).count(), 1);
    }
}

#[test]
fn public_search_main_window_only_once() {
    let rules = include_str!("../../permissions/gsat-commands.toml");
    for name in [
        "discover_intent",
        "search_public_projects",
        "verify_public_projects",
        "cancel_discovery",
    ] {
        assert_eq!(rules.matches(&format!("\"{name}\"")).count(), 1);
    }
}

#[test]
fn discovery_marks_main_window_only_once() {
    let rules = include_str!("../../permissions/gsat-commands.toml");
    for name in ["list_discovery_marks"] {
        assert_eq!(rules.matches(&format!("\"{name}\"")).count(), 1);
    }
}

#[test]
fn channels_main_window_only_once() {
    let rules = include_str!("../../permissions/gsat-commands.toml");
    for name in ["discovery_channels"] {
        assert_eq!(rules.matches(&format!("\"{name}\"")).count(), 1);
    }
}

#[test]
fn local_check_main_window_only_once() {
    let rules = include_str!("../../permissions/gsat-commands.toml");
    for name in ["check_local_search"] {
        assert_eq!(rules.matches(&format!("\"{name}\"")).count(), 1);
    }
}
