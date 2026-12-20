use super::super::search_scoring::{
    find_search_term_byte_index, is_context_reason, score_search_row, tokenize_query,
    tokenize_query_coverage,
};
use super::super::{AiSearchMetadata, RepositorySearchOptions, SearchRepositoryRow};
use super::{connection, temp_storage, AppStorage, Scratch};
use rusqlite::params;
use std::collections::{HashMap, HashSet};

#[test]
fn search_repositories_reports_local_knowledge_mode() {
    let scratch = Scratch::database();
    let storage = AppStorage::for_test(scratch.to_path_buf());
    let response = storage
        .search_repositories(RepositorySearchOptions {
            query: "  ",
            context_queries: &[],
            context_repository_ids: &[],
            limit: 20,
            offset: 0,
            max_results: 8,
            candidate_limit: None,
            account_id: Some("1001"),
            vector_scores: &HashMap::new(),
            vector_error: None,
            metadata: None,
        })
        .expect("空查询应返回空结果");

    assert_eq!(response.mode, "local_knowledge");
    assert!(!response.ai_enhanced);
    assert_eq!(response.ai_query, None);
    assert!(response.results.is_empty());
}

#[test]
fn search_repositories_reports_ai_enhanced_metadata() {
    let scratch = Scratch::database();
    let storage = AppStorage::for_test(scratch.to_path_buf());
    let metadata = AiSearchMetadata {
        original_query: "帮我找动画库".to_owned(),
        ai_enhanced: true,
        ai_query: Some("React animation spring".to_owned()),
        ai_rationale_zh: Some("AI 已提取 React 动画意图。".to_owned()),
        ai_error: None,
    };
    let response = storage
        .search_repositories(RepositorySearchOptions {
            query: "  ",
            context_queries: &[],
            context_repository_ids: &[],
            limit: 20,
            offset: 0,
            max_results: 8,
            candidate_limit: None,
            account_id: Some("1001"),
            vector_scores: &HashMap::new(),
            vector_error: None,
            metadata: Some(metadata),
        })
        .expect("空查询也应保留 AI 搜索元数据");

    assert_eq!(response.query, "帮我找动画库");
    assert_eq!(response.mode, "local_knowledge");
    assert!(response.ai_enhanced);
    assert_eq!(response.ai_query.as_deref(), Some("React animation spring"));
    assert_eq!(
        response.ai_rationale_zh.as_deref(),
        Some("AI 已提取 React 动画意图。")
    );
}

