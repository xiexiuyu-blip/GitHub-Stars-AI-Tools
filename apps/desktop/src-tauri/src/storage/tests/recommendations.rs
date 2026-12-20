use super::{connection, temp_storage};
use crate::github::{GitHubRepositoryRecommendation, ReadmeDocument};
use std::collections::HashMap;

#[test]
fn github_recommendation_candidates_persist_status() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
"#,
        )
        .expect("写入测试账号");

    let recommendations = vec![GitHubRepositoryRecommendation {
        candidate_id: None,
        candidate_status: None,
        candidate_updated_at: None,
        candidate_category: None,
        full_name: "better/hello-plus".to_owned(),
        description: Some("A better demo repository".to_owned()),
        language: Some("TypeScript".to_owned()),
        topics: vec!["ai".to_owned(), "stars".to_owned()],
        html_url: "https://github.com/better/hello-plus".to_owned(),
        stars_count: 4500,
        forks_count: 120,
        pushed_at: Some("2026-01-02T00:00:00Z".to_owned()),
    }];
    let states = storage
        .replace_github_recommendation_candidates(
            "1001",
            "基于参考仓库寻找更完整的实现",
            &["react animation stars:>1000".to_owned()],
            &recommendations,
        )
        .expect("推荐候选应可保存");
    assert_eq!(states["better/hello-plus"].status, "new");

    let marked = storage
        .update_github_recommendation_candidate_status("1001", "better/hello-plus", "marked")
        .expect("推荐候选应可标记关注");
    assert_eq!(marked.status, "marked");

    let ignored = storage
        .update_github_recommendation_candidate_status("1001", "better/hello-plus", "ignored")
        .expect("推荐候选应可忽略");
    assert_eq!(ignored.status, "ignored");

    let starred = storage
        .update_github_recommendation_candidate_status("1001", "better/hello-plus", "starred")
        .expect("推荐候选应可记录已加入 Stars");
    assert_eq!(starred.status, "starred");

    let refreshed = storage
        .replace_github_recommendation_candidates(
            "1001",
            "再次发现",
            &["react animation".to_owned()],
            &recommendations,
        )
        .expect("重复发现应更新候选元数据");
    assert_eq!(refreshed["better/hello-plus"].status, "starred");

    let additional_recommendations = vec![GitHubRepositoryRecommendation {
        candidate_id: None,
        candidate_status: None,
        candidate_updated_at: None,
        candidate_category: None,
        full_name: "better/second-choice".to_owned(),
        description: Some("Another candidate".to_owned()),
        language: Some("Rust".to_owned()),
        topics: vec!["desktop".to_owned()],
        html_url: "https://github.com/better/second-choice".to_owned(),
        stars_count: 3200,
        forks_count: 80,
        pushed_at: Some("2026-01-03T00:00:00Z".to_owned()),
    }];
    storage
        .replace_github_recommendation_candidates(
            "1001",
            "分页发现",
            &["rust desktop".to_owned()],
            &additional_recommendations,
        )
        .expect("第二个推荐候选应可保存");
    storage
        .update_github_recommendation_candidate_status("1001", "better/second-choice", "marked")
        .expect("第二个候选应可标记");

    let history = storage
        .list_github_recommendation_candidates("1001", None, None, 1, 0)
        .expect("推荐候选应可从本地列表恢复");
    assert_eq!(history.total_count, 1);
    assert_eq!(history.limit, 1);
    assert_eq!(history.offset, 0);
    assert_eq!(history.rationale_zh, "分页发现");
    assert_eq!(history.queries, vec!["rust desktop"]);
    assert_eq!(history.repositories.len(), 1);
    assert_eq!(history.repositories[0].full_name, "better/second-choice");
    assert!(history.repositories[0].candidate_updated_at.is_some());
    assert_eq!(
        history.repositories[0].candidate_status.as_deref(),
        Some("marked")
    );

    let starred_history = storage
        .list_github_recommendation_candidates("1001", Some("starred"), None, 12, 0)
        .expect("推荐候选应支持按状态读取");
    assert_eq!(starred_history.total_count, 0);
    assert!(starred_history.repositories.is_empty());

    let marked_history = storage
        .list_github_recommendation_candidates("1001", Some("ignored"), None, 12, 0)
        .expect("推荐候选应支持读取空状态列表");
    assert_eq!(marked_history.total_count, 0);
    assert!(marked_history.repositories.is_empty());

    storage
        .replace_github_recommendation_candidates("1001", "本批没有结果", &[], &[])
        .expect("空结果也应作为成功批次替换旧候选");
    let empty_history = storage
        .list_github_recommendation_candidates("1001", None, None, 12, 0)
        .expect("空批次后应可读取候选列表");
    assert_eq!(empty_history.total_count, 0);
    assert!(empty_history.repositories.is_empty());
}

