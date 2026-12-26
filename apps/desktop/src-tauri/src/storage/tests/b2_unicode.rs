use super::super::{search_scoring::find_search_term_byte_index, RepositorySearchOptions};
use super::*;
#[test]
fn original_offsets_and_citations_survive_case_expansion() {
    let (_dir, store) = temp_storage();
    let c = connection(&store);
    seed_account(&c, "42");
    seed_repository(&c, "42:1", "42", "a/tool", None, None, "2026-01-01");
    let long = "尾".repeat(8000);
    for prefix in [
        "K",
        "İ",
        "ẞ",
        "e\u{301}🎧",
        "🎬字幕外",
        "中文",
        "ABC",
        &long,
        "",
    ] {
        let value = format!("{prefix}字幕{}", if prefix.is_empty() { &long } else { "" });
        let pos = find_search_term_byte_index(&value, "字幕").unwrap();

        c.execute("UPDATE repositories SET description=?1", [&value])
            .unwrap();
        let res = store
            .search_repositories(RepositorySearchOptions {
                query: "字幕",
                context_queries: &[],
                context_repository_ids: &[],
                limit: 10,
                offset: 0,
                max_results: 8,
                candidate_limit: None,
                account_id: Some("42"),
                vector_scores: &Default::default(),
                vector_error: None,
                metadata: None,
            })
            .unwrap();
        assert_eq!(res.results.len(), 1);
        assert_eq!(value.get(pos..pos + 6), Some("字幕"));
        let hit = &res.results[0];
        assert!(hit.keywords.iter().any(|q| q == "字幕"));
        let snippet = &hit.citations[0].snippet;
        assert!(snippet.contains("字幕") && value.contains(snippet.trim_matches('.')));
        if prefix.chars().count() < 50 {
            assert!(snippet.starts_with(prefix));
        }
    }
    assert_eq!(
        find_search_term_byte_index("İ🎬K字", "k字"),
        Some("İ🎬".len())
    );
    assert_eq!(find_search_term_byte_index("Rust CLI", "cli"), Some(5));
}