#[test]
fn search_row_scores_metadata_ai_summary_and_tags() {
    let row = SearchRepositoryRow {
        id: "1001:42".to_owned(),
        account_id: "1001".to_owned(),
        owner: "facebook".to_owned(),
        name: "react".to_owned(),
        full_name: "facebook/react".to_owned(),
        description: Some("用于构建 Web 和原生用户界面的库".to_owned()),
        language: Some("JavaScript".to_owned()),
        topics_json: r#"["ui","frontend","hooks"]"#.to_owned(),
        html_url: "https://github.com/facebook/react".to_owned(),
        stars_count: 213_000,
        forks_count: 45_000,
        starred_at: "2026-01-01T00:00:00Z".to_owned(),
        pushed_at: Some("2026-01-02T00:00:00Z".to_owned()),
        has_readme: 1,
        note_markdown: Some("重点关注组件化和状态管理".to_owned()),
        reading_status: "unread".to_owned(),
        summary_zh: Some("React 适合构建组件化 UI，支持 Hooks 和声明式视图。".to_owned()),
        keywords_json: Some(r#"["组件化","Hooks","UI"]"#.to_owned()),
        suggested_tags_json: Some(r#"["前端框架","UI"]"#.to_owned()),
        readme_excerpt: Some("Declarative views make your code predictable.".to_owned()),
        tag_names_json: r#"["前端框架","UI"]"#.to_owned(),
    };

    let query_tokens = tokenize_query("组件化 UI");
    let query_coverage_tokens = tokenize_query_coverage("组件化 UI");
    let context_tokens = Vec::new();
    let context_repository_ids = HashSet::new();
    let result = score_search_row(
        row,
        "组件化 UI",
        &query_tokens,
        &query_coverage_tokens,
        &context_tokens,
        &context_repository_ids,
        None,
    )
    .expect("搜索评分应可执行")
    .expect("应命中搜索结果");

    assert_eq!(result.repository.full_name, "facebook/react");
    assert_eq!(result.repository.language.as_deref(), Some("JavaScript"));
    assert!(result.repository.has_readme);
    assert!(result.score > 0.0);
    assert!(result.keywords.iter().any(|keyword| keyword == "组件化"));
    assert!(result
        .reasons
        .iter()
        .any(|reason| reason.label.contains("AI")));
    assert!(result
        .citations
        .iter()
        .any(|citation| citation.title == "AI 中文摘要" && citation.snippet.contains("组件化 UI")));
    assert!(result.explanation_zh.contains("React 适合构建组件化 UI"));
}

#[test]
fn search_row_preserves_context_reason_when_reason_limit_is_full() {
    let row = SearchRepositoryRow {
        id: "1001:43".to_owned(),
        account_id: "1001".to_owned(),
        owner: "owner".to_owned(),
        name: "react-ui".to_owned(),
        full_name: "owner/react-ui".to_owned(),
        description: Some("React UI component library".to_owned()),
        language: Some("TypeScript".to_owned()),
        topics_json: r#"["frontend","hooks","ui"]"#.to_owned(),
        html_url: "https://github.com/owner/react-ui".to_owned(),
        stars_count: 10_000,
        forks_count: 500,
        starred_at: "2026-01-01T00:00:00Z".to_owned(),
        pushed_at: Some("2026-01-02T00:00:00Z".to_owned()),
        has_readme: 1,
        note_markdown: Some("适合离线缓存场景的组件知识库".to_owned()),
        reading_status: "unread".to_owned(),
        summary_zh: Some("React UI 组件库，支持 Hooks 和前端工程化。".to_owned()),
        keywords_json: Some(r#"["React","UI","Hooks"]"#.to_owned()),
        suggested_tags_json: Some(r#"["前端","组件库"]"#.to_owned()),
        readme_excerpt: Some("A frontend hooks component toolkit.".to_owned()),
        tag_names_json: r#"["前端","组件库"]"#.to_owned(),
    };
    let query_tokens = tokenize_query("React UI TypeScript frontend hooks component");
    let query_coverage_tokens =
        tokenize_query_coverage("React UI TypeScript frontend hooks component");
    let context_tokens = tokenize_query("离线缓存");
    let context_repository_ids = HashSet::new();

    let result = score_search_row(
        row,
        "React UI TypeScript frontend hooks component",
        &query_tokens,
        &query_coverage_tokens,
        &context_tokens,
        &context_repository_ids,
        None,
    )
    .expect("搜索评分应可执行")
    .expect("应命中搜索结果");

    assert!(result.reasons.len() <= 5);
    assert!(result.reasons.iter().any(is_context_reason));
    assert!(result.explanation_zh.contains("结合本轮上下文"));
}

#[test]
fn search_row_returns_readme_citation_when_readme_matches() {
    let row = SearchRepositoryRow {
        id: "1001:44".to_owned(),
        account_id: "1001".to_owned(),
        owner: "owner".to_owned(),
        name: "deploy-tool".to_owned(),
        full_name: "owner/deploy-tool".to_owned(),
        description: Some("Command line helper".to_owned()),
        language: Some("Rust".to_owned()),
        topics_json: r#"["cli"]"#.to_owned(),
        html_url: "https://github.com/owner/deploy-tool".to_owned(),
        stars_count: 800,
        forks_count: 20,
        starred_at: "2026-01-01T00:00:00Z".to_owned(),
        pushed_at: Some("2026-01-02T00:00:00Z".to_owned()),
        has_readme: 1,
        note_markdown: None,
        reading_status: "unread".to_owned(),
        summary_zh: None,
        keywords_json: None,
        suggested_tags_json: None,
        readme_excerpt: Some(
            "Install the binary, configure deployment target, and run deploy-tool release."
                .to_owned(),
        ),
        tag_names_json: "[]".to_owned(),
    };
    let query_tokens = tokenize_query("deployment target release");
    let query_coverage_tokens = tokenize_query_coverage("deployment target release");
    let context_tokens = Vec::new();
    let context_repository_ids = HashSet::new();

    let result = score_search_row(
        row,
        "deployment target release",
        &query_tokens,
        &query_coverage_tokens,
        &context_tokens,
        &context_repository_ids,
        None,
    )
    .expect("搜索评分应可执行")
    .expect("README 命中时应返回结果");

    assert!(result
        .citations
        .iter()
        .any(|citation| citation.title == "README 片段"
            && citation.snippet.contains("deployment target")));
}

#[test]
fn search_row_rejects_weak_keyword_but_accepts_vector_match() {
    let make_row = || SearchRepositoryRow {
        id: "1001:45".to_owned(),
        account_id: "1001".to_owned(),
        owner: "owner".to_owned(),
        name: "semantic-tool".to_owned(),
        full_name: "owner/semantic-tool".to_owned(),
        description: Some("Command line helper".to_owned()),
        language: Some("Rust".to_owned()),
        topics_json: r#"["cli"]"#.to_owned(),
        html_url: "https://github.com/owner/semantic-tool".to_owned(),
        stars_count: 600,
        forks_count: 20,
        starred_at: "2026-01-01T00:00:00Z".to_owned(),
        pushed_at: None,
        has_readme: 1,
        note_markdown: None,
        reading_status: "unread".to_owned(),
        summary_zh: None,
        keywords_json: None,
        suggested_tags_json: None,
        readme_excerpt: Some("Supports obscure capability through a local plugin.".to_owned()),
        tag_names_json: "[]".to_owned(),
    };
    let query_tokens = tokenize_query("obscure");
    let query_coverage_tokens = tokenize_query_coverage("obscure");
    let context_repository_ids = HashSet::new();

    let weak_keyword = score_search_row(
        make_row(),
        "obscure",
        &query_tokens,
        &query_coverage_tokens,
        &[],
        &context_repository_ids,
        None,
    )
    .expect("弱关键词评分应可执行");
    assert!(weak_keyword.is_none());

    let vector_match = score_search_row(
        make_row(),
        "obscure",
        &query_tokens,
        &query_coverage_tokens,
        &[],
        &context_repository_ids,
        Some(0.91),
    )
    .expect("向量评分应可执行")
    .expect("高相似度向量应允许语义召回");
    assert!(vector_match
        .reasons
        .iter()
        .any(|reason| reason.label == "语义相似命中"));
    assert!(vector_match.score > 40.0);
}

#[test]
fn multi_term_keyword_search_requires_more_than_one_matching_term() {
    let row = SearchRepositoryRow {
        id: "1001:46".to_owned(),
        account_id: "1001".to_owned(),
        owner: "owner".to_owned(),
        name: "react-form".to_owned(),
        full_name: "owner/react-form".to_owned(),
        description: Some("React form component library".to_owned()),
        language: Some("TypeScript".to_owned()),
        topics_json: r#"["react","form"]"#.to_owned(),
        html_url: "https://github.com/owner/react-form".to_owned(),
        stars_count: 500,
        forks_count: 20,
        starred_at: "2026-01-01T00:00:00Z".to_owned(),
        pushed_at: None,
        has_readme: 0,
        note_markdown: None,
        reading_status: "unread".to_owned(),
        summary_zh: None,
        keywords_json: None,
        suggested_tags_json: None,
        readme_excerpt: None,
        tag_names_json: "[]".to_owned(),
    };
    let query_tokens = tokenize_query("React animation");
    let query_coverage_tokens = tokenize_query_coverage("React animation");
    let result = score_search_row(
        row,
        "React animation",
        &query_tokens,
        &query_coverage_tokens,
        &[],
        &HashSet::new(),
        None,
    )
    .expect("多词关键词评分应可执行");

    assert!(result.is_none());
}

#[test]
fn chinese_coverage_does_not_count_overlapping_bigrams_as_separate_terms() {
    let query = "支持离线缓存的 Rust HTTP 客户端";
    let query_tokens = tokenize_query(query);
    let query_coverage_tokens = tokenize_query_coverage(query);
    assert_eq!(
        query_coverage_tokens,
        vec!["支持", "离线", "缓存的", "Rust", "HTTP", "客户端"]
    );

    let make_row = |description: &str| SearchRepositoryRow {
        id: "1001:47".to_owned(),
        account_id: "1001".to_owned(),
        owner: "owner".to_owned(),
        name: "desktop-client".to_owned(),
        full_name: "owner/desktop-client".to_owned(),
        description: Some(description.to_owned()),
        language: Some("Rust".to_owned()),
        topics_json: "[]".to_owned(),
        html_url: "https://github.com/owner/desktop-client".to_owned(),
        stars_count: 100,
        forks_count: 5,
        starred_at: "2026-01-01T00:00:00Z".to_owned(),
        pushed_at: None,
        has_readme: 0,
        note_markdown: None,
        reading_status: "unread".to_owned(),
        summary_zh: None,
        keywords_json: None,
        suggested_tags_json: None,
        readme_excerpt: None,
        tag_names_json: "[]".to_owned(),
    };

    let unrelated = score_search_row(
        make_row("跨平台桌面客户端"),
        query,
        &query_tokens,
        &query_coverage_tokens,
        &[],
        &HashSet::new(),
        None,
    )
    .expect("中文覆盖门槛应可执行");
    assert!(unrelated.is_none());

    let relevant = score_search_row(
        make_row("支持离线缓存的 Rust HTTP 客户端"),
        query,
        &query_tokens,
        &query_coverage_tokens,
        &[],
        &HashSet::new(),
        None,
    )
    .expect("相关中文查询应可执行");
    assert!(relevant.is_some());
}

#[test]
fn search_repositories_enforces_hard_result_limit() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            "INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');",
        )
        .expect("写入测试账号");
    {
        let mut db = connection(&storage);
        let tx = db.transaction().expect("开启搜索种子事务");
        let mut insert = tx
            .prepare(
                r#"INSERT INTO repositories
               (id, account_id, owner, name, full_name, description, language, topics_json,
                html_url, stars_count, forks_count, starred_at)
               VALUES (?1, '1001', 'owner', ?2, ?3, 'React animation library', 'TypeScript',
                       '["react","animation"]', ?4, ?5, 1, ?6)"#,
            )
            .unwrap();
        for index in 1..=15 {
            insert
                .execute(params![
                    format!("1001:{index}"),
                    format!("react-{index}"),
                    format!("owner/react-{index}"),
                    format!("https://github.com/owner/react-{index}"),
                    100 + index,
                    format!("2026-01-{index:02}T00:00:00Z"),
                ])
                .expect("写入搜索上限测试仓库");
        }
        drop(insert);
        tx.commit().unwrap();
    }

    let response = storage
        .search_repositories(RepositorySearchOptions {
            query: "React animation",
            context_queries: &[],
            context_repository_ids: &[],
            limit: 100,
            offset: 0,
            max_results: 100,
            candidate_limit: None,
            account_id: Some("1001"),
            vector_scores: &HashMap::new(),
            vector_error: None,
            metadata: None,
        })
        .expect("搜索上限测试应可执行");

    assert_eq!(response.total_count, 10);
    assert_eq!(response.results.len(), 10);

    let candidate_response = storage
        .search_repositories(RepositorySearchOptions {
            query: "React animation",
            context_queries: &[],
            context_repository_ids: &[],
            limit: 30,
            offset: 0,
            max_results: 10,
            candidate_limit: Some(30),
            account_id: Some("1001"),
            vector_scores: &HashMap::new(),
            vector_error: None,
            metadata: None,
        })
        .expect("AI 候选池应允许读取更多高相关仓库");
    assert_eq!(candidate_response.total_count, 15);
    assert_eq!(candidate_response.results.len(), 15);
}

#[test]
fn ai_acronym_search_rejects_substrings_and_unconfirmed_vector_hits() {
    assert!(find_search_term_byte_index("AI agent framework", "AI").is_some());
    assert!(find_search_term_byte_index("tailwind", "AI").is_none());
    assert!(find_search_term_byte_index("maintain styles", "AI").is_none());
    assert!(find_search_term_byte_index("available plugins", "AI").is_none());

    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES
  ('1001:1', '1001', 'owner', 'ai-agent', 'owner/ai-agent', 'AI agent framework for local workflows', 'Python', '["ai","agent"]', 'https://github.com/owner/ai-agent', 100, 5, '2026-01-02T00:00:00Z'),
  ('1001:2', '1001', 'owner', 'tailwind-kit', 'owner/tailwind-kit', 'Utility CSS framework to maintain consistent styles', 'TypeScript', '["css","frontend"]', 'https://github.com/owner/tailwind-kit', 10000, 500, '2026-01-01T00:00:00Z');
INSERT INTO repo_readmes (repo_id, raw_markdown, content_hash, source_path, fetched_at)
VALUES ('1001:2', 'Build available utility classes and maintain design tokens.', 'hash-tailwind', 'README.md', '2026-01-01T00:00:00Z');
"#,
        )
        .expect("写入 AI 缩写检索测试数据");
    let vector_scores = HashMap::from([("1001:1".to_owned(), 0.82), ("1001:2".to_owned(), 0.99)]);

    let response = storage
        .search_repositories(RepositorySearchOptions {
            query: "AI",
            context_queries: &[],
            context_repository_ids: &[],
            limit: 10,
            offset: 0,
            max_results: 8,
            candidate_limit: None,
            account_id: Some("1001"),
            vector_scores: &vector_scores,
            vector_error: None,
            metadata: None,
        })
        .expect("AI 缩写检索应可执行");

    assert_eq!(response.total_count, 1);
    assert_eq!(response.results[0].repository.full_name, "owner/ai-agent");
    assert!(!response
        .results
        .iter()
        .any(|result| result.repository.full_name == "owner/tailwind-kit"));
}

#[test]
fn product_name_search_anchors_ai_expansion_to_original_query() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES
  ('1001:1', '1001', 'SunkenCost', 'grok-regkit', 'SunkenCost/grok-regkit', 'Toolkit for Grok integrations', 'Python', '["grok","xai"]', 'https://github.com/SunkenCost/grok-regkit', 120, 5, '2026-01-03T00:00:00Z'),
  ('1001:2', '1001', 'router-for-me', 'CLIProxyAPI', 'router-for-me/CLIProxyAPI', 'OpenAI-compatible gateway with Grok support', 'Go', '["proxy","api"]', 'https://github.com/router-for-me/CLIProxyAPI', 900, 40, '2026-01-02T00:00:00Z'),
  ('1001:3', '1001', 'owner', 'ai-novel', 'owner/ai-novel', 'AI assisted novel writing platform', 'TypeScript', '["ai","writing"]', 'https://github.com/owner/ai-novel', 9000, 400, '2026-01-01T00:00:00Z');
"#,
        )
        .expect("写入产品名检索测试数据");
    let vector_scores = HashMap::from([
        ("1001:1".to_owned(), 0.86),
        ("1001:2".to_owned(), 0.83),
        ("1001:3".to_owned(), 0.99),
    ]);
    let response = storage
        .search_repositories(RepositorySearchOptions {
            query: "Grok AI xAI chatbot",
            context_queries: &[],
            context_repository_ids: &[],
            limit: 30,
            offset: 0,
            max_results: 8,
            candidate_limit: Some(30),
            account_id: Some("1001"),
            vector_scores: &vector_scores,
            vector_error: None,
            metadata: Some(AiSearchMetadata {
                original_query: "Grok".to_owned(),
                ai_enhanced: true,
                ai_query: Some("Grok AI xAI chatbot".to_owned()),
                ai_rationale_zh: None,
                ai_error: None,
            }),
        })
        .expect("产品名检索应可执行");

    assert_eq!(response.total_count, 2);
    assert!(response
        .results
        .iter()
        .any(|result| result.repository.full_name == "SunkenCost/grok-regkit"));
    assert!(response
        .results
        .iter()
        .any(|result| result.repository.full_name == "router-for-me/CLIProxyAPI"));
    assert!(!response
        .results
        .iter()
        .any(|result| result.repository.full_name == "owner/ai-novel"));
}