#[test]
fn github_recommendation_documents_persist_and_invalidate_stale_translation() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
"#,
        )
        .expect("写入测试账号");

    storage
        .save_github_recommendation_readme(
            "1001",
            "owner/project",
            &ReadmeDocument {
                repo_id: "owner/project".to_owned(),
                raw_markdown: "# Project".to_owned(),
                content_hash: "hash-v1".to_owned(),
                source_path: "README.md".to_owned(),
                fetched_at: "2026-07-10T10:00:00Z".to_owned(),
            },
        )
        .expect("推荐 README 应可保存");
    storage
        .save_github_recommendation_translation(
            "1001",
            "owner/project",
            "hash-v1",
            "# 项目",
            "gpt-test",
            120,
            80,
            9,
            4,
            false,
        )
        .expect("推荐 README 翻译应可保存");

    let cached_readme = storage
        .get_github_recommendation_readme("1001", "owner/project")
        .expect("推荐 README 应可读取")
        .expect("推荐 README 应存在");
    assert_eq!(cached_readme.raw_markdown, "# Project");
    let cached_translation = storage
        .get_github_recommendation_translation("1001", "owner/project", "hash-v1")
        .expect("推荐 README 翻译应可读取")
        .expect("推荐 README 翻译应存在");
    assert_eq!(cached_translation.markdown_zh, "# 项目");
    assert_eq!(cached_translation.model, "gpt-test");

    storage
        .save_github_recommendation_readme(
            "1001",
            "owner/project",
            &ReadmeDocument {
                repo_id: "owner/project".to_owned(),
                raw_markdown: "# Project v2".to_owned(),
                content_hash: "hash-v2".to_owned(),
                source_path: "README.md".to_owned(),
                fetched_at: "2026-07-10T11:00:00Z".to_owned(),
            },
        )
        .expect("刷新后的推荐 README 应可保存");
    assert!(storage
        .get_github_recommendation_translation("1001", "owner/project", "hash-v2")
        .expect("刷新后应可检查翻译缓存")
        .is_none());
}

#[test]
fn replacing_recommendation_batch_removes_only_retired_candidate_documents() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
"#,
        )
        .expect("写入测试账号");

    let recommendation = |full_name: &str| GitHubRepositoryRecommendation {
        candidate_id: None,
        candidate_status: None,
        candidate_updated_at: None,
        candidate_category: None,
        full_name: full_name.to_owned(),
        description: Some("候选项目".to_owned()),
        language: Some("Rust".to_owned()),
        topics: vec!["tool".to_owned()],
        html_url: format!("https://github.com/{full_name}"),
        stars_count: 100,
        forks_count: 10,
        pushed_at: Some("2026-07-01T00:00:00Z".to_owned()),
    };
    let initial_batch = vec![
        recommendation("demo/retired"),
        recommendation("demo/retained"),
    ];
    storage
        .replace_github_recommendation_candidates("1001", "第一批", &[], &initial_batch)
        .expect("第一批推荐候选应可保存");

    for full_name in ["demo/retired", "demo/retained", "demo/ranking-only"] {
        storage
            .save_github_recommendation_readme(
                "1001",
                full_name,
                &ReadmeDocument {
                    repo_id: full_name.to_owned(),
                    raw_markdown: format!("# {full_name}"),
                    content_hash: format!("hash-{full_name}"),
                    source_path: "README.md".to_owned(),
                    fetched_at: "2026-07-10T10:00:00Z".to_owned(),
                },
            )
            .expect("推荐 README 应可保存");
    }

    storage
        .replace_github_recommendation_candidates(
            "1001",
            "第二批",
            &[],
            &[recommendation("demo/retained")],
        )
        .expect("第二批推荐候选应可替换第一批");

    assert!(storage
        .get_github_recommendation_readme("1001", "demo/retired")
        .expect("应可检查已淘汰候选缓存")
        .is_none());
    assert!(storage
        .get_github_recommendation_readme("1001", "demo/retained")
        .expect("应可检查当前候选缓存")
        .is_some());
    assert!(storage
        .get_github_recommendation_readme("1001", "demo/ranking-only")
        .expect("应可检查非发现候选缓存")
        .is_some());
}

