//! SQLite 列使用原生类型；仅数据库内声明为 JSON 的业务字段留给读模型解析。

pub(super) struct RecommendationCandidateDetailRow {
    pub(super) id: String,
    pub(super) full_name: String,
    pub(super) description: Option<String>,
    pub(super) language: Option<String>,
    pub(super) topics_json: String,
    pub(super) html_url: String,
    pub(super) stars_count: u64,
    pub(super) forks_count: u64,
    pub(super) pushed_at: Option<String>,
    pub(super) status: String,
    pub(super) updated_at: String,
    pub(super) rationale_zh: Option<String>,
    pub(super) queries_json: String,
    pub(super) candidate_category: String,
}

pub(super) struct RepositoryListRow {
    pub(super) id: String,
    pub(super) account_id: String,
    pub(super) owner: String,
    pub(super) name: String,
    pub(super) full_name: String,
    pub(super) description: Option<String>,
    pub(super) language: Option<String>,
    pub(super) topics_json: String,
    pub(super) html_url: String,
    pub(super) stars_count: u64,
    pub(super) forks_count: u64,
    pub(super) starred_at: String,
    pub(super) pushed_at: Option<String>,
    pub(super) reading_status: String,
    pub(super) has_readme: u8,
    pub(super) ai_summary: Option<String>,
    pub(super) ai_keywords_json: Option<String>,
    pub(super) suggested_tags_json: Option<String>,
    pub(super) tag_ids_json: String,
    pub(super) tag_names_json: String,
    pub(super) ai_generated_at: Option<String>,
}

pub(super) struct AnnotationRow {
    pub(super) repository_id: String,
    pub(super) account_id: String,
    pub(super) note_markdown: String,
    pub(super) reading_status: String,
    pub(super) updated_at: String,
}

pub(super) struct RepositoryAiDocumentRow {
    pub(super) summary_zh: String,
    pub(super) readme_zh: Option<String>,
    pub(super) keywords_json: String,
    pub(super) suggested_tags_json: String,
    pub(super) model: String,
    pub(super) prompt_version: String,
    pub(super) source_hash: String,
    pub(super) input_tokens: u64,
    pub(super) output_tokens: u64,
    pub(super) generated_at: String,
}

pub(super) struct RepositoryAiSourceRow {
    pub(super) id: String,
    pub(super) account_id: String,
    pub(super) full_name: String,
    pub(super) description: Option<String>,
}

pub(super) struct RepositoryTaggingSourceRow {
    pub(super) full_name: String,
    pub(super) description: Option<String>,
    pub(super) language: Option<String>,
    pub(super) topics_json: String,
    pub(super) stars_count: u64,
    pub(super) ai_summary: Option<String>,
    pub(super) suggested_tags_json: Option<String>,
}

pub(super) struct SearchRepositoryRow {
    pub(super) id: String,
    pub(super) account_id: String,
    pub(super) owner: String,
    pub(super) name: String,
    pub(super) full_name: String,
    pub(super) description: Option<String>,
    pub(super) language: Option<String>,
    pub(super) topics_json: String,
    pub(super) html_url: String,
    pub(super) stars_count: u64,
    pub(super) forks_count: u64,
    pub(super) starred_at: String,
    pub(super) pushed_at: Option<String>,
    pub(super) has_readme: u8,
    pub(super) note_markdown: Option<String>,
    pub(super) reading_status: String,
    pub(super) summary_zh: Option<String>,
    pub(super) keywords_json: Option<String>,
    pub(super) suggested_tags_json: Option<String>,
    pub(super) readme_excerpt: Option<String>,
    pub(super) tag_names_json: String,
}

pub(super) struct VectorIndexCandidateRow {
    pub(super) account_id: String,
    pub(super) repo_id: String,
    pub(super) full_name: String,
    pub(super) description: Option<String>,
    pub(super) language: Option<String>,
    pub(super) topics_json: String,
    pub(super) summary_zh: Option<String>,
    pub(super) keywords_json: Option<String>,
    pub(super) suggested_tags_json: Option<String>,
    pub(super) readme_excerpt: Option<String>,
    pub(super) tag_names_json: String,
    pub(super) existing_source_hash: Option<String>,
}

pub(super) struct StoredRepositoryEmbeddingRow {
    pub(super) account_id: String,
    pub(super) repo_id: String,
    pub(super) source_hash: String,
    pub(super) model: String,
    pub(super) vector_json: String,
}

pub(super) struct StoredRepositoryEmbeddingSourceRow {
    pub(super) repo_id: String,
    pub(super) source_hash: String,
}
