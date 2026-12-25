use super::search_scoring::{
    requires_exact_ascii_query_anchor, score_search_row, search_result_uses_context,
    search_result_uses_vector, tokenize_query, tokenize_query_coverage,
};
use super::*;

impl AppStorage {
    pub fn search_repositories(
        &self,
        options: RepositorySearchOptions<'_>,
    ) -> Result<AiSearchResponseData, String> {
        let RepositorySearchOptions {
            query,
            context_queries,
            context_repository_ids,
            limit,
            offset,
            max_results,
            candidate_limit,
            account_id,
            vector_scores,
            vector_error,
            metadata,
        } = options;
        let normalized_query = query.trim();
        let metadata = metadata.unwrap_or_else(|| AiSearchMetadata {
            original_query: normalized_query.to_owned(),
            ai_enhanced: false,
            ai_query: None,
            ai_rationale_zh: None,
            ai_error: None,
        });
        if normalized_query.is_empty() {
            return Ok(AiSearchResponseData {
                query: metadata.original_query,
                mode: "local_knowledge".to_owned(),
                results: Vec::new(),
                total_count: 0,
                context_queries_used: Vec::new(),
                context_applied: false,
                ai_enhanced: metadata.ai_enhanced,
                ai_query: metadata.ai_query,
                ai_rationale_zh: metadata.ai_rationale_zh,
                ai_error: metadata.ai_error,
                answer_zh: None,
                retrieval_mode: "keyword".to_owned(),
                vector_applied: false,
                vector_error,
            });
        }

        let mut rows = self.read(|db| read_search_rows(db, account_id))?;
        // 远端筛选不能通过候选数量或排序间接带出私人匹配。
        if metadata.ai_enhanced {
            for row in &mut rows {
                row.note_markdown = None;
                row.tag_names_json = "[]".into();
            }
        }
        let context_queries_used = context_queries
            .iter()
            .rev()
            .take(4)
            .map(String::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let context_text = context_queries_used
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        let context_repository_set = context_repository_ids
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .take(30)
            .collect::<HashSet<_>>();
        let context_tokens = tokenize_query(&context_text);
        let scoring_query = if requires_exact_ascii_query_anchor(&metadata.original_query) {
            metadata.original_query.trim()
        } else {
            normalized_query
        };
        let query_tokens = tokenize_query(scoring_query);
        let query_coverage_tokens = tokenize_query_coverage(scoring_query);
        let mut results = rows
            .into_iter()
            .filter_map(|row| {
                let vector_score = vector_scores.get(&row.id).copied();
                score_search_row(
                    row,
                    scoring_query,
                    &query_tokens,
                    &query_coverage_tokens,
                    &context_tokens,
                    &context_repository_set,
                    vector_score,
                )
                .transpose()
            })
            .collect::<Result<Vec<_>, String>>()?;

        results.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.repository.stars_count.cmp(&a.repository.stars_count))
        });
        let result_cap = candidate_limit
            .map(|value| value.clamp(1, 30))
            .unwrap_or_else(|| max_results.clamp(1, 10));
        results.truncate(result_cap);
        let total_count = results.len();
        let page_limit = limit.clamp(1, result_cap);
        results = results.into_iter().skip(offset).take(page_limit).collect();
        let context_applied = results.iter().any(search_result_uses_context);
        let vector_applied = results.iter().any(search_result_uses_vector);

        Ok(AiSearchResponseData {
            query: metadata.original_query,
            mode: if vector_applied && metadata.ai_enhanced {
                "hybrid".to_owned()
            } else if vector_applied {
                "vector".to_owned()
            } else if metadata.ai_enhanced {
                "ai_enhanced".to_owned()
            } else {
                "local_knowledge".to_owned()
            },
            results,
            total_count,
            context_queries_used,
            context_applied,
            ai_enhanced: metadata.ai_enhanced,
            ai_query: metadata.ai_query,
            ai_rationale_zh: metadata.ai_rationale_zh,
            ai_error: metadata.ai_error,
            answer_zh: None,
            retrieval_mode: if vector_applied {
                "vector+keyword".to_owned()
            } else {
                "keyword".to_owned()
            },
            vector_applied,
            vector_error,
        })
    }
}

fn read_search_rows(
    db: &Connection,
    account_id: Option<&str>,
) -> Result<Vec<SearchRepositoryRow>, String> {
    // 保留单账号的索引等值查询。只切换这两个固定谓词，账号值从不进入 SQL 文本。
    let account_filter = if account_id.is_some() {
        "AND r.account_id = ?1"
    } else {
        ""
    };
    let sql = format!(
        r#"
SELECT
  r.id,
  r.account_id,
  r.owner,
  r.name,
  r.full_name,
  r.description,
  r.language,
  r.topics_json,
  r.html_url,
  r.stars_count,
  r.forks_count,
  r.starred_at,
  r.pushed_at,
  CASE WHEN rr.repo_id IS NULL THEN 0 ELSE 1 END AS has_readme,
  a.note_md AS note_markdown,
  COALESCE(a.read_status, 'unread') AS reading_status,
  ai.summary_zh,
  ai.keywords_json,
  ai.suggested_tags_json,
  SUBSTR(rr.raw_markdown, 1, 5000) AS readme_excerpt,
  COALESCE(json_group_array(t.name) FILTER (WHERE t.name IS NOT NULL), '[]') AS tag_names_json
FROM repositories r
LEFT JOIN annotations a ON a.repo_id = r.id AND a.account_id = r.account_id
LEFT JOIN repo_readmes rr ON rr.repo_id = r.id
LEFT JOIN repo_ai_documents ai ON ai.repo_id = r.id
LEFT JOIN repo_tags rt ON rt.repo_id = r.id
LEFT JOIN tags t ON t.id = rt.tag_id AND t.account_id = r.account_id
WHERE r.sync_status = 'active' {account_filter}
GROUP BY r.id
ORDER BY r.starred_at DESC
"#
    );
    query_rows(
        db,
        &sql,
        params_from_iter(account_id),
        "SQLite 搜索数据解析失败",
        |row| {
            Ok(SearchRepositoryRow {
                id: row.get("id")?,
                account_id: row.get("account_id")?,
                owner: row.get("owner")?,
                name: row.get("name")?,
                full_name: row.get("full_name")?,
                description: row.get("description")?,
                language: row.get("language")?,
                topics_json: row.get("topics_json")?,
                html_url: row.get("html_url")?,
                stars_count: row.get("stars_count")?,
                forks_count: row.get("forks_count")?,
                starred_at: row.get("starred_at")?,
                pushed_at: row.get("pushed_at")?,
                has_readme: row.get("has_readme")?,
                note_markdown: row.get("note_markdown")?,
                reading_status: row.get("reading_status")?,
                summary_zh: row.get("summary_zh")?,
                keywords_json: row.get("keywords_json")?,
                suggested_tags_json: row.get("suggested_tags_json")?,
                readme_excerpt: row.get("readme_excerpt")?,
                tag_names_json: row.get("tag_names_json")?,
            })
        },
    )
}