#[test]
fn github_recommendation_candidates_support_category_filtering_before_pagination() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
"#,
        )
        .expect("写入测试账号");

    let recommendation = |full_name: &str, description: &str, language: &str, topics: &[&str]| {
        GitHubRepositoryRecommendation {
            candidate_id: None,
            candidate_status: None,
            candidate_updated_at: None,
            candidate_category: None,
            full_name: full_name.to_owned(),
            description: Some(description.to_owned()),
            language: Some(language.to_owned()),
            topics: topics.iter().map(|topic| (*topic).to_owned()).collect(),
            html_url: format!("https://github.com/{full_name}"),
            stars_count: 100,
            forks_count: 10,
            pushed_at: Some("2026-07-01T00:00:00Z".to_owned()),
        }
    };
    let recommendations = vec![
        recommendation(
            "demo/agent",
            "LLM agent framework",
            "Python",
            &["ai", "agent"],
        ),
        recommendation(
            "demo/desktop",
            "Cross-platform desktop app",
            "Rust",
            &["tauri"],
        ),
        recommendation(
            "demo/web-one",
            "React component library",
            "TypeScript",
            &["frontend"],
        ),
        recommendation("demo/web-two", "Vue web interface", "TypeScript", &["vue"]),
        recommendation("demo/backend", "GraphQL API server", "Go", &["backend"]),
        recommendation("demo/data", "Vector database", "Rust", &["database"]),
        recommendation(
            "demo/devops",
            "Kubernetes deployment tools",
            "Go",
            &["devops"],
        ),
        recommendation(
            "demo/tools",
            "Developer command line utility",
            "Rust",
            &["cli"],
        ),
        recommendation(
            "demo/learning",
            "Practical programming tutorial",
            "Markdown",
            &["tutorial"],
        ),
        recommendation("demo/other", "A small creative experiment", "Zig", &[]),
    ];
    storage
        .replace_github_recommendation_candidates(
            "1001",
            "分类测试",
            &["topic:test".to_owned()],
            &recommendations,
        )
        .expect("推荐候选应可保存");

    let first_web_page = storage
        .list_github_recommendation_candidates("1001", None, Some("web"), 1, 0)
        .expect("推荐候选应支持按类型筛选");
    assert_eq!(first_web_page.total_count, 2);
    assert_eq!(first_web_page.repositories.len(), 1);
    assert_eq!(
        first_web_page.repositories[0].candidate_category.as_deref(),
        Some("web")
    );
    let second_web_page = storage
        .list_github_recommendation_candidates("1001", None, Some("web"), 1, 1)
        .expect("类型筛选应在偏移分页前执行");
    assert_eq!(second_web_page.total_count, 2);
    assert_eq!(second_web_page.repositories.len(), 1);
    assert_ne!(
        first_web_page.repositories[0].full_name,
        second_web_page.repositories[0].full_name
    );

    let all_candidates = storage
        .list_github_recommendation_candidates("1001", None, None, 20, 0)
        .expect("推荐候选分类应可读取");
    let category_counts = all_candidates
        .categories
        .iter()
        .map(|category| (category.value.as_str(), category.count))
        .collect::<HashMap<_, _>>();
    assert_eq!(category_counts["ai-agent"], 1);
    assert_eq!(category_counts["desktop"], 1);
    assert_eq!(category_counts["web"], 2);
    assert_eq!(category_counts["backend"], 1);
    assert_eq!(category_counts["data"], 1);
    assert_eq!(category_counts["devops"], 1);
    assert_eq!(category_counts["developer-tools"], 1);
    assert_eq!(category_counts["learning"], 1);
    assert_eq!(category_counts["other"], 1);
}

#[test]
fn github_ranking_cache_round_trips_payload_and_timestamp() {
    let (_scratch, storage) = temp_storage();

    storage
        .save_github_ranking_cache("1001:trending:all:1:20", "{\"items\":[]}", 1_720_000_000)
        .expect("排行榜缓存应可保存");
    let cached = storage
        .get_github_ranking_cache("1001:trending:all:1:20")
        .expect("排行榜缓存应可读取")
        .expect("排行榜缓存应存在");

    assert_eq!(cached.payload_json, "{\"items\":[]}");
    assert_eq!(cached.fetched_at, 1_720_000_000);
    assert!(storage
        .get_github_ranking_cache("missing")
        .expect("不存在的排行榜缓存应正常返回")
        .is_none());
}

#[test]
fn personal_ranking_page_sorts_before_pagination() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, language, topics_json, html_url, stars_count, forks_count, starred_at, pushed_at)
VALUES
  ('1001:1', '1001', 'demo', 'one', 'demo/one', 'Rust', '[]', 'https://github.com/demo/one', 10, 1, '2026-07-01T00:00:00Z', '2026-07-09T00:00:00Z'),
  ('1001:2', '1001', 'demo', 'two', 'demo/two', 'Rust', '[]', 'https://github.com/demo/two', 500, 1, '2026-06-01T00:00:00Z', '2026-05-01T00:00:00Z'),
  ('1001:3', '1001', 'demo', 'three', 'demo/three', 'TypeScript', '[]', 'https://github.com/demo/three', 100, 1, '2026-07-08T00:00:00Z', '2026-07-10T00:00:00Z');
"#,
        )
        .expect("写入个人榜单测试数据");

    let stars_page = storage
        .list_personal_ranking_page(1, 0, "1001", None, "stars")
        .expect("Stars 榜单应可读取");
    assert_eq!(stars_page.total_count, 3);
    assert_eq!(stars_page.items[0].full_name, "demo/two");

    let updated_page = storage
        .list_personal_ranking_page(1, 0, "1001", None, "updated")
        .expect("更新榜单应可读取");
    assert_eq!(updated_page.items[0].full_name, "demo/three");

    let starred_second_page = storage
        .list_personal_ranking_page(1, 1, "1001", None, "starred")
        .expect("收藏榜单应支持分页");
    assert_eq!(starred_second_page.items[0].full_name, "demo/one");

    let rust_page = storage
        .list_personal_ranking_page(20, 0, "1001", Some("Rust"), "stars")
        .expect("个人榜单应支持语言筛选");
    assert_eq!(rust_page.total_count, 2);
    assert!(rust_page
        .items
        .iter()
        .all(|repository| repository.language.as_deref() == Some("Rust")));
}