#[test]
fn search_repositories_does_not_create_matches_from_context_only() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES
  ('1001:1', '1001', 'pmndrs', 'react-spring', 'pmndrs/react-spring', 'React animation library', 'TypeScript', '["react","animation"]', 'https://github.com/pmndrs/react-spring', 28000, 1200, '2026-01-03T00:00:00Z'),
  ('1001:2', '1001', 'owner', 'database-tool', 'owner/database-tool', 'SQLite desktop utility', 'Rust', '["sqlite"]', 'https://github.com/owner/database-tool', 900, 80, '2026-01-02T00:00:00Z');
"#,
        )
        .expect("写入上下文搜索测试数据");

    let without_context = storage
        .search_repositories(RepositorySearchOptions {
            query: "弹簧效果",
            context_queries: &[],
            context_repository_ids: &[],
            limit: 20,
            offset: 0,
            max_results: 8,
            candidate_limit: None,
            account_id: Some("1001"),
            vector_scores: &HashMap::new(),
            vector_error: None,
            metadata: None,
        })
        .expect("无上下文搜索应可执行");
    let with_context = storage
        .search_repositories(RepositorySearchOptions {
            query: "弹簧效果",
            context_queries: &["React 动画库".to_owned()],
            context_repository_ids: &[],
            limit: 20,
            offset: 0,
            max_results: 8,
            candidate_limit: None,
            account_id: Some("1001"),
            vector_scores: &HashMap::new(),
            vector_error: None,
            metadata: None,
        })
        .expect("上下文搜索应可执行");

    assert!(without_context.results.is_empty());
    assert!(without_context.context_queries_used.is_empty());
    assert!(!without_context.context_applied);
    assert!(with_context.results.is_empty());
    assert_eq!(with_context.context_queries_used, vec!["React 动画库"]);
    assert!(!with_context.context_applied);
}

