use super::{connection, temp_storage};

#[test]
fn recent_github_account_restores_cached_user() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, avatar_url, token_ref, updated_at)
VALUES ('1001', 'alice', 'https://avatars.example/alice.png', 'test', '2026-01-01T00:00:00Z');
"#,
        )
        .expect("写入账号");

    let user = storage
        .get_recent_github_account()
        .expect("读取最近账号")
        .expect("应存在账号");
    assert_eq!(user.id, 1001);
    assert_eq!(user.login, "alice");
    assert_eq!(
        user.avatar_url.as_deref(),
        Some("https://avatars.example/alice.png")
    );
    assert_eq!(user.html_url, "https://github.com/alice");
}

#[test]
fn disconnected_github_account_is_not_restored_as_connected_user() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, avatar_url, token_ref, updated_at)
VALUES ('1001', 'alice', 'https://avatars.example/alice.png', 'test', '2026-01-01T00:00:00Z');
"#,
        )
        .expect("写入账号");

    assert!(storage
        .get_recent_github_account()
        .expect("读取最近账号")
        .is_some());

    storage
        .mark_github_accounts_disconnected()
        .expect("账号应能标记为已断开");

    assert!(storage
        .get_recent_github_account()
        .expect("读取最近账号")
        .is_none());
}

#[test]
fn profile_stats_counts_only_active_repositories_for_account() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO github_accounts (id, login, token_ref) VALUES ('2002', 'bob', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at, sync_status)
VALUES
  ('1001:1', '1001', 'owner', 'active', 'owner/active', '当前账号 active 仓库', 'TypeScript', '[]', 'https://github.com/owner/active', 10, 1, '2026-01-03T00:00:00Z', 'active'),
  ('1001:2', '1001', 'owner', 'removed', 'owner/removed', '当前账号已取消 Star 仓库', 'Rust', '[]', 'https://github.com/owner/removed', 20, 1, '2026-01-02T00:00:00Z', 'removed'),
  ('2002:1', '2002', 'owner', 'other', 'owner/other', '其他账号仓库', 'Go', '[]', 'https://github.com/owner/other', 30, 1, '2026-01-01T00:00:00Z', 'active');
INSERT INTO annotations (repo_id, account_id, note_md)
VALUES
  ('1001:1', '1001', 'active note'),
  ('1001:2', '1001', 'removed note'),
  ('2002:1', '2002', 'other note');
INSERT INTO repo_ai_documents (repo_id, summary_zh, keywords_json, suggested_tags_json, model, prompt_version, source_hash, input_tokens, output_tokens, generated_at)
VALUES
  ('1001:1', '当前账号摘要', '[]', '[]', 'gpt-test', 'v1', 'hash-active', 120, 30, '2026-01-03T00:00:00Z'),
  ('1001:2', '已移除仓库摘要不应计入', '[]', '[]', 'gpt-test', 'v1', 'hash-removed', 999, 999, '2026-01-02T00:00:00Z'),
  ('2002:1', '其他账号摘要不应计入', '[]', '[]', 'gpt-test', 'v1', 'hash-other', 888, 888, '2026-01-01T00:00:00Z');
"#,
        )
        .expect("写入个人统计测试数据");

    let stats = storage.get_profile_stats("1001").expect("读取个人统计");
    let dashboard_stats = storage
        .get_dashboard_stats(Some("1001"))
        .expect("读取仪表盘统计");

    assert_eq!(stats.total_stars, 10);
    assert_eq!(stats.total_notes, 1);
    assert_eq!(stats.total_ai_words, "当前账号摘要".chars().count());
    assert_eq!(stats.total_ai_input_tokens, 120);
    assert_eq!(stats.total_ai_output_tokens, 30);
    assert_eq!(dashboard_stats.total_ai_input_tokens, 120);
    assert_eq!(dashboard_stats.total_ai_output_tokens, 30);
    assert_eq!(stats.language_breakdown.len(), 1);
    assert_eq!(stats.language_breakdown[0].language, "TypeScript");
    assert_eq!(stats.recent_repos.len(), 1);
    assert_eq!(stats.recent_repos[0].id, "1001:1");
}
