use super::*;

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