#[test]
fn search_repositories_boosts_previous_result_context() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES
  ('1001:1', '1001', 'owner', 'previous-result', 'owner/previous-result', 'A project from the previous result set', 'TypeScript', '["context"]', 'https://github.com/owner/previous-result', 100, 10, '2026-01-03T00:00:00Z'),
  ('1001:2', '1001', 'owner', 'fresh-result', 'owner/fresh-result', 'A fresh result without conversation context', 'TypeScript', '["context"]', 'https://github.com/owner/fresh-result', 100, 10, '2026-01-02T00:00:00Z');
"#,
        )
        .expect("写入上一轮结果上下文测试数据");

    let response = storage
        .search_repositories(RepositorySearchOptions {
            query: "context",
            context_queries: &["上一轮 TypeScript 工具".to_owned()],
            context_repository_ids: &["1001:1".to_owned()],
            limit: 20,
            offset: 0,
            max_results: 8,
            candidate_limit: None,
            account_id: Some("1001"),
            vector_scores: &HashMap::new(),
            vector_error: None,
            metadata: None,
        })
        .expect("上一轮结果上下文搜索应可执行");

    assert_eq!(response.total_count, 2);
    assert!(response.context_applied);
    assert_eq!(
        response.results[0].repository.full_name,
        "owner/previous-result"
    );
    assert!(response.results[0]
        .reasons
        .iter()
        .any(|reason| reason.label == "上一轮结果命中"));
}
