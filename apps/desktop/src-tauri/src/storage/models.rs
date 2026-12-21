use crate::github::GitHubRepositoryRecommendation;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Deserialize)]
pub struct StoredRepository {
    pub id: String,
    pub full_name: String,
}

pub struct RepositoryAiSource {
    pub id: String,
    pub account_id: String,
    pub full_name: String,
    pub description: Option<String>,
    pub readme: Option<RepositoryReadmeView>,
}

pub struct RepositoryTaggingSource {
    pub full_name: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub topics: Vec<String>,
    pub ai_summary: Option<String>,
    pub suggested_tags: Vec<String>,
    pub stars_count: u64,
}

pub struct AiTagAssignment {
    pub tag_name: String,
    pub color: Option<String>,
    pub repository_full_names: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubRecommendationCandidateState {
    pub id: String,
    pub full_name: String,
    pub status: String,
}

pub struct GithubRecommendationCandidateList {
    pub rationale_zh: String,
    pub queries: Vec<String>,
    pub repositories: Vec<GitHubRepositoryRecommendation>,
    pub total_count: usize,
    pub limit: usize,
    pub offset: usize,
    pub categories: Vec<GithubRecommendationCategoryCount>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubRecommendationCategoryCount {
    pub value: String,
    pub label: String,
    pub count: usize,
}

pub struct GithubRecommendationCachedTranslation {
    pub markdown_zh: String,
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub source_char_count: usize,
    pub translated_char_count: usize,
    pub is_truncated: bool,
}

pub struct GithubRankingCacheEntry {
    pub payload_json: String,
    pub fetched_at: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyAiTagAssignmentsSummary {
    pub tag_count: usize,
    pub linked_count: usize,
    pub skipped_repository_count: usize,
    pub failed_batch_count: usize,
    pub failures: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationSnapshot {
    pub schema_version: u8,
    pub exported_at: String,
    pub account_id: String,
    pub tags: Vec<AnnotationSnapshotTag>,
    pub repositories: Vec<AnnotationSnapshotRepository>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryLibrarySnapshot {
    pub schema_version: u8,
    pub exported_at: String,
    pub account_id: String,
    pub tags: Vec<AnnotationSnapshotTag>,
    pub repositories: Vec<RepositoryLibrarySnapshotRepository>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationSnapshotTag {
    pub name: String,
    pub color: Option<String>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationSnapshotRepository {
    pub repository_id: String,
    pub full_name: String,
    pub note_markdown: String,
    pub read_status: String,
    pub tag_names: Vec<String>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryLibrarySnapshotRepository {
    /// 可选十进制字符串，旧版 v1 不含该字段。导入时使用本机账号重新构造主键。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github_repository_id: Option<String>,
    pub full_name: String,
    pub owner: String,
    pub name: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub topics: Vec<String>,
    pub html_url: String,
    pub stars_count: u64,
    pub forks_count: u64,
    pub starred_at: String,
    pub pushed_at: Option<String>,
    pub note_markdown: String,
    pub read_status: String,
    pub tag_names: Vec<String>,
}

pub struct AnnotationImportSummary {
    pub tag_count: usize,
    pub repository_count: usize,
    pub skipped_repository_count: usize,
}

pub struct RepositoryLibraryImportSummary {
    pub tag_count: usize,
    pub repository_count: usize,
    pub created_repository_count: usize,
    pub updated_repository_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryListPage {
    pub items: Vec<RepositoryListItem>,
    pub total_count: usize,
    pub limit: usize,
    pub offset: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryFilterCounts {
    pub total_count: usize,
    pub language_counts: HashMap<String, usize>,
    pub tag_counts: HashMap<String, usize>,
}

pub struct RepositoryListFilters<'a> {
    pub account_id: Option<&'a str>,
    pub keyword: Option<&'a str>,
    pub language: Option<&'a str>,
    pub tag_id: Option<&'a str>,
    pub reading_status: Option<&'a str>,
}

/// 保存仓库 AI 文档所需的完整字段。
pub(crate) struct RepositoryAiDocumentInput<'a> {
    pub(crate) repository_id: &'a str,
    pub(crate) summary_zh: &'a str,
    pub(crate) readme_zh: Option<&'a str>,
    pub(crate) keywords: &'a [String],
    pub(crate) suggested_tags: &'a [String],
    pub(crate) model: &'a str,
    pub(crate) prompt_version: &'a str,
    pub(crate) source_hash: &'a str,
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryListItem {
    pub id: String,
    pub account_id: String,
    pub owner: String,
    pub name: String,
    pub full_name: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub topics: Vec<String>,
    pub html_url: String,
    pub stars_count: u64,
    pub forks_count: u64,
    pub starred_at: String,
    pub pushed_at: Option<String>,
    pub reading_status: String,
    pub has_readme: bool,
    pub ai_summary: Option<String>,
    pub ai_keywords: Vec<String>,
    pub suggested_tags: Vec<String>,
    pub tag_ids: Vec<String>,
    pub tag_names: Vec<String>,
    pub ai_generated_at: Option<String>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TagItem {
    pub id: String,
    pub account_id: String,
    pub name: String,
    pub color: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryAnnotationView {
    pub repository_id: String,
    pub account_id: String,
    pub note_markdown: String,
    pub reading_status: String,
    pub tags: Vec<TagItem>,
    pub updated_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryDetailView {
    pub repository_id: String,
    pub account_id: String,
    pub readme: Option<RepositoryReadmeView>,
    pub ai_document: Option<RepositoryAiDocumentView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryReadmeView {
    pub raw_markdown: String,
    pub content_hash: String,
    pub source_path: String,
    pub fetched_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryAiDocumentView {
    pub summary_zh: String,
    pub readme_zh: Option<String>,
    pub keywords: Vec<String>,
    pub suggested_tags: Vec<String>,
    pub model: String,
    pub prompt_version: String,
    pub source_hash: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub generated_at: String,
}

#[derive(Debug, Clone)]
pub struct VectorIndexCandidate {
    pub account_id: String,
    pub repo_id: String,
    pub full_name: String,
    pub source_hash: String,
    pub knowledge_text: String,
    pub existing_source_hash: Option<String>,
}

#[derive(Debug, Clone)]
pub struct StoredRepositoryEmbedding {
    pub account_id: String,
    pub repo_id: String,
    pub source_hash: String,
    pub model: String,
    pub vector: Vec<f32>,
}

pub struct RepositoryEmbeddingState {
    pub count: usize,
    pub fingerprint: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardStatsData {
    pub total_repos: usize,
    pub total_stars: u64,
    pub total_readmes: usize,
    pub total_ai_summaries: usize,
    pub total_ai_input_tokens: u64,
    pub total_ai_output_tokens: u64,
    pub total_tags: usize,
    pub total_notes: usize,
    pub language_distribution: Vec<LanguageDistributionItem>,
    pub recent_repos: Vec<RepositoryListItem>,
    pub last_sync_at: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageDistributionItem {
    pub language: String,
    pub count: usize,
    pub percentage: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagNetworkData {
    pub nodes: Vec<TagNetworkNode>,
    pub edges: Vec<TagNetworkEdge>,
    pub total_repos: usize,
    pub total_tags: usize,
    pub total_links: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagNetworkNode {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub repo_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagNetworkEdge {
    pub source: String,
    pub target: String,
    pub weight: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStatsData {
    pub total_stars: u64,
    pub total_notes: usize,
    pub total_ai_words: usize,
    pub total_ai_input_tokens: u64,
    pub total_ai_output_tokens: u64,
    pub language_breakdown: Vec<LanguageBreakdownItem>,
    pub monthly_trend: Vec<MonthlyTrendItem>,
    pub recent_repos: Vec<RepositoryListItem>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSearchResponseData {
    pub query: String,
    pub mode: String,
    pub results: Vec<AiSearchResultData>,
    pub total_count: usize,
    pub context_queries_used: Vec<String>,
    pub context_applied: bool,
    pub ai_enhanced: bool,
    pub ai_query: Option<String>,
    pub ai_rationale_zh: Option<String>,
    pub ai_error: Option<String>,
    pub answer_zh: Option<String>,
    pub retrieval_mode: String,
    pub vector_applied: bool,
    pub vector_error: Option<String>,
}

#[derive(Clone)]
pub struct AiSearchMetadata {
    pub original_query: String,
    pub ai_enhanced: bool,
    pub ai_query: Option<String>,
    pub ai_rationale_zh: Option<String>,
    pub ai_error: Option<String>,
}

pub struct RepositorySearchOptions<'a> {
    pub query: &'a str,
    pub context_queries: &'a [String],
    pub context_repository_ids: &'a [String],
    pub limit: usize,
    pub offset: usize,
    pub max_results: usize,
    pub candidate_limit: Option<usize>,
    pub account_id: Option<&'a str>,
    pub vector_scores: &'a HashMap<String, f64>,
    pub vector_error: Option<String>,
    pub metadata: Option<AiSearchMetadata>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSearchResultData {
    pub repository: RepositoryListItem,
    pub score: f64,
    pub explanation_zh: String,
    pub reasons: Vec<SearchMatchReasonData>,
    pub citations: Vec<SearchCitationData>,
    pub keywords: Vec<String>,
    pub ai_summary: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatchReasonData {
    pub label: String,
    pub detail: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchCitationData {
    pub title: String,
    pub snippet: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageBreakdownItem {
    pub language: String,
    pub count: usize,
    pub percentage: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyTrendItem {
    pub month: String,
    pub count: usize,
}
