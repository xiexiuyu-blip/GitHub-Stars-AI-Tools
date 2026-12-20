mod ai;
mod auth;
mod backup;
mod capture;
mod capture_source;
mod card_handler;
mod card_pipeline;
mod card_view;
mod commands;
mod community;
mod db;
mod dev_guard;
mod discover;
mod discover_feeds;
mod durable_followups;
mod embedding;
mod embedding_state;
mod github;
mod inbox_fetch;
mod inbox_identity;
mod inbox_view;
mod item_commands;
mod jobs;
mod library;
mod library_view;
mod local_api;
mod local_captures;
mod local_scan;
mod macos_notice;
mod mcp_setup;
mod pack_guard;
mod packs;
mod ranking_query;
mod rankings_live;
mod readme_follow;
mod repo_facts;
mod repository_snapshot;
mod scenarios;
mod solve;
mod solve_rerank;
mod spend_contract;
mod spend_guard;
mod spend_settlement;
mod storage;
#[cfg(test)]
mod test_scratch;
mod v2_ops;
mod vector_index;
mod web_fetch;

use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, OnceLock,
    },
    thread,
    time::Duration,
};
use storage::AppStorage;
use tauri::{Emitter, Manager};

const SYNC_SCENARIOS_CHANGED_EVENT: &str = "sync-scenarios-changed";
const TASK_PROGRESS_EVENT: &str = "task-progress";
const AI_STREAM_EVENT: &str = "ai-stream";
const APP_DISPLAY_NAME: &str = "Fox Stars Lab";
const APP_BUNDLE_NAME: &str = "Fox Stars Lab.app";
const APP_DMG_FILE_PATTERN: &str = "Fox-Stars-Lab_<version>.dmg";
const APP_REPOSITORY_URL: &str =
    "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/tree/fox-product-lab";
const APP_UPDATE_ENDPOINT: &str =
    "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/latest/download/latest.json";
const EMBEDDING_RUNTIME_EVENT: &str = "embedding-runtime-status";
const README_FETCH_CONCURRENCY: usize = 6;
const GITHUB_RECOMMENDATION_REFERENCE_LIMIT: usize = 8;
const AI_SEARCH_CANDIDATE_LIMIT: usize = 30;
const AI_SEARCH_FINAL_LIMIT: usize = 10;
const DEFAULT_OPENAI_EMBEDDING_BASE_URL: &str = "https://api.openai.com/v1";
const EMBEDDING_API_KEY_ACCOUNT: &str = "embedding-api-key:openai-compatible";
const AI_API_KEY_PROVIDER_ACCOUNTS: &[&str] = &[
    "ai-api-key:openai",
    "ai-api-key:openai-compatible",
    "ai-api-key:anthropic",
];
const APP_SETTINGS_FILE: &str = "fox-stars-lab.settings.json";
const GITHUB_AUTH_STATE_TOTAL_TIMEOUT_SECONDS: u64 = 25;
const GITHUB_CONNECT_TOTAL_TIMEOUT_SECONDS: u64 = 25;
static BACKGROUND_TASK_QUEUE: OnceLock<(Mutex<BackgroundTaskQueueState>, Condvar)> =
    OnceLock::new();
static EMBEDDING_MAINTENANCE_WAKE: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();

#[derive(Deserialize, Serialize)]
struct StoredEmbeddingApiCredential {
    scope: String,
    api_key: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BackendStatus {
    backend: &'static str,
    storage: &'static str,
    worker: &'static str,
    provider: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppIdentity {
    display_name: String,
    bundle_identifier: String,
    app_bundle_name: &'static str,
    dmg_file_pattern: &'static str,
    data_dir: String,
    config_dir: String,
    database_file: &'static str,
    database_path: String,
    settings_file: &'static str,
    settings_path: String,
    credential_service: String,
    annotation_gist_file: &'static str,
    update_endpoint: &'static str,
    repository_url: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StarSyncSummary {
    account_id: String,
    scenarios_changed: bool,
    account_login: String,
    active_count: usize,
    created_count: usize,
    updated_count: usize,
    removed_count: usize,
    scanned_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadmeFetchSummary {
    total_count: usize,
    fetched_count: usize,
    skipped_count: usize,
    missing_count: usize,
    failed_count: usize,
    failures: Vec<ReadmeFetchFailure>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadmeFetchFailure {
    repository_id: String,
    full_name: String,
    error: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchReadmesRequest {
    only_missing: Option<bool>,
    repository_ids: Option<Vec<String>>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct StarSyncCommit {
    request_id: u32,
    account_id: String,
    created_count: usize,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TaskProgressEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    sync_commit: Option<StarSyncCommit>,
    task_id: &'static str,
    task_type: &'static str,
    status: &'static str,
    stage: &'static str,
    current: usize,
    total: usize,
    message: String,
    repository_name: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct AiStreamEvent {
    request_id: String,
    task_type: &'static str,
    stage: String,
    status: String,
    delta: Option<String>,
    text: Option<String>,
    message: Option<String>,
    repository_id: Option<String>,
    created_at: String,
}

impl TaskProgressEvent {
    fn running(
        task_id: &'static str,
        task_type: &'static str,
        stage: &'static str,
        current: usize,
        total: usize,
        message: impl Into<String>,
        repository_name: Option<String>,
    ) -> Self {
        Self {
            sync_commit: None,
            task_id,
            task_type,
            status: "running",
            stage,
            current,
            total,
            message: message.into(),
            repository_name,
        }
    }

    fn succeeded(
        task_id: &'static str,
        task_type: &'static str,
        current: usize,
        total: usize,
        message: impl Into<String>,
    ) -> Self {
        Self {
            sync_commit: None,
            task_id,
            task_type,
            status: "succeeded",
            stage: "done",
            current,
            total,
            message: message.into(),
            repository_name: None,
        }
    }

    fn partial(
        task_id: &'static str,
        task_type: &'static str,
        current: usize,
        total: usize,
        message: impl Into<String>,
    ) -> Self {
        Self {
            sync_commit: None,
            task_id,
            task_type,
            status: "partial",
            stage: "partial-failure",
            current,
            total,
            message: message.into(),
            repository_name: None,
        }
    }

    fn failed(task_id: &'static str, task_type: &'static str, message: impl Into<String>) -> Self {
        Self {
            sync_commit: None,
            task_id,
            task_type,
            status: "failed",
            stage: "error",
            current: 0,
            total: 0,
            message: message.into(),
            repository_name: None,
        }
    }
}

fn emit_task_progress(app_handle: &tauri::AppHandle, payload: TaskProgressEvent) {
    let _ = app_handle.emit(TASK_PROGRESS_EVENT, payload);
}

fn emit_ai_stream(app_handle: &tauri::AppHandle, payload: AiStreamEvent) {
    let _ = app_handle.emit(AI_STREAM_EVENT, payload);
}

fn emit_ai_stream_status(
    app_handle: &tauri::AppHandle,
    request_id: &str,
    task_type: &'static str,
    stage: &str,
    status: &str,
    message: impl Into<String>,
    repository_id: Option<&str>,
) {
    emit_ai_stream(
        app_handle,
        AiStreamEvent {
            request_id: request_id.to_owned(),
            task_type,
            stage: stage.to_owned(),
            status: status.to_owned(),
            delta: None,
            text: None,
            message: Some(message.into()),
            repository_id: repository_id.map(str::to_owned),
            created_at: current_event_timestamp(),
        },
    );
}

fn emit_ai_stream_delta(
    app_handle: &tauri::AppHandle,
    request_id: &str,
    task_type: &'static str,
    stage: &str,
    delta: &str,
    text: &str,
    repository_id: Option<&str>,
) {
    emit_ai_stream(
        app_handle,
        AiStreamEvent {
            request_id: request_id.to_owned(),
            task_type,
            stage: stage.to_owned(),
            status: "delta".to_owned(),
            delta: Some(delta.to_owned()),
            text: Some(text.to_owned()),
            message: None,
            repository_id: repository_id.map(str::to_owned),
            created_at: current_event_timestamp(),
        },
    );
}

fn current_event_timestamp() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

struct BackgroundTaskGuard {
    task_label: &'static str,
    ticket: u64,
}

struct BackgroundTaskQueueState {
    running_task_label: Option<&'static str>,
    next_ticket: u64,
    serving_ticket: u64,
}

impl Drop for BackgroundTaskGuard {
    fn drop(&mut self) {
        let (queue, notifier) = background_task_queue();
        if let Ok(mut state) = queue.lock() {
            if state.running_task_label == Some(self.task_label)
                && state.serving_ticket == self.ticket
            {
                state.running_task_label = None;
                state.serving_ticket = state.serving_ticket.saturating_add(1);
                notifier.notify_all();
            }
        }
    }
}

fn background_task_queue() -> &'static (Mutex<BackgroundTaskQueueState>, Condvar) {
    BACKGROUND_TASK_QUEUE.get_or_init(|| {
        (
            Mutex::new(BackgroundTaskQueueState {
                running_task_label: None,
                next_ticket: 0,
                serving_ticket: 0,
            }),
            Condvar::new(),
        )
    })
}

fn acquire_background_task(task_label: &'static str) -> Result<BackgroundTaskGuard, String> {
    let (queue, notifier) = background_task_queue();
    let mut state = queue
        .lock()
        .map_err(|_| "后台任务状态异常，请重启应用后重试".to_owned())?;
    let ticket = state.next_ticket;
    state.next_ticket = state.next_ticket.saturating_add(1);

    while state.serving_ticket != ticket || state.running_task_label.is_some() {
        state = notifier
            .wait(state)
            .map_err(|_| "后台任务状态异常，请重启应用后重试".to_owned())?;
    }

    state.running_task_label = Some(task_label);
    Ok(BackgroundTaskGuard { task_label, ticket })
}

async fn run_background_task<T, F>(task_label: &'static str, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let guard = acquire_background_task(task_label)?;
        let _guard = guard;
        operation()
    })
    .await
    .map_err(|error| format!("{task_label}后台任务执行失败：{error}"))?
}

async fn run_background_task_with_failure_progress<T, F>(
    task_label: &'static str,
    app_handle: tauri::AppHandle,
    task_id: &'static str,
    task_type: &'static str,
    operation: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            task_id,
            task_type,
            "queue",
            0,
            0,
            format!("{task_label}已加入后台任务队列，正在等待执行"),
            None,
        ),
    );

    match run_background_task(task_label, operation).await {
        Ok(output) => {
            notify_embedding_maintenance();
            Ok(output)
        }
        Err(error) => {
            emit_task_progress(
                &app_handle,
                TaskProgressEvent::failed(task_id, task_type, error.clone()),
            );
            Err(error)
        }
    }
}

async fn run_immediate_blocking_task_with_failure_progress<T, F>(
    task_label: &'static str,
    app_handle: tauri::AppHandle,
    task_id: &'static str,
    task_type: &'static str,
    operation: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    match tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|error| format!("{task_label}执行失败：{error}"))?
    {
        Ok(output) => {
            notify_embedding_maintenance();
            Ok(output)
        }
        Err(error) => {
            emit_task_progress(
                &app_handle,
                TaskProgressEvent::failed(task_id, task_type, error.clone()),
            );
            Err(error)
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GistAnnotationExportSummary {
    gist_id: String,
    html_url: String,
    tag_count: usize,
    repository_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GistAnnotationImportSummary {
    tag_count: usize,
    repository_count: usize,
    skipped_repository_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GistRepositoryLibraryExportSummary {
    gist_id: String,
    html_url: String,
    tag_count: usize,
    repository_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GistRepositoryLibraryImportSummary {
    tag_count: usize,
    repository_count: usize,
    created_repository_count: usize,
    updated_repository_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepositoryListRequest {
    #[serde(default)]
    exact_full_name: bool,
    limit: Option<usize>,
    offset: Option<usize>,
    account_id: String,
    keyword: Option<String>,
    language: Option<String>,
    tag_id: Option<String>,
    reading_status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListTagsRequest {
    account_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateTagRequest {
    account_id: String,
    name: String,
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateTagRequest {
    account_id: String,
    tag_id: String,
    name: String,
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeleteTagRequest {
    account_id: String,
    tag_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepositoryAnnotationRequest {
    account_id: String,
    repository_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RepositoryDetailRequest {
    account_id: String,
    repository_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveRepositoryAnnotationRequest {
    account_id: String,
    repository_id: String,
    note_markdown: String,
    reading_status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetRepositoryTagsRequest {
    account_id: String,
    repository_id: String,
    tag_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenerateAiDocumentRequest {
    repository_id: String,
    account_id: Option<String>,
    ai_config: Option<ai::AiRequestConfig>,
    request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchGenerateAiDocumentsRequest {
    ai_config: Option<ai::AiRequestConfig>,
    limit: Option<usize>,
    only_missing: Option<bool>,
    repository_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenerateAiTagNetworkRequest {
    account_id: String,
    ai_config: Option<ai::AiRequestConfig>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TestAiConnectionRequest {
    ai_config: Option<ai::AiRequestConfig>,
    request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiagnoseAiRequest {
    ai_config: Option<ai::AiRequestConfig>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListAiModelsRequest {
    ai_config: Option<ai::AiRequestConfig>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeReadinessCheckRequest {
    ai_config: Option<ai::AiRequestConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeReadinessCheckResult {
    storage: RuntimeReadinessCheckItem,
    settings: RuntimeReadinessCheckItem,
    github: RuntimeReadinessCheckItem,
    stars: RuntimeReadinessCheckItem,
    readme: RuntimeReadinessCheckItem,
    ai: RuntimeReadinessCheckItem,
    /// 已经不检查了：对应的功能在新界面里没有入口，检查它只会白花 AI 费用，所以不再调用 AI，固定是「没检查」。
    /// 字段还留着，是因为设置页（`pages/settings.tsx`）和 `types.ts` 还按这两个键取值；
    /// 那两处去掉这两项之后，这两个字段（和 `readiness_retired`）可以一起删。
    tag_network: RuntimeReadinessCheckItem,
    /// 同上。
    recommendation: RuntimeReadinessCheckItem,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeReadinessCheckItem {
    status: String,
    message: String,
    detail: Option<String>,
    action: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchAiDocumentSummary {
    total_count: usize,
    generated_count: usize,
    skipped_count: usize,
    missing_readme_count: usize,
    failed_count: usize,
    failures: Vec<BatchAiDocumentFailure>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchAiDocumentFailure {
    repository_id: String,
    full_name: String,
    error: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchRepositoriesRequest {
    query: String,
    limit: Option<usize>,
    offset: Option<usize>,
    account_id: String,
    context_queries: Option<Vec<String>>,
    context_repository_ids: Option<Vec<String>>,
    ai_config: Option<ai::AiRequestConfig>,
    embedding_config: Option<ai::EmbeddingRequestConfig>,
    request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TestEmbeddingConnectionRequest {
    embedding_config: ai::EmbeddingRequestConfig,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RebuildVectorIndexRequest {
    account_id: String,
    embedding_config: Option<ai::EmbeddingRequestConfig>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VectorIndexStatusRequest {
    account_id: String,
    embedding_config: Option<ai::EmbeddingRequestConfig>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmbeddingRuntimeRequest {
    account_id: String,
    embedding_config: Option<ai::EmbeddingRequestConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VectorIndexBuildSummary {
    total_count: usize,
    indexed_count: usize,
    restored_count: usize,
    skipped_count: usize,
    failed_count: usize,
    failures: Vec<String>,
    #[serde(skip_serializing)]
    failed_repository_ids: Vec<String>,
}

enum VectorBuildState {
    Restored,
    Indexed,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VectorIndexStatusData {
    enabled: bool,
    model: Option<String>,
    dimensions: Option<usize>,
    sqlite_count: usize,
    zvec_count: usize,
    ready: bool,
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExplainAiSearchTopicRequest {
    topic: String,
    ai_config: ai::AiRequestConfig,
    request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecommendGithubRepositoriesRequest {
    account_id: String,
    repository_ids: Vec<String>,
    ai_config: Option<ai::AiRequestConfig>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListGithubRecommendationCandidatesRequest {
    account_id: String,
    status: Option<String>,
    category: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateGithubRecommendationCandidateRequest {
    account_id: String,
    full_name: String,
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StarGithubRecommendationCandidateRequest {
    account_id: String,
    full_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchGithubRecommendationReadmeRequest {
    account_id: String,
    full_name: String,
    force_refresh: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranslateGithubRecommendationReadmeRequest {
    account_id: String,
    full_name: String,
    ai_config: Option<ai::AiRequestConfig>,
    force_refresh: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListGithubRankingsRequest {
    account_id: String,
    kind: String,
    language: Option<String>,
    page: Option<usize>,
    limit: Option<usize>,
    force_refresh: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListPersonalRankingsRequest {
    account_id: String,
    kind: String,
    language: Option<String>,
    page: Option<usize>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FetchGithubRankingReadmeRequest {
    account_id: String,
    full_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StarGithubRankingRepositoryRequest {
    account_id: String,
    full_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GithubRecommendationResponse {
    rationale_zh: String,
    queries: Vec<String>,
    search_failures: Vec<GithubRecommendationSearchFailure>,
    results: Vec<github::GitHubRepositoryRecommendation>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GithubRecommendationPage {
    rationale_zh: String,
    queries: Vec<String>,
    results: Vec<github::GitHubRepositoryRecommendation>,
    total_count: usize,
    limit: usize,
    offset: usize,
    categories: Vec<storage::GithubRecommendationCategoryCount>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GithubRecommendationReadme {
    full_name: String,
    raw_markdown: String,
    source_path: String,
    fetched_at: String,
    from_cache: bool,
    translation: Option<ai::AiReadmeTranslation>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RankingItem {
    full_name: String,
    description: Option<String>,
    language: Option<String>,
    topics: Vec<String>,
    html_url: String,
    stars_count: u64,
    forks_count: u64,
    pushed_at: Option<String>,
    starred_at: Option<String>,
    is_starred: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct RankingPage {
    kind: String,
    items: Vec<RankingItem>,
    total_count: usize,
    page: usize,
    limit: usize,
    has_more: bool,
    generated_at: String,
    is_stale: bool,
    from_cache: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RankingStarResult {
    full_name: String,
    is_starred: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GithubRecommendationSearchFailure {
    query: String,
    error: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportAnnotationGistRequest {
    gist_id: String,
}

#[tauri::command]
fn get_today_overview(app_handle: tauri::AppHandle) -> Result<library::TodayOverview, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    library::today_overview(storage.database_path())
}

#[tauri::command]
fn list_library_cards(
    app_handle: tauri::AppHandle,
    keyword: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<library::LibraryPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let limit = limit.unwrap_or(50).clamp(1, 200);
    let offset = offset.unwrap_or(0).max(0);
    library::list_library_cards(
        storage.database_path(),
        keyword.as_deref().unwrap_or(""),
        limit,
        offset,
    )
}

#[tauri::command]
fn get_library_item(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<library::LibraryItem, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    library::get_library_item(storage.database_path(), &id)?
        .ok_or_else(|| "没有找到这个条目".to_owned())
}

#[tauri::command]
fn list_library_view(
    app_handle: tauri::AppHandle,
    filters: library_view::LibraryFilters,
) -> Result<library_view::LibraryPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    library_view::list_library_view(storage.database_path(), &filters)
}

#[tauri::command]
fn get_library_detail(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<library_view::LibraryDetail, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    library_view::get_library_detail(storage.database_path(), &id)
}

#[tauri::command]
fn set_library_reading(
    app_handle: tauri::AppHandle,
    ids: Vec<String>,
    group: String,
) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    library_view::set_library_reading(storage.database_path(), &ids, &group)
}

#[tauri::command]
fn get_today_view(app_handle: tauri::AppHandle) -> Result<library_view::TodayView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let now = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|_| "当前时间格式化失败".to_owned())?;
    library_view::get_today_view(storage.database_path(), &now)
}

#[tauri::command]
fn extract_links_from_text(text: String) -> Vec<capture::ExtractedLink> {
    capture::extract_links_from_text(&text)
}

#[tauri::command]
fn get_today_actions(app_handle: tauri::AppHandle) -> Result<v2_ops::TodayActions, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    // 启动时的恢复在 jobs::Worker::start 里做。这里不能再做：它会把正在跑的任务也放回队列。
    v2_ops::today_actions(storage.database_path())
}

#[tauri::command]
fn list_workspace_cards(
    app_handle: tauri::AppHandle,
    keyword: Option<String>,
    language: Option<String>,
    reading: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<v2_ops::WorkspacePage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::list_workspace(
        storage.database_path(),
        keyword.as_deref().unwrap_or(""),
        language.as_deref().unwrap_or(""),
        reading.as_deref().unwrap_or(""),
        limit.unwrap_or(80).clamp(1, 200),
        offset.unwrap_or(0).max(0),
    )
}

#[tauri::command]
fn get_workspace_detail(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<v2_ops::WorkspaceDetail, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::workspace_detail(storage.database_path(), &id)
}

#[tauri::command]
fn search_command_palette(
    app_handle: tauri::AppHandle,
    query: String,
) -> Result<Vec<v2_ops::PaletteHit>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::palette_search(storage.database_path(), &query)
}

#[tauri::command]
fn list_ai_jobs(app_handle: tauri::AppHandle) -> Result<Vec<v2_ops::JobRow>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::list_jobs(storage.database_path(), 40)
}

#[tauri::command]
fn pause_ai_queue(app_handle: tauri::AppHandle) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::set_queue_paused(storage.database_path(), true)
}

#[tauri::command]
fn resume_ai_queue(app_handle: tauri::AppHandle) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::set_queue_paused(storage.database_path(), false)
}

#[tauri::command]
fn retry_failed_ai_jobs(app_handle: tauri::AppHandle) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::retry_failed_jobs(storage.database_path())
}

#[tauri::command]
fn cancel_ai_job(app_handle: tauri::AppHandle, id: String) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::cancel_job(storage.database_path(), &id)
}

#[tauri::command]
fn set_ai_daily_budget(app_handle: tauri::AppHandle, tokens: u64) -> Result<u64, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::set_daily_budget(storage.database_path(), tokens)
}

#[tauri::command]
fn get_ai_queue_status(app_handle: tauri::AppHandle) -> Result<jobs::QueueStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    jobs::queue_status(storage.database_path())
}

#[tauri::command]
fn confirm_library_card(app_handle: tauri::AppHandle, id: String) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    card_handler::confirm_card(storage.database_path(), &id)
}

/// 重新整理这一张。花钱的决定只能由 Fox 本人做：界面先展开确认，确认后带 `confirmed = true`。
/// 只给这一张任务写授权，不看每天额度；暂停或没配置 AI 时拒绝。
#[tauri::command]
fn regenerate_library_card(
    app_handle: tauri::AppHandle,
    id: String,
    confirmed: bool,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let settings = read_app_settings_value(&app_handle)?;
    card_handler::request_regenerate(storage.database_path(), &settings, &id, confirmed)
}

#[tauri::command]
fn get_ai_automation(
    app_handle: tauri::AppHandle,
) -> Result<card_handler::AutomationStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let settings = read_app_settings_value(&app_handle)?;
    card_handler::automation_status(storage.database_path(), &settings)
}

#[tauri::command]
fn set_ai_automation(
    app_handle: tauri::AppHandle,
    daily_budget_tokens: u64,
) -> Result<card_handler::AutomationStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let settings = read_app_settings_value(&app_handle)?;
    card_handler::set_automation_budget(storage.database_path(), &settings, daily_budget_tokens)
}

#[tauri::command]
fn enqueue_cards_now(app_handle: tauri::AppHandle, scope: String) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    card_handler::enqueue_cards_for_scope(storage.database_path(), &scope)
}

/// 开始「全量整理」：这一轮不受每天额度限制（最长 48 小时，整理完自动回到每天额度）。
/// 花钱的决定只能由 Fox 本人做：界面先弹确认，确认后带 `confirmed = true` 调用，没带就拒绝。
#[tauri::command]
fn start_full_scan(
    preview_id: Option<String>,
    app_handle: tauri::AppHandle,
    confirmed: bool,
) -> Result<card_handler::AutomationStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let settings = read_app_settings_value(&app_handle)?;
    card_handler::confirm_scan(
        storage.database_path(),
        &settings,
        confirmed,
        preview_id.as_deref(),
    )
}

#[tauri::command]
fn stop_full_scan(app_handle: tauri::AppHandle) -> Result<card_handler::AutomationStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let settings = read_app_settings_value(&app_handle)?;
    card_handler::stop_full_scan(storage.database_path(), &settings)
}

#[tauri::command]
fn get_local_api_status(app_handle: tauri::AppHandle) -> Result<local_api::LocalApiStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    Ok(local_api::status(storage.database_path()))
}

#[tauri::command]
fn set_local_api_enabled(
    app_handle: tauri::AppHandle,
    enabled: bool,
) -> Result<local_api::LocalApiStatus, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::set_enabled(storage.database_path(), enabled)
}

#[tauri::command]
fn get_local_api_token(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::token(storage.database_path())
        .ok_or_else(|| "还没有令牌，请先开启本地 API".to_owned())
}

#[tauri::command]
fn rotate_local_api_token(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::rotate_token(storage.database_path())
}

/// 没有收集专用令牌时生成一把，方便工具箱直接复制。完整令牌的读取命令不会自动生成。
#[tauri::command]
fn get_local_api_capture_token(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::ensure_capture_token(storage.database_path())
}

#[tauri::command]
fn rotate_local_api_capture_token(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::rotate_capture_token(storage.database_path())
}

#[tauri::command]
fn get_local_api_search_token(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::ensure_search_token(storage.database_path())
}

#[tauri::command]
fn rotate_local_api_search_token(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    local_api::rotate_search_token(storage.database_path())
}

#[tauri::command]
fn export_library_csv(app_handle: tauri::AppHandle, destination: String) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::export_csv(storage.database_path(), std::path::Path::new(&destination))
}

#[tauri::command]
fn prepare_knowledge(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let path = storage.database_path();
    let seeded = v2_ops::seed_taxonomy(path)?;
    let classified = v2_ops::rule_classify(path)?;
    let cards = v2_ops::import_summary_cards(path)?;
    Ok(format!(
        "分类种子 {seeded}，规则归类 {classified}，旧摘要转理解卡 {cards}"
    ))
}

#[tauri::command]
fn commit_capture_batch(
    app_handle: tauri::AppHandle,
    text: String,
    source_context: Option<String>,
) -> Result<v2_ops::CaptureCommit, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::commit_capture(
        storage.database_path(),
        &text,
        source_context.as_deref().unwrap_or(""),
    )
}

#[tauri::command]
fn save_capture_source(
    app_handle: tauri::AppHandle,
    request: capture_source::SourceInput,
) -> Result<capture_source::SavedSource, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::save_source(storage.database_path(), request, "paste_batch")
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_capture_source(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<capture_source::SourceView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::get_source(storage.database_path(), &id)
}

#[tauri::command]
fn save_capture_source_body(
    app_handle: tauri::AppHandle,
    id: String,
    text: String,
) -> Result<capture_source::SourceView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::save_body(storage.database_path(), &id, &text)
}

#[tauri::command]
fn collect_capture_candidates(
    app_handle: tauri::AppHandle,
    id: String,
    urls: Vec<String>,
) -> Result<capture_source::CollectedCandidates, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::collect_candidates(storage.database_path(), &id, &urls)
}

#[tauri::command]
fn preview_capture(
    app_handle: tauri::AppHandle,
    text: String,
) -> Result<inbox_view::CapturePreview, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::preview_capture(storage.database_path(), &text)
}

#[tauri::command]
fn list_inbox(
    app_handle: tauri::AppHandle,
    status: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<inbox_view::InboxPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::list_inbox(storage.database_path(), status.as_deref(), limit, offset)
}

/// 读取收集箱里还没读过的公开链接。不登录、不带令牌，也不在启动时自动跑。
#[tauri::command]
async fn fetch_inbox_pending(
    app_handle: tauri::AppHandle,
    id: Option<String>,
) -> Result<inbox_fetch::FetchSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        inbox_fetch::fetch_pending(
            storage.database_path(),
            &inbox_fetch::SafePageFetcher,
            id.as_deref(),
            20,
        )
    })
    .await
    .map_err(|_| "收集箱读取失败".to_owned())?
}

#[tauri::command]
fn set_inbox_status(
    app_handle: tauri::AppHandle,
    id: String,
    status: String,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::set_inbox_status(storage.database_path(), &id, &status)
}

#[tauri::command]
fn set_inbox_note(app_handle: tauri::AppHandle, id: String, note: String) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::set_inbox_note(storage.database_path(), &id, &note)
}

#[tauri::command]
fn get_graph_overview(app_handle: tauri::AppHandle) -> Result<Vec<v2_ops::CategoryBlock>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::seed_taxonomy(storage.database_path())?;
    v2_ops::rule_classify(storage.database_path())?;
    v2_ops::graph_overview(storage.database_path())
}

#[tauri::command]
fn solve_problem(
    app_handle: tauri::AppHandle,
    question: String,
) -> Result<v2_ops::SolveAnswer, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::solve_problem(storage.database_path(), &question)
}

#[tauri::command]
fn solve_v2(app_handle: tauri::AppHandle, query: String) -> Result<solve::SolveResult, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    solve::solve_query(storage.database_path(), &query)
}

/// 找方案的 AI 精选。本地结果已经先返回；这里最多等 `solve_rerank::WAIT_SECONDS`（95 秒），失败都折成结果里的 status。
/// 95 秒比一次模型请求的时限（`ai::SOLVE_RERANK_TIMEOUT_SECONDS`，90 秒，整个请求合计，不重试）略大：工作线程先自己结束
/// （只剩数据库、钥匙串偶尔的等待可能拖过这 5 秒），这个等待只是兜底，不会再出现「这里已经报超时、后台线程还在悄悄重试、结果进了缓存」。
#[tauri::command]
async fn solve_rerank_v2(
    app_handle: tauri::AppHandle,
    request: solve_rerank::RerankRequest,
) -> Result<solve_rerank::RerankResult, String> {
    let task =
        tauri::async_runtime::spawn_blocking(move || solve_rerank_v2_worker(app_handle, request));
    match tokio::time::timeout(Duration::from_secs(solve_rerank::WAIT_SECONDS), task).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Ok(solve_rerank::RerankResult::failed(
            "AI 精选没成功，这次按本地排序",
        )),
        Err(_) => Ok(solve_rerank::RerankResult::failed(
            "AI 精选超时了，这次按本地排序",
        )),
    }
}

fn solve_rerank_v2_worker(
    app_handle: tauri::AppHandle,
    request: solve_rerank::RerankRequest,
) -> Result<solve_rerank::RerankResult, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let config = match load_card_ai_config(&app_handle) {
        Ok(config) => config,
        Err(_) => {
            return Ok(solve_rerank::RerankResult::skipped(
                "还没配置 AI 服务，这次按本地排序",
            ))
        }
    };
    Ok(solve_rerank::rerank_with(
        storage.database_path(),
        &request,
        &config.model,
        |prompt| ai::complete_solve_rerank(&config, prompt),
    ))
}

#[tauri::command]
fn create_reference_pack(
    app_handle: tauri::AppHandle,
    title: String,
    problem: String,
    question: String,
    format: Option<String>,
) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let answer = v2_ops::solve_problem(storage.database_path(), &question)?;
    let markdown = v2_ops::render_pack(&title, &problem, &answer.owned);
    let content = match format.as_deref().unwrap_or("markdown") {
        "json" => serde_json::json!({
            "title": title,
            "problem": problem,
            "owned": answer.owned,
            "instruction": "只使用列出的仓库和原文摘要，不要补充未给出的安装步骤。"
        })
        .to_string(),
        "agents" => format!("# AGENTS.md\n\n只使用下面列出的仓库和原文摘要，不要补充未给出的安装步骤。\n\n{markdown}"),
        _ => markdown.clone(),
    };
    let id = v2_ops::save_pack(storage.database_path(), &title, &problem, &markdown)?;
    Ok(format!("{id}\n\n{content}"))
}

fn open_pack_database(app_handle: &tauri::AppHandle) -> Result<rusqlite::Connection, String> {
    let storage = AppStorage::from_app_handle(app_handle)?;
    let connection = rusqlite::Connection::open_with_flags(
        storage.database_path(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|error| format!("数据库打开失败：{error}"))?;
    connection
        .busy_timeout(Duration::from_millis(5000))
        .map_err(|error| format!("数据库参数设置失败：{error}"))?;
    Ok(connection)
}

#[tauri::command]
fn build_reference_pack_v2(
    app_handle: tauri::AppHandle,
    request: packs::PackRequest,
    format: packs::PackFormat,
    generated_on: Option<String>,
) -> Result<packs::PackOutput, String> {
    let connection = open_pack_database(&app_handle)?;
    let generated_on = packs::resolve_generated_on(generated_on.as_deref());
    packs::build_pack(&connection, &request, format, &generated_on)
}

#[tauri::command]
fn copy_item_for_codex(
    app_handle: tauri::AppHandle,
    repo_id: String,
    problem: Option<String>,
) -> Result<String, String> {
    let connection = open_pack_database(&app_handle)?;
    packs::render_item_for_codex_with(&connection, &repo_id, problem.as_deref())
}

#[tauri::command]
fn create_dev_backup(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let backup_dir = storage
        .database_path()
        .parent()
        .unwrap_or(storage.database_path())
        .join("backups");
    let path = v2_ops::backup_database_file(storage.database_path(), &backup_dir)?;
    Ok(path.display().to_string())
}

fn backup_locations(
    app_handle: &tauri::AppHandle,
) -> Result<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf), String> {
    let storage = AppStorage::from_app_handle(app_handle)?;
    let database_path = storage.database_path().to_path_buf();
    let data_dir = database_path
        .parent()
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| "数据库路径没有父目录".to_owned())?;
    Ok((data_dir.clone(), data_dir.join("backups"), database_path))
}

fn app_max_schema_version() -> Result<u32, String> {
    db::migrations::latest_migration()
        .version
        .parse()
        .map_err(|_| "读不出本应用的迁移版本".to_owned())
}

fn delete_expired_backups(backups_dir: &Path) {
    let now = time::OffsetDateTime::now_utc();
    for file_name in backup::plan_retention(&backup::list_backups(backups_dir), now) {
        if file_name.contains('/') || file_name.contains('\\') || file_name.contains("..") {
            continue;
        }
        let path = backups_dir.join(&file_name);
        if path.is_file() {
            if let Err(error) = fs::remove_file(&path) {
                eprintln!("清理旧自动备份失败：{file_name}：{error}");
            }
        }
    }
}

#[tauri::command]
fn list_backups(app_handle: tauri::AppHandle) -> Result<Vec<backup::BackupInfo>, String> {
    let (_data_dir, backups_dir, _database_path) = backup_locations(&app_handle)?;
    Ok(backup::list_backups(&backups_dir))
}

#[tauri::command]
fn create_backup_now(app_handle: tauri::AppHandle) -> Result<backup::BackupInfo, String> {
    let (_data_dir, backups_dir, database_path) = backup_locations(&app_handle)?;
    let info = backup::create_backup(&database_path, &backups_dir, backup::BackupKind::Manual)?;
    delete_expired_backups(&backups_dir);
    Ok(info)
}

#[tauri::command]
fn request_restore_backup(app_handle: tauri::AppHandle, file_name: String) -> Result<(), String> {
    let (data_dir, backups_dir, _database_path) = backup_locations(&app_handle)?;
    backup::request_restore(
        &data_dir,
        &backups_dir,
        &file_name,
        app_max_schema_version()?,
    )
}

#[tauri::command]
fn get_backup_status(app_handle: tauri::AppHandle) -> Result<backup::BackupStatus, String> {
    let (data_dir, backups_dir, _database_path) = backup_locations(&app_handle)?;
    Ok(backup::backup_status(
        &data_dir,
        &backups_dir,
        time::OffsetDateTime::now_utc(),
    ))
}

const AUTO_BACKUP_INITIAL_DELAY: Duration = Duration::from_secs(60);
const AUTO_BACKUP_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

fn run_auto_backup_once(app_handle: &tauri::AppHandle) -> Result<(), String> {
    let (data_dir, backups_dir, database_path) = backup_locations(app_handle)?;
    if !database_path.is_file() {
        return Err("数据库文件还不存在，这次自动备份已跳过".to_owned());
    }
    let now = time::OffsetDateTime::now_utc();
    let last_auto = backup::backup_status(&data_dir, &backups_dir, now)
        .last_auto_at
        .as_deref()
        .and_then(backup::parse_rfc3339);
    if !backup::auto_backup_due(last_auto, now) {
        return Ok(());
    }
    backup::create_backup(&database_path, &backups_dir, backup::BackupKind::Auto)?;
    delete_expired_backups(&backups_dir);
    Ok(())
}

fn start_auto_backup(app_handle: tauri::AppHandle) {
    thread::spawn(move || {
        thread::sleep(AUTO_BACKUP_INITIAL_DELAY);
        loop {
            if let Err(error) = run_auto_backup_once(&app_handle) {
                eprintln!("自动备份失败：{error}");
            }
            thread::sleep(AUTO_BACKUP_INTERVAL);
        }
    });
}

fn apply_pending_restore_at_startup(
    app: &tauri::AppHandle,
) -> Result<bool, Box<dyn std::error::Error>> {
    let data_dir = app.path().app_data_dir().map_err(|error| {
        format!("应用数据目录解析失败，已停止启动，避免在恢复前误开数据库：{error}")
    })?;
    dev_guard::refuse_if_production_data_dir(
        cfg!(debug_assertions),
        app.config().identifier.as_str(),
        &data_dir,
    )?;
    let backups_dir = data_dir.join("backups");
    let database_path = data_dir.join(storage::SQLITE_DATABASE_FILE_NAME);
    if let Some(report) = backup::apply_pending_restore(&data_dir, &backups_dir, || {
        let control_path = jobs::queue_control_path(&database_path);
        jobs::reset_spending_authorization(&control_path)?;
        backup::sync_authorization_file(&control_path)
    })? {
        if let Some(error) = &report.error {
            eprintln!("启动恢复没有完成：{error}");
            return Ok(false);
        }
        return Ok(report.ok);
    }
    Ok(true)
}

#[tauri::command]
fn export_library_markdown(
    app_handle: tauri::AppHandle,
    destination: String,
) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::export_markdown(storage.database_path(), std::path::Path::new(&destination))
}

#[tauri::command]
fn log_repository_usage(
    app_handle: tauri::AppHandle,
    entity_id: String,
    verdict: String,
    note: Option<String>,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::log_usage(
        storage.database_path(),
        &entity_id,
        &verdict,
        note.as_deref().unwrap_or(""),
        "ui",
    )
}

#[tauri::command]
fn list_ranking_board(app_handle: tauri::AppHandle) -> Result<Vec<v2_ops::RankingRow>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::list_ranking_board(storage.database_path())
}

#[tauri::command]
fn get_health_summary(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::health_summary(storage.database_path())
}

#[tauri::command]
fn refresh_ranking_sources(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    rankings_live::refresh_default_sources(storage.database_path())
}

#[tauri::command]
fn set_repository_reading_status(
    app_handle: tauri::AppHandle,
    ids: Vec<String>,
    status: String,
) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::set_reading_statuses(storage.database_path(), &ids, &status)
}

#[tauri::command]
fn merge_knowledge_concepts(
    app_handle: tauri::AppHandle,
    source_id: String,
    target_id: String,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::merge_named_concepts(storage.database_path(), &source_id, &target_id)
}

#[tauri::command]
fn search_library_semantic(
    app_handle: tauri::AppHandle,
    query: String,
) -> Result<Vec<v2_ops::SolveHit>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::semantic_search(storage.database_path(), &query)
}

#[tauri::command]
fn enqueue_missing_cards(app_handle: tauri::AppHandle) -> Result<usize, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::enqueue_missing_cards(storage.database_path())
}

#[tauri::command]
fn list_scenarios(app_handle: tauri::AppHandle) -> Result<Vec<scenarios::ScenarioSummary>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    // 只补种子，不在打开列表时做全库归类。
    scenarios::seed_scenarios(storage.database_path())?;
    scenarios::list_scenarios_summary(storage.database_path())
}

#[tauri::command]
fn reclassify_scenarios(app_handle: tauri::AppHandle) -> Result<scenarios::ClassifyStats, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    scenarios::seed_scenarios(storage.database_path())?;
    scenarios::classify_repositories(storage.database_path(), None)
}

#[tauri::command]
fn set_repository_scenario(
    app_handle: tauri::AppHandle,
    repo_id: String,
    scenario_id: String,
    status: String,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    scenarios::set_repository_scenario(storage.database_path(), &repo_id, &scenario_id, &status)
}

#[tauri::command]
fn list_discover(
    app_handle: tauri::AppHandle,
    scenario_id: Option<String>,
) -> Result<discover::DiscoverView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    discover::list_discover_view(storage.database_path(), scenario_id.as_deref())
}

/// 联网刷新使用阻塞请求，整段放进 spawn_blocking，避免卡住界面。
#[tauri::command]
async fn refresh_discover(
    app_handle: tauri::AppHandle,
    scenario_id: String,
) -> Result<discover::DiscoverRefreshReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let token = auth::optional_github_token();
        discover::refresh_discover_with_token(
            &web_fetch::ReqwestFetcher,
            storage.database_path(),
            &scenario_id,
            now,
            token.as_deref(),
        )
    })
    .await
    .map_err(|_| "发现刷新失败".to_owned())?
}

#[tauri::command]
fn list_discover_feed(
    app_handle: tauri::AppHandle,
    feed_id: String,
    language: Option<String>,
) -> Result<discover_feeds::DiscoverFeedView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    discover_feeds::list_discover_feed(storage.database_path(), &feed_id, language.as_deref())
}

#[tauri::command]
async fn refresh_discover_feed(
    app_handle: tauri::AppHandle,
    feed_id: String,
    language: Option<String>,
) -> Result<discover_feeds::DiscoverFeedRefreshReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let token = auth::optional_github_token();
        discover_feeds::refresh_discover_feed_with(
            &web_fetch::ReqwestFetcher,
            storage.database_path(),
            &feed_id,
            language.as_deref(),
            now,
            token.as_deref(),
        )
    })
    .await
    .map_err(|_| "发现榜单刷新失败".to_owned())?
}

#[tauri::command]
async fn search_discover_github(
    app_handle: tauri::AppHandle,
    query: String,
    time_range: Option<String>,
    sort: Option<String>,
    language: Option<String>,
) -> Result<discover_feeds::DiscoverSearchResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let token = auth::optional_github_token();
        discover_feeds::search_discover_github_with(
            &web_fetch::ReqwestFetcher,
            storage.database_path(),
            &query,
            time_range.as_deref(),
            sort.as_deref(),
            language.as_deref(),
            now,
            token.as_deref(),
        )
    })
    .await
    .map_err(|_| "发现搜索失败".to_owned())?
}

/// 社区信息。无论刷不刷新都走 spawn_blocking；不刷新时不会发起请求。
#[tauri::command]
async fn get_repo_community(
    app_handle: tauri::AppHandle,
    id: String,
    refresh: Option<bool>,
) -> Result<community::RepoCommunity, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        community::get_repo_community_with(
            &web_fetch::ReqwestFetcher,
            storage.database_path(),
            &id,
            refresh.unwrap_or(false),
            now,
        )
    })
    .await
    .map_err(|_| "社区信息读取失败".to_owned())?
}

#[tauri::command]
fn get_backend_status() -> BackendStatus {
    BackendStatus {
        backend: "本地服务已就绪",
        storage: "本地数据库已就绪",
        worker: "后台任务队列已就绪",
        provider: "AI 接口已支持 OpenAI 与 Anthropic 协议",
    }
}

#[tauri::command]
fn open_data_directory(app_handle: tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let dir = app_handle
            .path()
            .app_data_dir()
            .map_err(|_| "未找到本机数据目录")?;
        if dir.is_dir()
            && !dir.is_symlink()
            && std::process::Command::new("/usr/bin/open")
                .arg(dir)
                .status()
                .is_ok_and(|s| s.success())
        {
            return Ok(());
        }
    }
    Err("请复制路径手动打开本机数据目录".into())
}

#[tauri::command]
fn get_app_identity(app_handle: tauri::AppHandle) -> Result<AppIdentity, String> {
    let data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|error| format!("应用数据目录解析失败：{error}"))?;
    let config_dir = app_handle
        .path()
        .app_config_dir()
        .map_err(|error| format!("应用配置目录解析失败：{error}"))?;
    let database_path = data_dir.join(storage::SQLITE_DATABASE_FILE_NAME);
    let settings_path = app_settings_path(&app_handle)?;

    let identifier = app_handle.config().identifier.clone();
    let display_name = app_handle
        .config()
        .product_name
        .clone()
        .unwrap_or_else(|| APP_DISPLAY_NAME.to_owned());
    auth::configure_credential_service(&identifier);

    Ok(AppIdentity {
        display_name,
        bundle_identifier: identifier,
        app_bundle_name: APP_BUNDLE_NAME,
        dmg_file_pattern: APP_DMG_FILE_PATTERN,
        data_dir: display_path(&data_dir),
        config_dir: display_path(&config_dir),
        database_file: storage::SQLITE_DATABASE_FILE_NAME,
        database_path: display_path(&database_path),
        settings_file: APP_SETTINGS_FILE,
        settings_path: display_path(&settings_path),
        credential_service: auth::credential_service().to_owned(),
        annotation_gist_file: github::ANNOTATION_GIST_FILE,
        update_endpoint: APP_UPDATE_ENDPOINT,
        repository_url: APP_REPOSITORY_URL,
    })
}

#[tauri::command]
async fn get_github_auth_state(
    app_handle: tauri::AppHandle,
) -> Result<auth::GitHubAuthState, String> {
    let timeout_guard = Arc::new(AtomicBool::new(false));
    let worker_timeout_guard = Arc::clone(&timeout_guard);
    let worker_handle = app_handle.clone();
    let auth_state_task = tauri::async_runtime::spawn_blocking(move || {
        get_github_auth_state_worker(worker_handle, worker_timeout_guard)
    });

    match tokio::time::timeout(
        Duration::from_secs(GITHUB_AUTH_STATE_TOTAL_TIMEOUT_SECONDS),
        auth_state_task,
    )
    .await
    {
        Ok(result) => result.map_err(|error| format!("GitHub 连接状态检查失败：{error}"))?,
        Err(_) => {
            timeout_guard.store(true, Ordering::SeqCst);
            let storage = AppStorage::from_app_handle(&app_handle)?;
            restore_cached_github_auth_state(&storage)
        }
    }
}

fn get_github_auth_state_worker(
    app_handle: tauri::AppHandle,
    timeout_guard: Arc<AtomicBool>,
) -> Result<auth::GitHubAuthState, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let auth_check = auth::get_auth_state_check()?;
    if timeout_guard.load(Ordering::SeqCst) {
        return restore_cached_github_auth_state(&storage);
    }
    if let Some(user) = auth_check.state.user.as_ref() {
        storage.upsert_github_account(user)?;
        return Ok(auth_check.state);
    }
    if !auth_check.state.has_token {
        storage.mark_github_accounts_disconnected()?;
        return Ok(auth_check.state);
    }

    if !auth_check
        .verification_error
        .as_deref()
        .is_some_and(auth::can_restore_cached_user_after_auth_error)
    {
        auth::clear_github_token()?;
        storage.mark_github_accounts_disconnected()?;
        return Ok(auth::GitHubAuthState {
            has_token: false,
            user: None,
        });
    }

    Ok(auth::GitHubAuthState {
        has_token: true,
        user: storage.get_recent_github_account()?,
    })
}

fn restore_cached_github_auth_state(storage: &AppStorage) -> Result<auth::GitHubAuthState, String> {
    let user = storage.get_recent_github_account()?;
    Ok(auth::GitHubAuthState {
        has_token: user.is_some(),
        user,
    })
}

fn verify_github_token_for_required_action(
    storage: &AppStorage,
    token: &str,
) -> Result<auth::GitHubUser, String> {
    match auth::verify_github_token(token) {
        Ok(user) => Ok(user),
        Err(error) => {
            if !auth::can_restore_cached_user_after_auth_error(&error) {
                auth::clear_github_token().map_err(|clear_error| {
                    format!("{error}；本机 GitHub Token 清理失败：{clear_error}")
                })?;
                storage
                    .mark_github_accounts_disconnected()
                    .map_err(|disconnect_error| {
                        format!("{error}；本地账号连接状态更新失败：{disconnect_error}")
                    })?;
            }
            Err(error)
        }
    }
}

#[tauri::command]
async fn save_github_token(
    app_handle: tauri::AppHandle,
    token: String,
) -> Result<auth::GitHubUser, String> {
    let progress_handle = app_handle.clone();
    let timeout_guard = Arc::new(AtomicBool::new(false));
    let worker_timeout_guard = Arc::clone(&timeout_guard);
    emit_task_progress(
        &progress_handle,
        TaskProgressEvent::running(
            "connect-github",
            "auth",
            "auth",
            0,
            2,
            "正在验证 GitHub Token",
            None,
        ),
    );
    let save_task = run_immediate_blocking_task_with_failure_progress(
        "GitHub 连接",
        progress_handle.clone(),
        "connect-github",
        "auth",
        move || save_github_token_worker(app_handle, token, worker_timeout_guard),
    );

    match tokio::time::timeout(
        Duration::from_secs(GITHUB_CONNECT_TOTAL_TIMEOUT_SECONDS),
        save_task,
    )
    .await
    {
        Ok(result) => result,
        Err(_) => {
            timeout_guard.store(true, Ordering::SeqCst);
            let message = "GitHub 连接超时：请检查网络、GitHub Token 是否可用，或确认系统凭据管理器授权弹窗后重试。".to_owned();
            emit_task_progress(
                &progress_handle,
                TaskProgressEvent::failed("connect-github", "auth", message.clone()),
            );
            Err(message)
        }
    }
}

fn save_github_token_worker(
    app_handle: tauri::AppHandle,
    token: String,
    timeout_guard: Arc<AtomicBool>,
) -> Result<auth::GitHubUser, String> {
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "connect-github",
            "auth",
            "auth",
            0,
            2,
            "正在验证 GitHub Token",
            None,
        ),
    );
    let user = auth::save_github_token(token)?;
    if timeout_guard.load(Ordering::SeqCst) {
        return Ok(user);
    }
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "connect-github",
            "auth",
            "save",
            1,
            2,
            "正在写入本地账号缓存",
            None,
        ),
    );
    let storage = AppStorage::from_app_handle(&app_handle)
        .map_err(clear_github_token_after_account_cache_failure)?;
    storage
        .upsert_github_account(&user)
        .map_err(clear_github_token_after_account_cache_failure)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "connect-github",
            "auth",
            2,
            2,
            format!("GitHub 账号 @{} 已连接", user.login),
        ),
    );
    Ok(user)
}

fn clear_github_token_after_account_cache_failure(error: String) -> String {
    match auth::clear_github_token() {
        Ok(()) => format!("GitHub Token 已验证，但本地账号缓存失败，已清理本机凭据：{error}"),
        Err(clear_error) => format!(
            "GitHub Token 已验证，但本地账号缓存失败：{error}；本机凭据清理失败：{clear_error}"
        ),
    }
}

/// 读写钥匙串可能弹出系统授权框，一直等用户输入密码。同步的 Tauri 命令跑在主线程上，
/// 弹框期间整个窗口都卡住（开发版每次重新编译后第一次启动，停在「正在加载本地配置…」的就是它）；
/// 放进 `spawn_blocking`，窗口照常能动，授权框在上面等着，点完再继续。
async fn run_keychain_blocking<T, F>(job: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|error| format!("钥匙串操作没有执行完：{error}"))?
}

#[tauri::command]
async fn clear_github_token(app_handle: tauri::AppHandle) -> Result<(), String> {
    run_keychain_blocking(move || {
        auth::clear_github_token()?;
        let storage = AppStorage::from_app_handle(&app_handle)?;
        storage.mark_github_accounts_disconnected()
    })
    .await
}

#[tauri::command]
async fn has_ai_api_key(provider: String) -> Result<bool, String> {
    run_keychain_blocking(move || has_ai_api_key_blocking(&provider)).await
}

fn has_ai_api_key_blocking(provider: &str) -> Result<bool, String> {
    if provider.trim().eq_ignore_ascii_case("none") {
        return Ok(false);
    }
    let account = ai_api_key_account(provider)?;
    Ok(
        auth::read_secure_password(auth::credential_service(), &account)?
            .as_deref()
            .is_some_and(|api_key| !api_key.trim().is_empty()),
    )
}

#[tauri::command]
async fn save_ai_api_key(provider: String, api_key: String) -> Result<(), String> {
    run_keychain_blocking(move || {
        let account = ai_api_key_account(&provider)?;
        auth::save_secure_password(auth::credential_service(), &account, &api_key)
    })
    .await
}

#[tauri::command]
async fn has_embedding_api_key(provider: String, base_url: Option<String>) -> Result<bool, String> {
    run_keychain_blocking(move || {
        Ok(read_embedding_api_key(&provider, base_url.as_deref())?.is_some())
    })
    .await
}

#[tauri::command]
async fn save_embedding_api_key(
    provider: String,
    base_url: Option<String>,
    api_key: String,
) -> Result<(), String> {
    run_keychain_blocking(move || {
        save_embedding_api_key_blocking(&provider, base_url.as_deref(), &api_key)
    })
    .await
}

fn save_embedding_api_key_blocking(
    provider: &str,
    base_url: Option<&str>,
    api_key: &str,
) -> Result<(), String> {
    let normalized_api_key = api_key.trim();
    if normalized_api_key.is_empty() {
        return auth::delete_secure_password(auth::credential_service(), EMBEDDING_API_KEY_ACCOUNT);
    }
    let credential = StoredEmbeddingApiCredential {
        scope: embedding_api_key_scope(provider, base_url)?,
        api_key: normalized_api_key.to_owned(),
    };
    let serialized = serde_json::to_string(&credential)
        .map_err(|error| format!("Embedding Key 安全记录序列化失败：{error}"))?;
    auth::save_secure_password(
        auth::credential_service(),
        EMBEDDING_API_KEY_ACCOUNT,
        &serialized,
    )
}

#[tauri::command]
async fn clear_embedding_api_key() -> Result<(), String> {
    run_keychain_blocking(|| {
        auth::delete_secure_password(auth::credential_service(), EMBEDDING_API_KEY_ACCOUNT)
    })
    .await
}

fn read_embedding_api_key(
    provider: &str,
    base_url: Option<&str>,
) -> Result<Option<String>, String> {
    let expected_scope = embedding_api_key_scope(provider, base_url)?;
    let Some(serialized) =
        auth::read_secure_password(auth::credential_service(), EMBEDDING_API_KEY_ACCOUNT)?
    else {
        return Ok(None);
    };
    Ok(embedding_api_key_from_serialized(
        &serialized,
        &expected_scope,
    ))
}

fn embedding_api_key_from_serialized(serialized: &str, expected_scope: &str) -> Option<String> {
    let credential = serde_json::from_str::<StoredEmbeddingApiCredential>(serialized).ok()?;
    (credential.scope == expected_scope && !credential.api_key.trim().is_empty())
        .then_some(credential.api_key)
}

fn embedding_api_key_scope(provider: &str, base_url: Option<&str>) -> Result<String, String> {
    let provider = provider.trim().to_ascii_lowercase();
    if !matches!(provider.as_str(), "openai" | "openai-compatible") {
        return Err("Embedding Key 只能保存到 OpenAI 或 OpenAI 兼容接口配置。".to_owned());
    }
    let base_url = base_url
        .map(str::trim)
        .unwrap_or_default()
        .trim_end_matches('/');
    let base_url = if provider == "openai" && base_url.is_empty() {
        DEFAULT_OPENAI_EMBEDDING_BASE_URL
    } else {
        base_url
    };
    Ok(format!("{provider}\n{base_url}"))
}

fn read_ai_api_key_for_provider(provider: &str) -> Result<Option<String>, String> {
    let account = ai_api_key_account(provider)?;
    auth::read_secure_password(auth::credential_service(), &account)
}

fn clear_all_ai_api_keys() -> Result<(), String> {
    for account in AI_API_KEY_PROVIDER_ACCOUNTS {
        auth::delete_secure_password(auth::credential_service(), account)?;
    }
    Ok(())
}

fn ai_api_key_account(provider: &str) -> Result<String, String> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "openai" => Ok("ai-api-key:openai".to_owned()),
        "openai-compatible" => Ok("ai-api-key:openai-compatible".to_owned()),
        "anthropic" => Ok("ai-api-key:anthropic".to_owned()),
        _ => Err("AI Key 只能保存到 OpenAI、OpenAI 兼容接口或 Anthropic 配置。".to_owned()),
    }
}

fn hydrate_ai_request_config(
    app_handle: &tauri::AppHandle,
    config: Option<ai::AiRequestConfig>,
) -> Result<ai::AiRequestConfig, String> {
    let saved_config = load_saved_ai_request_config(app_handle)?;
    let mut config = merge_ai_request_config(config, saved_config.as_ref())?;
    if config.api_key.trim().is_empty() && !config.provider.trim().eq_ignore_ascii_case("none") {
        let can_use_keyless_local_ai = can_use_ai_without_api_key(&config);
        match read_ai_api_key_for_provider(&config.provider) {
            Ok(Some(api_key)) if !api_key.trim().is_empty() => config.api_key = api_key,
            Ok(_) => {}
            Err(_) if can_use_keyless_local_ai => {}
            Err(error) => return Err(error),
        }
    }
    Ok(config)
}

fn hydrate_embedding_request_config(
    app_handle: &tauri::AppHandle,
    config: Option<ai::EmbeddingRequestConfig>,
) -> Result<Option<ai::EmbeddingRequestConfig>, String> {
    let saved_config = load_saved_embedding_request_config(app_handle)?;
    let Some(config) = config.or(saved_config) else {
        return Ok(None);
    };
    if !config.enabled || config.provider.trim().eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    if config
        .provider
        .trim()
        .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
    {
        let mut local = config;
        local.api_key.clear();
        local.base_url = None;
        local.model = embedding::LOCAL_MODEL_ID.to_owned();
        local.dimensions = embedding::LOCAL_DIMENSIONS;
        local.min_score = local.min_score.clamp(0.0, 1.0);
        local.max_results = local.max_results.clamp(1, 10);
        return Ok(Some(local));
    }
    let mut config = config;
    if config.api_key.trim().is_empty() {
        let can_use_keyless_local = config
            .provider
            .trim()
            .eq_ignore_ascii_case("openai-compatible")
            && config.base_url.as_deref().is_some_and(is_local_ai_base_url);
        match read_embedding_api_key(&config.provider, config.base_url.as_deref()) {
            Ok(Some(api_key)) if !api_key.trim().is_empty() => config.api_key = api_key,
            Ok(_) => {}
            Err(_) if can_use_keyless_local => {}
            Err(error) => return Err(error),
        }
    }
    config.max_results = config.max_results.clamp(1, 10);
    config.min_score = config.min_score.clamp(0.0, 1.0);
    Ok(Some(config))
}

fn embedding_storage_model(config: &ai::EmbeddingRequestConfig) -> String {
    embedding::profile_for_config(config).profile_id()
}

fn embedding_storage_version(config: &ai::EmbeddingRequestConfig) -> String {
    embedding::profile_for_config(config).knowledge_text_version
}

fn embedding_display_model(config: &ai::EmbeddingRequestConfig) -> String {
    embedding::profile_for_config(config).model
}

fn can_use_ai_without_api_key(config: &ai::AiRequestConfig) -> bool {
    config
        .provider
        .trim()
        .eq_ignore_ascii_case("openai-compatible")
        && config.base_url.as_deref().is_some_and(is_local_ai_base_url)
}

fn is_local_ai_base_url(base_url: &str) -> bool {
    let normalized = base_url.trim().to_ascii_lowercase();
    let Some(host_with_port) = normalized
        .strip_prefix("http://")
        .or_else(|| normalized.strip_prefix("https://"))
        .and_then(|rest| rest.split(['/', '?', '#']).next())
    else {
        return false;
    };
    if host_with_port.is_empty() || host_with_port.contains('@') {
        return false;
    }

    let host = if let Some(rest) = host_with_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host_with_port.split(':').next().unwrap_or("")
    };

    matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0" | "::1")
}

fn load_saved_ai_request_config(
    app_handle: &tauri::AppHandle,
) -> Result<Option<ai::AiRequestConfig>, String> {
    let settings_path = app_settings_path(app_handle)?;
    if !settings_path.exists() {
        return Ok(None);
    }

    let content =
        fs::read_to_string(settings_path).map_err(|error| format!("应用设置读取失败：{error}"))?;
    let settings = serde_json::from_str::<serde_json::Value>(&content)
        .map_err(|error| format!("应用设置解析失败：{error}"))?;
    Ok(ai_request_config_from_settings_value(&settings))
}

fn load_saved_embedding_request_config(
    app_handle: &tauri::AppHandle,
) -> Result<Option<ai::EmbeddingRequestConfig>, String> {
    let settings_path = app_settings_path(app_handle)?;
    if !settings_path.exists() {
        return Ok(None);
    }
    let content =
        fs::read_to_string(settings_path).map_err(|error| format!("应用设置读取失败：{error}"))?;
    let settings = serde_json::from_str::<serde_json::Value>(&content)
        .map_err(|error| format!("应用设置解析失败：{error}"))?;
    Ok(embedding_request_config_from_settings_value(&settings))
}

fn merge_ai_request_config(
    config: Option<ai::AiRequestConfig>,
    saved_config: Option<&ai::AiRequestConfig>,
) -> Result<ai::AiRequestConfig, String> {
    let Some(mut config) = config.or_else(|| saved_config.cloned()) else {
        return Err("请先在设置中配置 AI 服务".to_owned());
    };
    if config.provider.trim().eq_ignore_ascii_case("none") {
        return Ok(config);
    }

    if let Some(saved_config) = saved_config {
        if config.provider.trim().is_empty() {
            config.provider = saved_config.provider.clone();
        }
        if config.base_url.as_deref().unwrap_or("").trim().is_empty() {
            config.base_url = saved_config.base_url.clone();
        }
        if config.model.trim().is_empty() {
            config.model = saved_config.model.clone();
        }
    }

    Ok(config)
}

/// 理解卡任务被领走时才调用。启动和同步都不走这里，所以不会在启动时读钥匙串。
fn load_card_ai_config(app_handle: &tauri::AppHandle) -> Result<ai::AiRequestConfig, String> {
    let saved = load_saved_ai_request_config(app_handle)?;
    let mut config = merge_ai_request_config(None, saved.as_ref())?;
    if config.provider.trim().is_empty() || config.provider.trim().eq_ignore_ascii_case("none") {
        return Err("请先在设置中配置 AI 服务".to_owned());
    }
    if config.model.trim().is_empty() {
        return Err("请先在设置中配置模型".to_owned());
    }
    if config.api_key.trim().is_empty() && !can_use_ai_without_api_key(&config) {
        match read_ai_api_key_for_provider(&config.provider)? {
            Some(api_key) if !api_key.trim().is_empty() => config.api_key = api_key,
            _ => return Err("还没有保存 AI 密钥".to_owned()),
        }
    }
    Ok(config)
}

fn ai_request_config_from_settings_value(
    settings: &serde_json::Value,
) -> Option<ai::AiRequestConfig> {
    let ai_settings = settings.get("ai")?.as_object()?;
    Some(ai::AiRequestConfig {
        provider: json_string_field(ai_settings, "provider").unwrap_or_else(|| "none".to_owned()),
        api_key: String::new(),
        base_url: json_string_field(ai_settings, "baseUrl")
            .filter(|value| !value.trim().is_empty()),
        model: json_string_field(ai_settings, "model").unwrap_or_default(),
    })
}

fn embedding_request_config_from_settings_value(
    settings: &serde_json::Value,
) -> Option<ai::EmbeddingRequestConfig> {
    let embedding = settings.get("embedding")?.as_object()?;
    let mut provider = json_string_field(embedding, "provider")
        .unwrap_or_else(|| embedding::LOCAL_PROVIDER_ID.to_owned());
    let legacy_disabled = provider.eq_ignore_ascii_case("none");
    if legacy_disabled {
        provider = embedding::LOCAL_PROVIDER_ID.to_owned();
    }
    let enabled = embedding
        .get("enabled")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
        && !legacy_disabled;
    let dimensions = embedding
        .get("dimensions")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or_else(|| {
            if provider.eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID) {
                embedding::LOCAL_DIMENSIONS
            } else {
                1536
            }
        });
    let min_score = embedding
        .get("minScore")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.80) as f32;
    let max_results = embedding
        .get("maxResults")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(8);
    Some(ai::EmbeddingRequestConfig {
        enabled,
        provider,
        download_source: json_string_field(embedding, "downloadSource"),
        api_key: String::new(),
        base_url: json_string_field(embedding, "baseUrl").filter(|value| !value.trim().is_empty()),
        model: json_string_field(embedding, "model").unwrap_or_default(),
        dimensions,
        min_score,
        max_results,
    })
}

fn json_string_field(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<String> {
    object
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .map(str::to_owned)
}

#[tauri::command]
async fn clear_ai_api_key(provider: Option<String>) -> Result<(), String> {
    run_keychain_blocking(move || {
        match provider
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(provider) if !provider.eq_ignore_ascii_case("none") => {
                let account = ai_api_key_account(provider)?;
                auth::delete_secure_password(auth::credential_service(), &account)
            }
            Some(_) => Ok(()),
            None => clear_all_ai_api_keys(),
        }
    })
    .await
}

#[tauri::command]
async fn test_embedding_connection(
    app_handle: tauri::AppHandle,
    request: TestEmbeddingConnectionRequest,
) -> Result<ai::EmbeddingTestResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = hydrate_embedding_request_config(&app_handle, Some(request.embedding_config))?
            .ok_or_else(|| "向量检索尚未启用".to_owned())?;
        let cache_dir = app_handle
            .path()
            .app_cache_dir()
            .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
        let service = embedding::EmbeddingService::new(config, cache_dir);
        service.prepare(&|_| {})?;
        let vector = service.embed_query("GitHub Stars 本地知识库向量检索测试")?;
        Ok(ai::EmbeddingTestResult {
            model: service.descriptor().model,
            dimensions: vector.len(),
        })
    })
    .await
    .map_err(|error| format!("Embedding 配置测试执行失败：{error}"))?
}

fn local_embedding_config() -> ai::EmbeddingRequestConfig {
    ai::EmbeddingRequestConfig {
        enabled: true,
        provider: embedding::LOCAL_PROVIDER_ID.to_owned(),
        download_source: Some(embedding::LOCAL_DOWNLOAD_SOURCE_MODELSCOPE.to_owned()),
        api_key: String::new(),
        base_url: None,
        model: embedding::LOCAL_MODEL_ID.to_owned(),
        dimensions: embedding::LOCAL_DIMENSIONS,
        min_score: 0.80,
        max_results: 8,
    }
}

fn emit_embedding_runtime_status(
    app_handle: &tauri::AppHandle,
    account_id: &str,
    status: embedding::EmbeddingRuntimeStatus,
) -> embedding::EmbeddingRuntimeStatus {
    let status = embedding::set_runtime_status(account_id, status).unwrap_or_else(|_| {
        embedding::EmbeddingRuntimeStatus::local(account_id, "error", "Embedding 状态保存失败")
    });
    let _ = app_handle.emit(EMBEDDING_RUNTIME_EVENT, status.clone());
    status
}

fn read_local_runtime_status(
    app_handle: &tauri::AppHandle,
    account_id: &str,
    enabled: bool,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    if !enabled {
        let cache_dir = app_handle
            .path()
            .app_cache_dir()
            .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
        let model_ready = embedding::local_model_is_ready(&cache_dir);
        let message = if model_ready {
            "本地模型已下载，打开开关即可启用向量检索"
        } else {
            "本地模型尚未下载，启用时会先确认约 490 MB 下载"
        };
        let mut status = embedding::EmbeddingRuntimeStatus::local(account_id, "disabled", message);
        status.enabled = false;
        status.model_ready = model_ready;
        status.cache_bytes = embedding::local_cache_size(&cache_dir);
        return Ok(status);
    }
    let cache_dir = app_handle
        .path()
        .app_cache_dir()
        .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
    let config = local_embedding_config();
    let storage_model = embedding_storage_model(&config);
    let storage_version = embedding_storage_version(&config);
    let storage = AppStorage::from_app_handle(app_handle)?;
    let candidates = storage.list_vector_index_candidates(
        account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    let sqlite_state = storage.get_repository_embedding_state(
        account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    let index = vector_index::ZvecRepositoryIndex::from_app_handle(app_handle)?;
    let zvec_count = index
        .count(account_id, &storage_model, config.dimensions)
        .unwrap_or(0);
    let zvec_fingerprint = index
        .bucket_fingerprint(account_id, &storage_model, config.dimensions)
        .ok()
        .flatten();
    let model_ready = embedding::local_model_is_ready(&cache_dir);
    let index_ready = embedding_snapshot_is_ready(
        candidates.len(),
        sqlite_state.count,
        zvec_count,
        zvec_fingerprint.as_deref(),
        &sqlite_state.fingerprint,
    );
    let ready = model_ready && index_ready;
    let state = if !model_ready {
        "missing"
    } else if ready {
        "ready"
    } else {
        "partial"
    };
    let message = match state {
        "missing" => "本地模型尚未下载，打开开关后即可准备".to_owned(),
        "ready" => format!("本地向量检索可用，共 {zvec_count} 个仓库"),
        _ if sqlite_state.count == 0 => "模型已准备，尚未生成仓库向量".to_owned(),
        _ => "本地向量索引需要增量恢复或重建".to_owned(),
    };
    let mut status = embedding::EmbeddingRuntimeStatus::local(account_id, state, message);
    status.model_ready = model_ready;
    status.cache_bytes = embedding::local_cache_size(&cache_dir);
    status.indexed_count = zvec_count;
    status.total_count = candidates.len();
    Ok(status)
}

fn embedding_snapshot_is_ready(
    candidate_count: usize,
    sqlite_count: usize,
    zvec_count: usize,
    zvec_fingerprint: Option<&str>,
    sqlite_fingerprint: &str,
) -> bool {
    sqlite_count == candidate_count
        && zvec_count == sqlite_count
        && zvec_fingerprint == Some(sqlite_fingerprint)
}

fn run_local_embedding_setup(
    app_handle: tauri::AppHandle,
    account_id: String,
    download_source: Option<String>,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    if account_id.trim().is_empty() {
        return Err("缺少 GitHub 账号编号，无法建立向量索引".to_owned());
    }
    let download_source = embedding::LocalModelDownloadSource::parse(download_source.as_deref())?;
    embedding::begin_runtime_job(&account_id)?;
    let result: Result<embedding::EmbeddingRuntimeStatus, String> = (|| {
        emit_embedding_runtime_status(
            &app_handle,
            &account_id,
            embedding::EmbeddingRuntimeStatus::local(
                &account_id,
                "downloading",
                format!(
                    "正在从 {} 下载本地 Embedding 模型",
                    download_source.display_name()
                ),
            ),
        );
        let cache_dir = app_handle
            .path()
            .app_cache_dir()
            .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
        let provider = embedding::local_provider();
        let stage_account = account_id.clone();
        provider.prepare_with_source(&cache_dir, download_source, &|stage| {
            let (state, message) = match stage {
                "verifying" => ("verifying", "正在校验本地模型工件"),
                "loading" => ("loading", "正在加载本地 Embedding 模型"),
                _ => (
                    "downloading",
                    if download_source == embedding::LocalModelDownloadSource::ModelScope {
                        "正在从 ModelScope 国内源下载本地模型"
                    } else {
                        "正在从 Hugging Face 官方源下载本地模型"
                    },
                ),
            };
            emit_embedding_runtime_status(
                &app_handle,
                &stage_account,
                embedding::EmbeddingRuntimeStatus::local(&stage_account, state, message),
            );
        })?;
        emit_embedding_runtime_status(
            &app_handle,
            &account_id,
            embedding::EmbeddingRuntimeStatus::local(
                &account_id,
                "indexing",
                "正在批量生成仓库向量并写入 zvec",
            ),
        );
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let claimed_dirty_ids = storage.take_dirty_embedding_repositories(&account_id, 500)?;
        let summary = match rebuild_vector_index_worker(
            app_handle.clone(),
            RebuildVectorIndexRequest {
                account_id: account_id.clone(),
                embedding_config: Some(local_embedding_config()),
            },
        ) {
            Ok(summary) => summary,
            Err(error) => {
                emit_task_progress(
                    &app_handle,
                    TaskProgressEvent::failed(
                        "rebuild-vector-index",
                        "vector-index",
                        error.clone(),
                    ),
                );
                storage.queue_dirty_embedding_repositories(&account_id, &claimed_dirty_ids)?;
                return Err(error);
            }
        };
        storage.queue_dirty_embedding_repositories(&account_id, &summary.failed_repository_ids)?;
        let mut status = read_local_runtime_status(&app_handle, &account_id, true)?;
        status.state = if summary.failed_count == 0 {
            "ready"
        } else {
            "partial"
        }
        .to_owned();
        status.failed_count = summary.failed_count;
        status.can_retry = summary.failed_count > 0;
        status.message = if summary.failed_count == 0 {
            format!("本地向量检索已就绪，共 {} 个仓库", summary.total_count)
        } else {
            format!("本地向量索引部分完成，{} 个仓库失败", summary.failed_count)
        };
        Ok(emit_embedding_runtime_status(
            &app_handle,
            &account_id,
            status,
        ))
    })();
    embedding::finish_runtime_job(&account_id);
    match result {
        Ok(status) => Ok(status),
        Err(error) => {
            let mut status = read_local_runtime_status(&app_handle, &account_id, true)
                .unwrap_or_else(|_| {
                    embedding::EmbeddingRuntimeStatus::local(&account_id, "error", error.clone())
                });
            status.enabled = true;
            status.state = "error".to_owned();
            status.message = error.clone();
            status.can_retry = true;
            emit_embedding_runtime_status(&app_handle, &account_id, status);
            Err(error)
        }
    }
}

fn embedding_maintenance_wake() -> &'static (Mutex<bool>, Condvar) {
    EMBEDDING_MAINTENANCE_WAKE.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

fn notify_embedding_maintenance() {
    let (pending, notifier) = embedding_maintenance_wake();
    if let Ok(mut pending) = pending.lock() {
        *pending = true;
        notifier.notify_one();
    }
}

fn wait_for_embedding_maintenance() {
    let (pending, notifier) = embedding_maintenance_wake();
    let Ok(pending) = pending.lock() else {
        thread::sleep(Duration::from_secs(30));
        return;
    };
    let Ok((mut pending, _)) =
        notifier.wait_timeout_while(pending, Duration::from_secs(30), |pending| !*pending)
    else {
        return;
    };
    *pending = false;
}

fn run_embedding_maintenance_once(app_handle: &tauri::AppHandle) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(app_handle)?;
    let Some(config) = load_saved_embedding_request_config(app_handle)? else {
        return Ok(());
    };
    if !config.enabled
        || !config
            .provider
            .trim()
            .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
    {
        return Ok(());
    }
    let Some(account) = storage.get_recent_github_account()? else {
        return Ok(());
    };
    let account_id = account.id.to_string();
    let status = read_local_runtime_status(app_handle, &account_id, true)?;
    if matches!(
        status.state.as_str(),
        "missing" | "downloading" | "indexing"
    ) {
        return Ok(());
    }
    let dirty = !storage
        .list_dirty_embedding_repositories(&account_id, 1)?
        .is_empty();
    if dirty || status.state == "partial" {
        run_local_embedding_setup(
            app_handle.clone(),
            account_id,
            config.download_source.clone(),
        )?;
    }
    Ok(())
}

fn start_embedding_maintenance(app_handle: tauri::AppHandle) {
    thread::spawn(move || loop {
        let _ = run_embedding_maintenance_once(&app_handle);
        wait_for_embedding_maintenance();
    });
}

#[tauri::command]
async fn get_embedding_runtime_status(
    app_handle: tauri::AppHandle,
    request: EmbeddingRuntimeRequest,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = request
            .embedding_config
            .or(load_saved_embedding_request_config(&app_handle)?)
            .unwrap_or_else(local_embedding_config);
        if let Some(status) = embedding::runtime_status(&request.account_id) {
            let requested_local = config
                .provider
                .trim()
                .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID);
            let status_local = status.provider == embedding::LOCAL_PROVIDER_ID;
            let is_running = matches!(
                status.state.as_str(),
                "downloading" | "verifying" | "loading" | "indexing"
            );
            if is_running && status.enabled == config.enabled && requested_local == status_local {
                return Ok(status);
            }
        }
        if config
            .provider
            .trim()
            .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
        {
            read_local_runtime_status(&app_handle, &request.account_id, config.enabled)
        } else {
            let mut status = embedding::EmbeddingRuntimeStatus::local(
                &request.account_id,
                if config.enabled { "ready" } else { "disabled" },
                if config.enabled {
                    "远程 Embedding 配置已启用"
                } else {
                    "向量检索尚未启用"
                },
            );
            let profile = embedding::profile_for_config(&config);
            status.enabled = config.enabled;
            status.provider = profile.provider.clone();
            status.model = profile.model.clone();
            status.revision = Some(profile.revision.clone());
            status.profile_id = profile.profile_id();
            status.dimensions = profile.dimensions;
            Ok(status)
        }
    })
    .await
    .map_err(|error| format!("读取 Embedding 运行状态失败：{error}"))?
}

#[tauri::command]
async fn enable_local_embedding(
    app_handle: tauri::AppHandle,
    request: EmbeddingRuntimeRequest,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = request
            .embedding_config
            .or(load_saved_embedding_request_config(&app_handle)?)
            .unwrap_or_else(local_embedding_config);
        run_local_embedding_setup(app_handle, request.account_id, config.download_source)
    })
    .await
    .map_err(|error| format!("启用本地 Embedding 失败：{error}"))?
}

#[tauri::command]
async fn retry_embedding_setup(
    app_handle: tauri::AppHandle,
    request: EmbeddingRuntimeRequest,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    enable_local_embedding(app_handle, request).await
}

#[tauri::command]
fn disable_embedding_runtime(
    app_handle: tauri::AppHandle,
    request: EmbeddingRuntimeRequest,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    embedding::local_provider().unload()?;
    let mut status = embedding::EmbeddingRuntimeStatus::local(
        &request.account_id,
        "disabled",
        "向量检索已关闭，当前使用关键词检索",
    );
    status.enabled = false;
    Ok(emit_embedding_runtime_status(
        &app_handle,
        &request.account_id,
        status,
    ))
}

#[tauri::command]
fn delete_local_embedding_model(
    app_handle: tauri::AppHandle,
    request: EmbeddingRuntimeRequest,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    if embedding::runtime_job_is_running() {
        return Err("本地 Embedding 正在准备，请等待完成后再删除模型".to_owned());
    }
    let saved_enabled = load_saved_embedding_request_config(&app_handle)?.is_some_and(|config| {
        config.enabled
            && config
                .provider
                .trim()
                .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
    });
    if saved_enabled
        || embedding::runtime_status(&request.account_id).is_some_and(|status| status.enabled)
    {
        return Err("请先关闭向量检索，再删除本地模型".to_owned());
    }
    let cache_dir = app_handle
        .path()
        .app_cache_dir()
        .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
    embedding::delete_local_model(&cache_dir)?;
    let mut status = embedding::EmbeddingRuntimeStatus::local(
        &request.account_id,
        "missing",
        "本地模型已删除，重新启用时会再次下载",
    );
    status.enabled = false;
    Ok(emit_embedding_runtime_status(
        &app_handle,
        &request.account_id,
        status,
    ))
}

#[tauri::command]
async fn rebuild_vector_index(
    app_handle: tauri::AppHandle,
    request: RebuildVectorIndexRequest,
) -> Result<VectorIndexBuildSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "重建向量索引",
        app_handle.clone(),
        "rebuild-vector-index",
        "vector-index",
        move || rebuild_vector_index_worker(progress_handle, request),
    )
    .await
}

fn rebuild_vector_index_worker(
    app_handle: tauri::AppHandle,
    request: RebuildVectorIndexRequest,
) -> Result<VectorIndexBuildSummary, String> {
    let config = hydrate_embedding_request_config(&app_handle, request.embedding_config)?
        .ok_or_else(|| "请先在设置中启用并配置向量检索".to_owned())?;
    let cache_dir = app_handle
        .path()
        .app_cache_dir()
        .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
    let service = embedding::EmbeddingService::new(config.clone(), cache_dir);
    service.prepare(&|_| {})?;
    let storage_model = embedding_storage_model(&config);
    let storage_version = embedding_storage_version(&config);
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let candidates = storage.list_vector_index_candidates(
        &request.account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    let mut stored_embeddings = storage.list_stored_repository_embeddings(
        &request.account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    if stored_embeddings.is_empty()
        && !config
            .provider
            .trim()
            .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
    {
        let legacy_records = storage.list_stored_repository_embeddings(
            &request.account_id,
            &config.model,
            config.dimensions,
            "repository-knowledge-v1",
        )?;
        stored_embeddings.extend(legacy_records.into_iter().map(|mut record| {
            record.model = storage_model.clone();
            record
        }));
    }
    let stored_by_repo = stored_embeddings
        .into_iter()
        .map(|record| (record.repo_id.clone(), record))
        .collect::<HashMap<_, _>>();
    let index = vector_index::ZvecRepositoryIndex::from_app_handle(&app_handle)?;
    let mut built_records = Vec::with_capacity(candidates.len());
    let mut summary = VectorIndexBuildSummary {
        total_count: candidates.len(),
        indexed_count: 0,
        restored_count: 0,
        skipped_count: 0,
        failed_count: 0,
        failures: Vec::new(),
        failed_repository_ids: Vec::new(),
    };
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "rebuild-vector-index",
            "vector-index",
            "embedding",
            0,
            summary.total_count.max(1),
            "正在生成并恢复仓库向量",
            None,
        ),
    );

    let mut pending_candidates = Vec::new();
    for candidate in candidates {
        let can_restore = candidate.existing_source_hash.as_deref()
            == Some(candidate.source_hash.as_str())
            || stored_by_repo
                .get(&candidate.repo_id)
                .is_some_and(|record| record.source_hash == candidate.source_hash);
        if can_restore {
            if let Some(stored) = stored_by_repo.get(&candidate.repo_id) {
                summary.restored_count += 1;
                built_records.push((
                    VectorBuildState::Restored,
                    candidate.full_name,
                    stored.clone(),
                ));
                continue;
            }
        }
        pending_candidates.push(candidate);
    }
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "rebuild-vector-index",
            "vector-index",
            "embedding",
            summary.restored_count,
            summary.total_count.max(1),
            format!(
                "已恢复 {} 个本地向量，准备批量生成 {} 个向量",
                summary.restored_count,
                pending_candidates.len()
            ),
            None,
        ),
    );

    let batch_size = if config
        .provider
        .trim()
        .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
    {
        embedding::LOCAL_BATCH_SIZE
    } else {
        1
    };
    for batch in pending_candidates.chunks(batch_size) {
        let texts = batch
            .iter()
            .map(|candidate| candidate.knowledge_text.clone())
            .collect::<Vec<_>>();
        match service.embed_passages(&texts) {
            Ok(vectors) if vectors.len() == batch.len() => {
                for (candidate, vector) in batch.iter().zip(vectors) {
                    summary.indexed_count += 1;
                    built_records.push((
                        VectorBuildState::Indexed,
                        candidate.full_name.clone(),
                        storage::StoredRepositoryEmbedding {
                            account_id: candidate.account_id.clone(),
                            repo_id: candidate.repo_id.clone(),
                            source_hash: candidate.source_hash.clone(),
                            model: storage_model.clone(),
                            vector,
                        },
                    ));
                }
            }
            Ok(_) => {
                summary.failed_count += batch.len();
                summary
                    .failed_repository_ids
                    .extend(batch.iter().map(|candidate| candidate.repo_id.clone()));
                if summary.failures.len() < 20 {
                    summary
                        .failures
                        .push("Embedding 批量返回数量不匹配".to_owned());
                }
            }
            Err(error) => {
                summary.failed_count += batch.len();
                summary
                    .failed_repository_ids
                    .extend(batch.iter().map(|candidate| candidate.repo_id.clone()));
                if summary.failures.len() < 20 {
                    summary
                        .failures
                        .push(format!("{}：{error}", batch[0].full_name));
                }
            }
        }
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "rebuild-vector-index",
                "vector-index",
                "embedding",
                summary.indexed_count + summary.restored_count + summary.failed_count,
                summary.total_count.max(1),
                format!(
                    "向量索引进度：新生成 {}，本地恢复 {}，失败 {}",
                    summary.indexed_count, summary.restored_count, summary.failed_count
                ),
                batch.first().map(|candidate| candidate.full_name.clone()),
            ),
        );
    }

    let mut vector_records = built_records
        .iter()
        .map(|(_, _, record)| record.clone())
        .collect::<Vec<_>>();
    storage.replace_repository_embeddings(
        &request.account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
        &vector_records,
    )?;
    let current_source_hashes = storage
        .list_vector_index_candidates(
            &request.account_id,
            &storage_model,
            config.dimensions,
            &storage_version,
        )?
        .into_iter()
        .map(|candidate| (candidate.repo_id, candidate.source_hash))
        .collect::<HashMap<_, _>>();
    built_records.retain(|(state, full_name, record)| {
        if current_source_hashes.get(&record.repo_id) == Some(&record.source_hash) {
            return true;
        }

        match state {
            VectorBuildState::Restored => summary.restored_count -= 1,
            VectorBuildState::Indexed => summary.indexed_count -= 1,
        }
        summary.failed_count += 1;
        summary.failed_repository_ids.push(record.repo_id.clone());
        if summary.failures.len() < 20 {
            summary
                .failures
                .push(format!("{full_name}：内容在重建期间发生变化，请重新重建"));
        }
        false
    });
    if built_records.len() != vector_records.len() {
        vector_records = built_records
            .iter()
            .map(|(_, _, record)| record.clone())
            .collect();
        storage.replace_repository_embeddings(
            &request.account_id,
            &storage_model,
            config.dimensions,
            &storage_version,
            &vector_records,
        )?;
    }
    let zvec_records = vector_records
        .into_iter()
        .map(|record| vector_index::RepositoryVectorRecord {
            account_id: record.account_id,
            repo_id: record.repo_id,
            source_hash: record.source_hash,
            model: record.model,
            vector: record.vector,
        })
        .collect::<Vec<_>>();
    index.replace_bucket(
        &request.account_id,
        &storage_model,
        config.dimensions,
        &zvec_records,
    )?;

    emit_task_progress(
        &app_handle,
        if summary.failed_count == 0 {
            TaskProgressEvent::succeeded(
                "rebuild-vector-index",
                "vector-index",
                summary.total_count,
                summary.total_count,
                format!(
                    "向量索引完成：新生成 {}，本地恢复 {}",
                    summary.indexed_count, summary.restored_count
                ),
            )
        } else {
            TaskProgressEvent::partial(
                "rebuild-vector-index",
                "vector-index",
                summary.total_count,
                summary.total_count,
                format!(
                    "向量索引部分完成：成功 {}，失败 {}",
                    summary.indexed_count + summary.restored_count,
                    summary.failed_count
                ),
            )
        },
    );
    Ok(summary)
}

#[tauri::command]
async fn get_vector_index_status(
    app_handle: tauri::AppHandle,
    request: VectorIndexStatusRequest,
) -> Result<VectorIndexStatusData, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(config) = hydrate_embedding_request_config(&app_handle, request.embedding_config)?
        else {
            return Ok(VectorIndexStatusData {
                enabled: false,
                model: None,
                dimensions: None,
                sqlite_count: 0,
                zvec_count: 0,
                ready: false,
                message: "向量检索尚未启用".to_owned(),
            });
        };
        let storage_model = embedding_storage_model(&config);
        let storage_version = embedding_storage_version(&config);
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let sqlite_state = storage.get_repository_embedding_state(
            &request.account_id,
            &storage_model,
            config.dimensions,
            &storage_version,
        )?;
        let index = vector_index::ZvecRepositoryIndex::from_app_handle(&app_handle)?;
        let zvec_count = index
            .count(&request.account_id, &storage_model, config.dimensions)
            .unwrap_or(0);
        let zvec_fingerprint = index
            .bucket_fingerprint(&request.account_id, &storage_model, config.dimensions)
            .ok()
            .flatten();
        let ready = sqlite_state.count > 0
            && zvec_count == sqlite_state.count
            && zvec_fingerprint.as_deref() == Some(sqlite_state.fingerprint.as_str());
        Ok(VectorIndexStatusData {
            enabled: true,
            model: Some(embedding_display_model(&config)),
            dimensions: Some(config.dimensions),
            sqlite_count: sqlite_state.count,
            zvec_count,
            ready,
            message: if ready {
                format!("向量索引可用，共 {zvec_count} 个仓库")
            } else if sqlite_state.count > 0 {
                "zvec 索引需要从 SQLite 恢复，请执行重建".to_owned()
            } else {
                "尚未生成仓库向量，请执行重建".to_owned()
            },
        })
    })
    .await
    .map_err(|error| format!("读取向量索引状态失败：{error}"))?
}

#[tauri::command]
fn get_app_settings(app_handle: tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    let settings_path = app_settings_path(&app_handle)?;
    if !settings_path.exists() {
        return Ok(None);
    }

    let content =
        fs::read_to_string(&settings_path).map_err(|error| format!("应用设置读取失败：{error}"))?;
    let settings = serde_json::from_str::<serde_json::Value>(&content)
        .map_err(|error| format!("应用设置解析失败：{error}"))?;

    Ok(Some(sanitize_app_settings_value(settings)))
}

#[tauri::command]
fn save_app_settings(
    app_handle: tauri::AppHandle,
    settings: serde_json::Value,
) -> Result<(), String> {
    let settings_path = app_settings_path(&app_handle)?;
    if let Some(parent) = settings_path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("应用设置目录创建失败：{error}"))?;
    }

    let sanitized_settings = sanitize_app_settings_value(settings);
    let content = serde_json::to_string_pretty(&sanitized_settings)
        .map_err(|error| format!("应用设置序列化失败：{error}"))?;
    fs::write(settings_path, content).map_err(|error| format!("应用设置保存失败：{error}"))
}

#[tauri::command]
fn clear_app_settings(app_handle: tauri::AppHandle) -> Result<(), String> {
    let settings_path = app_settings_path(&app_handle)?;
    if settings_path.exists() {
        fs::remove_file(settings_path).map_err(|error| format!("应用设置清理失败：{error}"))?;
    }
    Ok(())
}

#[tauri::command]
fn clear_local_database(app_handle: tauri::AppHandle) -> Result<(), String> {
    let database_result = AppStorage::clear_local_database(&app_handle);
    let vector_result = vector_index::ZvecRepositoryIndex::from_app_handle(&app_handle)
        .and_then(|index| index.reset_all());
    match (database_result, vector_result) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(database_error), Ok(())) => Err(database_error),
        (Ok(()), Err(vector_error)) => Err(vector_error),
        (Err(database_error), Err(vector_error)) => Err(format!(
            "本地数据库清理失败：{database_error}；向量索引清理失败：{vector_error}"
        )),
    }
}

fn app_settings_path(app_handle: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let config_dir = app_handle
        .path()
        .app_config_dir()
        .map_err(|error| format!("应用设置目录初始化失败：{error}"))?;

    Ok(config_dir.join(APP_SETTINGS_FILE))
}

/// 只读设置文件。给自动整理状态用，不读钥匙串，也不看密钥字段。
fn read_app_settings_value(app_handle: &tauri::AppHandle) -> Result<serde_json::Value, String> {
    let settings_path = app_settings_path(app_handle)?;
    if !settings_path.exists() {
        return Ok(serde_json::json!({}));
    }
    let content =
        fs::read_to_string(&settings_path).map_err(|error| format!("应用设置读取失败：{error}"))?;
    serde_json::from_str(&content).map_err(|error| format!("应用设置解析失败：{error}"))
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn sanitize_app_settings_value(mut settings: serde_json::Value) -> serde_json::Value {
    if let Some(ai_settings) = settings
        .get_mut("ai")
        .and_then(serde_json::Value::as_object_mut)
    {
        ai_settings.insert(
            "apiKey".to_owned(),
            serde_json::Value::String(String::new()),
        );
    }
    settings
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let normalized_url = normalize_external_url(&url)?;
    open_url_in_system_browser(&normalized_url)
}

fn normalize_external_url(url: &str) -> Result<String, String> {
    let normalized_url = url.trim();
    if normalized_url.is_empty() {
        return Err("外部链接不能为空".to_owned());
    }
    if normalized_url.chars().any(char::is_control) {
        return Err("外部链接包含不可见控制字符".to_owned());
    }

    let lower_url = normalized_url.to_ascii_lowercase();
    if !(lower_url.starts_with("https://") || lower_url.starts_with("http://")) {
        return Err("仅允许打开 http 或 https 外部链接".to_owned());
    }

    Ok(normalized_url.to_owned())
}

fn open_url_in_system_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(url);
        command
    };

    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = std::process::Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", url]);
        command
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(url);
        command
    };

    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("系统浏览器打开失败：{error}"))
}

#[tauri::command]
async fn test_ai_connection(
    app_handle: tauri::AppHandle,
    request: TestAiConnectionRequest,
) -> Result<ai::AiSummaryDocument, String> {
    run_background_task("AI 配置测试", move || {
        test_ai_connection_worker(app_handle, request)
    })
    .await
}

fn test_ai_connection_worker(
    app_handle: tauri::AppHandle,
    request: TestAiConnectionRequest,
) -> Result<ai::AiSummaryDocument, String> {
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    let request_id = request
        .request_id
        .unwrap_or_else(|| format!("ai-config-test-{}", current_event_timestamp()));
    run_ai_connection_probe(&app_handle, &request_id, &ai_config)
}

fn run_ai_connection_probe(
    app_handle: &tauri::AppHandle,
    request_id: &str,
    ai_config: &ai::AiRequestConfig,
) -> Result<ai::AiSummaryDocument, String> {
    emit_ai_stream_status(
        app_handle,
        request_id,
        "ai-config-test",
        "prepare",
        "started",
        "正在准备 AI 测试请求",
        None,
    );
    let result = spend_guard::probe(|| ai::connection_probe(ai_config));

    match result {
        Ok(document) => {
            emit_ai_stream_status(
                app_handle,
                request_id,
                "ai-config-test",
                "done",
                "finished",
                "AI 配置测试完成",
                None,
            );
            Ok(document)
        }
        Err(error) => {
            emit_ai_stream_status(
                app_handle,
                request_id,
                "ai-config-test",
                "error",
                "failed",
                error.clone(),
                None,
            );
            Err(error)
        }
    }
}

#[tauri::command]
fn diagnose_ai_request(
    app_handle: tauri::AppHandle,
    request: DiagnoseAiRequest,
) -> Result<ai::AiRequestDiagnostics, String> {
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    Ok(ai::diagnose_request_config(&ai_config))
}

#[tauri::command]
async fn list_ai_models(
    app_handle: tauri::AppHandle,
    request: ListAiModelsRequest,
) -> Result<Vec<ai::AiModelOption>, String> {
    run_background_task("AI 模型列表获取", move || {
        let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
        ai::list_models(&ai_config)
    })
    .await
}

#[tauri::command]
async fn check_runtime_readiness(
    app_handle: tauri::AppHandle,
    request: RuntimeReadinessCheckRequest,
) -> Result<RuntimeReadinessCheckResult, String> {
    run_background_task("运行检查", move || {
        check_runtime_readiness_worker(app_handle, request)
    })
    .await
}

fn check_runtime_readiness_worker(
    app_handle: tauri::AppHandle,
    request: RuntimeReadinessCheckRequest,
) -> Result<RuntimeReadinessCheckResult, String> {
    let (storage, storage_check) = match AppStorage::from_app_handle(&app_handle) {
        Ok(storage) => {
            let storage_check = check_runtime_storage(&storage);
            (Some(storage), storage_check)
        }
        Err(error) => (None, readiness_storage_unopenable(error)),
    };
    let settings = check_runtime_settings_storage(&app_handle);
    let token_result = auth::require_github_token();
    let mut verified_token = None;
    let mut verified_account_id = None;
    let (github, stars) = match token_result {
        Ok(token) => match auth::verify_github_token(&token) {
            Ok(user) => {
                let account_id = user.id.to_string();
                let github = readiness_github_ready(&user.login);
                let stars = match github::fetch_starred_repositories_page(&token, &account_id, 1) {
                    Ok(repositories) => readiness_stars_ready(repositories.len()),
                    Err(error) => readiness_stars_failed(error),
                };
                verified_token = Some(token);
                verified_account_id = Some(account_id);
                (github, stars)
            }
            Err(error) => (
                readiness_github_rejected(error),
                readiness_stars_skipped_token(),
            ),
        },
        Err(error) => (
            readiness_github_missing(error),
            readiness_stars_skipped_account(),
        ),
    };

    let readme = match (verified_token.as_deref(), verified_account_id.as_deref()) {
        (Some(token), Some(account_id)) => match storage.as_ref() {
            Some(storage) => check_runtime_readme(storage, token, account_id),
            None => readiness_readme_skipped_storage(),
        },
        _ => readiness_readme_skipped_github(),
    };

    // 整个「运行检查」只在这里调用一次 AI（连接测试，包在 `spend_guard::probe` 里：不看额度，用量照样记账）。
    // 以前还有「相似推荐」「标签网络」两次探测，对应的功能在新界面里没有入口，每点一次检查就白花一次 token，已经去掉。
    let ai = if request
        .ai_config
        .as_ref()
        .is_some_and(|config| config.provider.trim().eq_ignore_ascii_case("none"))
    {
        readiness_ai_off()
    } else {
        match hydrate_ai_request_config(&app_handle, request.ai_config) {
            Ok(config) => match run_ai_connection_probe(
                &app_handle,
                &format!("runtime-ai-check-{}", current_event_timestamp()),
                &config,
            ) {
                Ok(document) => readiness_ai_ready(&document.model),
                Err(error) => readiness_ai_failed(error),
            },
            Err(error) => readiness_ai_config_unreadable(error),
        }
    };

    Ok(RuntimeReadinessCheckResult {
        storage: storage_check,
        settings,
        github,
        stars,
        readme,
        ai,
        tag_network: readiness_retired(),
        recommendation: readiness_retired(),
    })
}

fn check_runtime_storage(storage: &AppStorage) -> RuntimeReadinessCheckItem {
    match storage.list_repository_page(
        1,
        0,
        storage::RepositoryListFilters {
            account_id: None,
            keyword: None,
            language: None,
            tag_id: None,
            reading_status: None,
        },
    ) {
        Ok(page) => readiness_storage_ready(page.total_count),
        Err(error) => readiness_storage_unreadable(error),
    }
}

fn check_runtime_settings_storage(app_handle: &tauri::AppHandle) -> RuntimeReadinessCheckItem {
    let settings_path = match app_settings_path(app_handle) {
        Ok(path) => path,
        Err(error) => return readiness_settings_dir_unavailable(Some(error)),
    };
    let Some(settings_dir) = settings_path.parent() else {
        return readiness_settings_dir_unavailable(None);
    };
    check_runtime_settings_dir(settings_dir)
}

/// 真的往设置文件夹里写一个临时文件再删掉，确认设置存得下来。
fn check_runtime_settings_dir(settings_dir: &Path) -> RuntimeReadinessCheckItem {
    if let Err(error) = fs::create_dir_all(settings_dir) {
        return readiness_settings_dir_not_created(error.to_string());
    }

    let probe_path = settings_dir.join(".fox-stars-lab-settings-write-check.tmp");
    if let Err(error) = fs::write(&probe_path, b"ok") {
        return readiness_settings_not_saved(error.to_string());
    }
    if let Err(error) = fs::remove_file(&probe_path) {
        return readiness_settings_leftover(error.to_string());
    }

    readiness_settings_ready(settings_dir)
}

fn check_runtime_readme(
    storage: &AppStorage,
    token: &str,
    account_id: &str,
) -> RuntimeReadinessCheckItem {
    let page = match storage.list_repository_page(
        1,
        0,
        storage::RepositoryListFilters {
            account_id: Some(account_id),
            keyword: None,
            language: None,
            tag_id: None,
            reading_status: None,
        },
    ) {
        Ok(page) => page,
        Err(error) => return readiness_readme_library_unreadable(error),
    };
    let Some(repository) = page.items.into_iter().next() else {
        return readiness_readme_library_empty();
    };

    match github::fetch_readme(token, &repository.id, &repository.full_name) {
        Ok(Some(_)) => readiness_readme_ready(&repository.full_name),
        Ok(None) => readiness_readme_missing(&repository.full_name),
        Err(error) => readiness_readme_failed(error),
    }
}

// ───────────── 「运行检查」里每一项的话（卡 37） ─────────────
// 写给不懂技术的人：先说结论，再说怎么办；服务商或系统返回的原话放进 detail（「原因：…」）。
// 每一项在界面上的名字在前端 `RUNTIME_CHECK_TITLES`（`lib/automation-view.ts`）。
// 下面都是纯函数（拿不到应用句柄、不联网、不碰钥匙串），测试逐字断言。

const READINESS_STORAGE_FIX: &str = "先到「设置 → 自动整理与备份」看看有没有可以恢复的备份。没有的话，到「设置 → 通用」点「清空本机数据」后重新打开应用（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。还是不行，请检查应用的数据文件夹能不能读写。";

fn readiness_reason(error: String) -> Option<String> {
    Some(format!("原因：{error}"))
}

// 资料库文件

fn readiness_storage_ready(total_count: usize) -> RuntimeReadinessCheckItem {
    runtime_check_passed(
        format!("能正常读取，资料库里有 {total_count} 个收藏。"),
        None,
    )
}

fn readiness_storage_unreadable(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "资料库文件读不出来。".to_owned(),
        readiness_reason(error),
        READINESS_STORAGE_FIX,
    )
}

fn readiness_storage_unopenable(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "打不开资料库文件。".to_owned(),
        readiness_reason(error),
        READINESS_STORAGE_FIX,
    )
}

// 应用设置

fn readiness_settings_ready(settings_dir: &Path) -> RuntimeReadinessCheckItem {
    runtime_check_passed(
        "设置能正常保存。".to_owned(),
        Some(format!("设置文件夹：{}", settings_dir.display())),
    )
}

/// `error` 是 `None` 表示连设置文件夹在哪都没能确定。
fn readiness_settings_dir_unavailable(error: Option<String>) -> RuntimeReadinessCheckItem {
    match error {
        Some(error) => runtime_check_failed_with_action(
            "找不到保存设置的文件夹。".to_owned(),
            readiness_reason(error),
            "请检查应用的数据文件夹有没有读写权限，再重新打开应用；还不行，到「设置 → 通用」点「清空本机数据」后重新打开（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。",
        ),
        None => runtime_check_failed_with_action(
            "找不到保存设置的文件夹。".to_owned(),
            readiness_reason("没能确定设置文件夹的位置。".to_owned()),
            "请检查 Mac 上应用的数据文件夹能不能写入，然后重新打开应用。",
        ),
    }
}

fn readiness_settings_dir_not_created(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "没能建好保存设置的文件夹。".to_owned(),
        readiness_reason(error),
        "请检查应用的数据文件夹有没有读写权限；如果里面有损坏的文件夹，手动删掉它再重新打开应用。",
    )
}

fn readiness_settings_not_saved(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "设置没能保存。".to_owned(),
        readiness_reason(error),
        "请给应用的数据文件夹开放读写权限，然后再点一次「开始检查」。",
    )
}

fn readiness_settings_leftover(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "设置能保存，但检查用的临时文件没能删掉。".to_owned(),
        readiness_reason(error),
        "请检查设置文件夹的权限，删掉里面残留的临时文件后再点一次「开始检查」。",
    )
}

// GitHub 令牌、读取我的收藏

fn readiness_github_ready(login: &str) -> RuntimeReadinessCheckItem {
    runtime_check_passed(format!("GitHub 连接正常，当前账号 @{login}。"), None)
}

fn readiness_github_rejected(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "GitHub 令牌不能用。".to_owned(),
        readiness_reason(error),
        "到「设置 → GitHub」重新生成一个令牌，粘贴进去再连接。",
    )
}

fn readiness_github_missing(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "还没有连接 GitHub 账号。".to_owned(),
        readiness_reason(error),
        "到「设置 → GitHub」粘贴令牌，连接 GitHub 账号。",
    )
}

fn readiness_stars_ready(read_count: usize) -> RuntimeReadinessCheckItem {
    runtime_check_passed(
        format!("能读到你在 GitHub 上的收藏，这次试读了 {read_count} 个。"),
        None,
    )
}

fn readiness_stars_failed(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "读不到你在 GitHub 上的收藏。".to_owned(),
        readiness_reason(error),
        "请检查网络（或代理）是否正常。如果是 GitHub 限制了请求次数，过几分钟再点「开始检查」。",
    )
}

fn readiness_stars_skipped_token() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "GitHub 令牌不能用，这一项没法检查。".to_owned(),
        None,
        "先到「设置 → GitHub」换一个能用的令牌，再点「开始检查」。",
    )
}

fn readiness_stars_skipped_account() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "还没有连接 GitHub 账号，这一项没法检查。".to_owned(),
        None,
        "先到「设置 → GitHub」连接账号，再点「开始检查」。",
    )
}

// 下载项目说明

fn readiness_readme_skipped_storage() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "资料库文件有问题，这一项没法检查。".to_owned(),
        None,
        "先处理上面「资料库文件」的问题，再点「开始检查」。",
    )
}

fn readiness_readme_skipped_github() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "GitHub 还没有连接好，这一项没法检查。".to_owned(),
        None,
        "先到「设置 → GitHub」连接好账号，再点「开始检查」。",
    )
}

fn readiness_readme_library_unreadable(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "读不到资料库里的收藏。".to_owned(),
        readiness_reason(error),
        "点顶栏的「同步」重新同步一次；还不行，到「设置 → 通用」点「清空本机数据」后重新连接 GitHub（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。",
    )
}

fn readiness_readme_library_empty() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "资料库里还没有收藏，这一项没法检查。".to_owned(),
        None,
        "先点顶栏的「同步」，同步完再点「开始检查」。",
    )
}

fn readiness_readme_ready(full_name: &str) -> RuntimeReadinessCheckItem {
    runtime_check_passed(format!("能下载项目说明，这次试了 {full_name}。"), None)
}

fn readiness_readme_missing(full_name: &str) -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        format!("试了 {full_name}，它没有项目说明，这一项没法确认。"),
        None,
        "不影响使用；想再确认一次，可以先同步更多收藏，再点「开始检查」。",
    )
}

fn readiness_readme_failed(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "下载项目说明失败。".to_owned(),
        readiness_reason(error),
        "请检查网络、GitHub 令牌的权限，以及这个工具的项目说明能不能打开，然后再点「开始检查」。",
    )
}

// AI 服务（整个检查里唯一会调用 AI 的一项）

fn readiness_ai_off() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "AI 还没有设置，这一项没法检查。".to_owned(),
        None,
        "到「设置 → AI 设置」选一个服务商，填好密钥和模型名，再点「测试连接」。",
    )
}

fn readiness_ai_ready(model: &str) -> RuntimeReadinessCheckItem {
    runtime_check_passed(format!("AI 服务连接正常，用的模型是 {model}。"), None)
}

fn readiness_ai_failed(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "AI 服务没连上。".to_owned(),
        readiness_reason(error),
        "请检查「设置 → AI 设置」里的服务商、模型名和密钥有没有填对，账户里还有没有余额，网络（或代理）是否正常，然后再点「开始检查」。",
    )
}

fn readiness_ai_config_unreadable(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "没能读到 AI 设置。".to_owned(),
        readiness_reason(error),
        "到「设置 → AI 设置」重新保存一次；如果用的是本机上的 AI 服务，请确认它的请求地址能打开。",
    )
}

/// 已经不检查的两项（见 `RuntimeReadinessCheckResult` 的 `tag_network` / `recommendation`）：什么都不调用，固定是「没检查」。
fn readiness_retired() -> RuntimeReadinessCheckItem {
    runtime_check_skipped(
        "这一项已经不检查了。".to_owned(),
        Some("对应的功能在新界面里没有入口，检查它只会白白花 AI 的费用。".to_owned()),
    )
}

fn runtime_check_passed(message: String, detail: Option<String>) -> RuntimeReadinessCheckItem {
    RuntimeReadinessCheckItem {
        status: "passed".to_owned(),
        message,
        detail,
        action: None,
    }
}

fn runtime_check_failed(message: String, detail: Option<String>) -> RuntimeReadinessCheckItem {
    RuntimeReadinessCheckItem {
        status: "failed".to_owned(),
        message,
        detail,
        action: None,
    }
}

fn runtime_check_skipped(message: String, detail: Option<String>) -> RuntimeReadinessCheckItem {
    RuntimeReadinessCheckItem {
        status: "skipped".to_owned(),
        message,
        detail,
        action: None,
    }
}

fn runtime_check_failed_with_action(
    message: String,
    detail: Option<String>,
    action: &str,
) -> RuntimeReadinessCheckItem {
    RuntimeReadinessCheckItem {
        action: Some(action.to_owned()),
        ..runtime_check_failed(message, detail)
    }
}

fn runtime_check_skipped_with_action(
    message: String,
    detail: Option<String>,
    action: &str,
) -> RuntimeReadinessCheckItem {
    RuntimeReadinessCheckItem {
        action: Some(action.to_owned()),
        ..runtime_check_skipped(message, detail)
    }
}

#[tauri::command]
async fn sync_github_stars(
    app_handle: tauri::AppHandle,
    request_id: Option<u32>,
) -> Result<StarSyncSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Stars 同步",
        progress_handle,
        "sync-stars",
        "sync",
        move || sync_github_stars_worker(app_handle, request_id),
    )
    .await
}

struct ReadmeRefresh {
    refreshed: usize,
    listed: bool,
    /// 本轮旧仓刷新应跳过的仓库。包括新收藏待办和已确认没有 README 且尚无新推送的仓库。
    attempted: Vec<String>,
}

impl ReadmeRefresh {
    /// 什么都没抓（没有要抓的，或这一步被跳过）。
    fn nothing() -> Self {
        Self {
            refreshed: 0,
            listed: true,
            attempted: Vec::new(),
        }
    }

    /// 两次抓取合起来给收尾用：更新数相加；「有没有列出仓库」看后一次（第四步列的是全部仓库）；抓过的并在一起。
    fn then(mut self, later: ReadmeRefresh) -> Self {
        self.refreshed += later.refreshed;
        self.listed = later.listed;
        self.attempted.extend(later.attempted);
        self
    }
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn readme_follow_message(checked: usize, refreshed: usize, material: usize) -> String {
    if material > 0 {
        format!(
            "README 跟进：看了 {checked} 个，更新了 {refreshed} 个，有明显改动 {material} 个，已排队重新整理"
        )
    } else {
        format!("README 跟进：看了 {checked} 个，更新了 {refreshed} 个，没有明显改动")
    }
}

fn follow_name_label(names: &[String]) -> String {
    let shown = names
        .iter()
        .take(3)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("、");
    let rest = names.len().saturating_sub(3);
    if rest > 0 {
        format!("{shown}，另 {rest} 个")
    } else {
        shown
    }
}

/// 这一次要抓哪些 README。
enum ReadmeScope<'a> {
    /// 这次新收藏里还没有 README 的（同步第二步）：最近收藏的在前，最多 `MAX_REFRESH_PER_RUN` 个。
    NewStars(&'a [String]),
    /// 其余需要更新的老 README（同步第四步）：没缓存的在前，再按抓取时间从旧到新，去掉 `skip` 里已经抓过的，最多 `MAX_REFRESH_PER_RUN` 个。
    Stale { skip: &'a HashSet<String> },
}

/// 进度事件的出口：线上发给界面，测试收进列表。
type ProgressSink<'a> = &'a (dyn Fn(TaskProgressEvent) + Sync);
/// 抓一个仓库的 README（仓库 id、全名）：线上是 GitHub，测试是假的，不联网。
type ReadmeFetcher<'a> =
    &'a (dyn Fn(&str, &str) -> Result<Option<github::ReadmeDocument>, String> + Sync);
/// 单调时钟：线上是 `Instant::now`，测试是假的。
type Clock<'a> = &'a (dyn Fn() -> std::time::Instant + Sync);

/// 抓 README 的外部动作：抓取、时钟、进度事件都从外面注入；落库走本地库（`AppStorage`）。
struct ReadmeFetchIo<'a> {
    storage: &'a AppStorage,
    emit: ProgressSink<'a>,
    fetch: ReadmeFetcher<'a>,
    now: Clock<'a>,
    /// 进度条上这一步叫什么（「正在抓取 README」「正在抓取新收藏的 README」）。
    activity: &'static str,
}

impl readme_follow::ReadmeIo for ReadmeFetchIo<'_> {
    fn fetch(
        &self,
        repo_id: &str,
        full_name: &str,
    ) -> Result<Option<github::ReadmeDocument>, String> {
        (self.fetch)(repo_id, full_name)
    }

    /// 内容没变只拨检查时间（免得每次同步都重抓），变了才整份存。
    fn store(&self, readme: &github::ReadmeDocument) -> Result<(), String> {
        match self.storage.get_readme_hash(&readme.repo_id)? {
            Some(existing) if existing == readme.content_hash => self
                .storage
                .touch_readme_fetched(&readme.repo_id, &readme.fetched_at),
            _ => self.storage.save_readme(readme),
        }
    }

    fn now(&self) -> std::time::Instant {
        (self.now)()
    }

    fn progress(&self, done: usize, total: usize, batch_names: &[String]) {
        (self.emit)(TaskProgressEvent::running(
            "readme-follow",
            "readme",
            "fetch",
            done,
            total,
            format!("{}：{}", self.activity, follow_name_label(batch_names)),
            None,
        ));
    }
}

/// 同步完成之后要做的事用到的东西。线上：GitHub、真的时钟、发给界面的进度事件；测试：假的。
struct PostSyncFlow<'a> {
    on_scenarios_changed: &'a mut dyn FnMut(),
    storage: &'a AppStorage,
    account_id: &'a str,
    emit: ProgressSink<'a>,
    fetch: ReadmeFetcher<'a>,
    now: Clock<'a>,
    /// 第二步（新收藏的 README）的保护：时限很短，排队在等它。
    new_star_limits: readme_follow::FetchLimits,
    /// 第四步（其余老 README）的保护。
    limits: readme_follow::FetchLimits,
}

impl PostSyncFlow<'_> {
    /// 同步里的 README 抓取：先发出开始和进行中，再按批次抓取（`readme_follow::fetch_in_batches`：总时限、连续失败就停）。
    /// 失败只记数，不让同步失败。同步里调用两次：第二步抓新收藏的（`new_star_limits`），第四步抓其余老的（`limits`）。
    fn refresh_stale_readmes(&self, scope: ReadmeScope<'_>) -> ReadmeRefresh {
        let limits = match scope {
            ReadmeScope::NewStars(_) => self.new_star_limits,
            ReadmeScope::Stale { .. } => self.limits,
        };
        let (targets, activity) = match scope {
            ReadmeScope::NewStars(created_ids) => {
                let targets = match self
                    .storage
                    .list_repositories_without_readme(self.account_id, created_ids)
                {
                    Ok(found) => found
                        .into_iter()
                        .take(readme_follow::MAX_REFRESH_PER_RUN)
                        .collect::<Vec<_>>(),
                    Err(error) => {
                        eprintln!("README 跟进：列出新收藏里还没有 README 的仓库失败：{error}");
                        return ReadmeRefresh::nothing();
                    }
                };
                if targets.is_empty() {
                    return ReadmeRefresh::nothing();
                }
                (self.emit)(TaskProgressEvent::running(
                    "readme-follow",
                    "readme",
                    "fetch",
                    0,
                    targets.len(),
                    format!("正在抓取新收藏的 README，共 {} 个", targets.len()),
                    None,
                ));
                (targets, "正在抓取新收藏的 README")
            }
            ReadmeScope::Stale { skip } => {
                (self.emit)(TaskProgressEvent::running(
                    "readme-follow",
                    "readme",
                    "fetch",
                    0,
                    0,
                    "开始检查哪些 README 需要更新",
                    None,
                ));
                let states = match self.storage.list_readme_states(self.account_id) {
                    Ok(states) => states,
                    Err(error) => {
                        eprintln!("README 跟进：列出仓库失败：{error}");
                        (self.emit)(TaskProgressEvent::running(
                            "readme-follow",
                            "readme",
                            "fetch",
                            0,
                            0,
                            "README 跟进没能列出要检查的仓库",
                            None,
                        ));
                        return ReadmeRefresh {
                            refreshed: 0,
                            listed: false,
                            attempted: Vec::new(),
                        };
                    }
                };
                let ids = readme_follow::refresh_targets_excluding(&states, skip);
                let names = states
                    .iter()
                    .map(|state| (state.id.as_str(), state.full_name.as_str()))
                    .collect::<HashMap<_, _>>();
                let targets = ids
                    .iter()
                    .filter_map(|id| {
                        names
                            .get(id.as_str())
                            .map(|full_name| ((*id).clone(), (*full_name).to_owned()))
                    })
                    .collect::<Vec<_>>();
                (self.emit)(TaskProgressEvent::running(
                    "readme-follow",
                    "readme",
                    "fetch",
                    0,
                    targets.len(),
                    format!("正在检查 README，这次要重新抓取 {} 个", targets.len()),
                    None,
                ));
                if targets.is_empty() {
                    return ReadmeRefresh::nothing();
                }
                (targets, "正在抓取 README")
            }
        };

        let io = ReadmeFetchIo {
            storage: self.storage,
            emit: self.emit,
            fetch: self.fetch,
            now: self.now,
            activity,
        };
        let fetched =
            readme_follow::fetch_in_batches(targets, README_FETCH_CONCURRENCY, limits, &io);
        if fetched.missed > 0 || fetched.failed > 0 {
            eprintln!(
                "README 跟进：{} 个仓库没有 README，{} 个抓取失败",
                fetched.missed, fetched.failed
            );
        }
        match fetched.stopped {
            Some(readme_follow::StopReason::TimeBudget) => eprintln!(
                "README 跟进：抓取超过 {} 秒，先停下，剩下的留给下一次同步",
                limits.time_budget.as_secs()
            ),
            Some(readme_follow::StopReason::Failures) => eprintln!(
                "README 跟进：连续 {} 个抓取失败（网络断了或被限流），先停下，剩下的留给下一次同步",
                limits.stop_after_failures
            ),
            None => {}
        }
        ReadmeRefresh {
            refreshed: fetched.refreshed,
            listed: true,
            attempted: fetched.attempted,
        }
    }
}

fn finish_readme_follow(emit: ProgressSink<'_>, storage: &AppStorage, refresh: ReadmeRefresh) {
    if !refresh.listed {
        emit(TaskProgressEvent::failed(
            "readme-follow",
            "readme",
            "README 跟进：这次检查没完成",
        ));
        return;
    }
    match readme_follow::enqueue_changed(storage.database_path()) {
        Ok(report) => {
            log_held_back(&report);
            let check = jobs::LastReadmeCheck {
                checked_at: jobs::now_db_time(),
                checked: usize_to_i64(report.checked),
                refreshed: usize_to_i64(refresh.refreshed),
                material: usize_to_i64(report.material),
                queued: usize_to_i64(report.queued),
            };
            if let Err(error) =
                jobs::record_readme_check(&jobs::queue_control_path(storage.database_path()), check)
            {
                eprintln!("README 跟进：检查结果没能记下：{error}");
            }
            emit(TaskProgressEvent::succeeded(
                "readme-follow",
                "readme",
                report.checked,
                report.checked,
                readme_follow_message(report.checked, refresh.refreshed, report.material),
            ));
        }
        Err(error) => {
            eprintln!("README 跟进：评估失败：{error}");
            emit(TaskProgressEvent::failed(
                "readme-follow",
                "readme",
                "README 跟进：这次检查没完成",
            ));
        }
    }
}

/// 明显改动、但这个仓库最近 24 小时内整理失败或被取消过的：这次没排，记一笔日志（`lastReadmeCheck` 的键和文案不变）。
fn held_back_log_line(report: &readme_follow::FollowReport) -> Option<String> {
    (report.held_back > 0).then(|| {
        format!(
            "README 跟进：{} 个仓库最近 24 小时内整理失败或被取消过，这次先不重新排队",
            report.held_back
        )
    })
}

fn log_held_back(report: &readme_follow::FollowReport) {
    if let Some(line) = held_back_log_line(report) {
        eprintln!("{line}");
    }
}

fn record_manual_readme_follow(storage: &AppStorage, refreshed: usize) {
    match readme_follow::enqueue_changed(storage.database_path()) {
        Ok(report) => {
            log_held_back(&report);
            let check = jobs::LastReadmeCheck {
                checked_at: jobs::now_db_time(),
                checked: usize_to_i64(report.checked),
                refreshed: usize_to_i64(refreshed),
                material: usize_to_i64(report.material),
                queued: usize_to_i64(report.queued),
            };
            if let Err(error) =
                jobs::record_readme_check(&jobs::queue_control_path(storage.database_path()), check)
            {
                eprintln!("README 跟进：检查结果没能记下：{error}");
            }
        }
        Err(error) => eprintln!("README 跟进：评估失败：{error}"),
    }
}

/// 完整快照已提交。生产入口按持久记录处理每仓的三步；注入的步骤仍可单独验证顺序和故障。
trait PostSyncSteps {
    fn resume_pending(&mut self) -> Option<ReadmeRefresh> {
        None
    }
    /// ② 抓新收藏里还没有 README 的。
    fn fetch_new_star_readmes(&mut self, created_ids: &[String]) -> ReadmeRefresh;
    /// ③ 给新收藏排队。
    fn enqueue_new_stars(&mut self, created_ids: &[String]);
    /// ③ 给新收藏做规则归类。
    fn classify_new_stars(&mut self, created_ids: &[String]);
    /// ④ 刷新其余老 README（`already_fetched` 是第二步抓过的，不再抓）。
    fn refresh_other_readmes(&mut self, already_fetched: &HashSet<String>) -> ReadmeRefresh;
    /// ⑤ 收尾。
    fn finish(&mut self, refresh: ReadmeRefresh);
}

fn run_post_sync_steps(steps: &mut dyn PostSyncSteps, created_ids: &[String]) {
    if let Some(refresh) = steps.resume_pending() {
        if !refresh.listed {
            steps.finish(refresh);
            return;
        }
        let skip = refresh.attempted.iter().cloned().collect();
        let others = steps.refresh_other_readmes(&skip);
        steps.finish(refresh.then(others));
        return;
    }
    // ② 抓新收藏的 README。哪怕这一步出了意外（panic）也要接着排队：排队不能依赖它
    let new_stars = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        steps.fetch_new_star_readmes(created_ids)
    }))
    .unwrap_or_else(|_| {
        eprintln!("README 跟进：抓新收藏的 README 时出了意外，先给新收藏排队");
        ReadmeRefresh::nothing()
    });
    // ③ 排队、归类
    steps.enqueue_new_stars(created_ids);
    steps.classify_new_stars(created_ids);
    // ④ 老 README 的批量刷新放最后
    let already_fetched = new_stars.attempted.iter().cloned().collect::<HashSet<_>>();
    let others = steps.refresh_other_readmes(&already_fetched);
    // ⑤ 两次抓取合起来收尾
    steps.finish(new_stars.then(others));
}

impl PostSyncSteps for PostSyncFlow<'_> {
    fn resume_pending(&mut self) -> Option<ReadmeRefresh> {
        Some(durable_followups::after_commit(self))
    }
    fn fetch_new_star_readmes(&mut self, created_ids: &[String]) -> ReadmeRefresh {
        self.refresh_stale_readmes(ReadmeScope::NewStars(created_ids))
    }

    fn enqueue_new_stars(&mut self, created_ids: &[String]) {
        // 只给这次新出现的仓库排队。失败只记日志，同步结果照常返回。
        if let Err(error) =
            card_handler::enqueue_new_stars(self.storage.database_path(), created_ids)
        {
            eprintln!("新收藏的仓库入队失败：{error}");
        }
    }

    fn classify_new_stars(&mut self, created_ids: &[String]) {
        // 同样只给新增的仓库做规则归类（补种子 + 归类），失败只记日志。
        match scenarios::classify_new_repositories(
            self.storage.database_path(),
            self.account_id,
            created_ids,
        ) {
            Ok(stats) if stats.inserted > 0 || stats.removed > 0 => (self.on_scenarios_changed)(),
            Ok(_) => {}
            Err(error) => eprintln!("新收藏的场景归类失败：{error}"),
        }
    }

    fn refresh_other_readmes(&mut self, already_fetched: &HashSet<String>) -> ReadmeRefresh {
        self.refresh_stale_readmes(ReadmeScope::Stale {
            skip: already_fetched,
        })
    }

    fn finish(&mut self, refresh: ReadmeRefresh) {
        finish_readme_follow(self.emit, self.storage, refresh);
    }
}

/// 同步完成那一句。`StarSyncSummary.updated_count` 是「这次同步里已有的收藏的全部个数」，
/// 不是「信息变了的个数」（后端没有逐个比对），所以这一句不写它：只写现在共多少、新增多少、取消收藏多少。
fn sync_complete_message(
    active_count: usize,
    created_count: usize,
    removed_count: usize,
) -> String {
    format!(
        "同步完成：你现在共收藏 {active_count} 个，新增 {created_count} 个，有 {removed_count} 个是你在 GitHub 上取消收藏的（已从资料库隐藏）。"
    )
}

fn sync_github_stars_worker(
    app_handle: tauri::AppHandle,
    request_id: Option<u32>,
) -> Result<StarSyncSummary, String> {
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "sync-stars",
            "sync",
            "auth",
            0,
            0,
            "正在校验 GitHub Token",
            None,
        ),
    );
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let token = match auth::require_github_token() {
        Ok(token) => token,
        Err(error) => {
            storage.mark_github_accounts_disconnected()?;
            return Err(error);
        }
    };
    let user = verify_github_token_for_required_action(&storage, &token)?;
    let account_id = user.id.to_string();
    storage.upsert_github_account(&user)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "sync-stars",
            "sync",
            "fetch",
            0,
            0,
            "正在从 GitHub 拉取 Stars",
            None,
        ),
    );
    let mut scanned_count = 0_usize;
    let lock = github::star_reconciliation_lock(storage.database_path(), &account_id)?;
    let guard = lock.lock().map_err(|_| "收藏同步暂不可用".to_owned())?;
    let repositories = collect_authoritative_star_pages(github::starred_page_size(), |page| {
        let page_items = github::fetch_starred_repositories_page(&token, &account_id, page)?;
        let page_len = page_items.len();
        scanned_count += page_len;
        let estimated_total = if page_len < github::starred_page_size() {
            scanned_count
        } else {
            scanned_count + github::starred_page_size()
        };
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "sync-stars",
                "sync",
                "fetch",
                scanned_count,
                estimated_total,
                format!("正在读取第 {page} 页，已扫描 {scanned_count} 个 Stars"),
                None,
            ),
        );
        Ok(page_items)
    })?;
    repository_snapshot::finish(
        &storage,
        account_id.clone(),
        user.login,
        request_id,
        &repositories,
        |completed| {
            drop(guard);
            emit_task_progress(&app_handle, completed)
        },
        |created_ids, on_scenarios_changed| {
            run_post_sync_steps(
                &mut PostSyncFlow {
                    on_scenarios_changed,
                    storage: &storage,
                    account_id: &account_id,
                    emit: &|event| emit_task_progress(&app_handle, event),
                    fetch: &|repo_id, full_name| github::fetch_readme(&token, repo_id, full_name),
                    now: &std::time::Instant::now,
                    new_star_limits: readme_follow::FetchLimits::for_new_stars(),
                    limits: readme_follow::FetchLimits::for_sync(),
                },
                created_ids,
            );
        },
        |commit| {
            let _ = app_handle.emit(SYNC_SCENARIOS_CHANGED_EVENT, commit);
        },
    )
}

fn collect_authoritative_star_pages<T, FetchPage>(
    page_size: usize,
    mut fetch_page: FetchPage,
) -> Result<Vec<T>, String>
where
    FetchPage: FnMut(u32) -> Result<Vec<T>, String>,
{
    if page_size == 0 {
        return Err("GitHub Stars 分页大小必须大于 0".to_owned());
    }

    let mut repositories = Vec::new();
    let mut page = 1_u32;
    loop {
        let page_items = fetch_page(page)?;
        let page_len = page_items.len();
        repositories.extend(page_items);
        if page_len < page_size {
            return Ok(repositories);
        }
        page = page
            .checked_add(1)
            .ok_or_else(|| "GitHub Stars 分页数量超出支持范围".to_owned())?;
    }
}

#[tauri::command]
async fn fetch_repository_readmes(
    app_handle: tauri::AppHandle,
    request: Option<FetchReadmesRequest>,
) -> Result<ReadmeFetchSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "README 抓取",
        progress_handle,
        "fetch-readmes",
        "readme",
        move || fetch_repository_readmes_worker(app_handle, request),
    )
    .await
}

#[tauri::command]
async fn fetch_repository_readme(
    app_handle: tauri::AppHandle,
    request: RepositoryDetailRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "单仓库 README 抓取",
        progress_handle,
        "fetch-repository-readme",
        "readme",
        move || fetch_repository_readme_worker(app_handle, request),
    )
    .await
}

fn fetch_repository_readme_worker(
    app_handle: tauri::AppHandle,
    request: RepositoryDetailRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let token = auth::require_github_token()?;
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let source =
        storage.get_repository_ai_source(&request.repository_id, Some(&request.account_id))?;

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "fetch-repository-readme",
            "readme",
            "fetch",
            0,
            1,
            format!("正在抓取 {} 的 README", source.full_name),
            Some(source.full_name.clone()),
        ),
    );

    let readme = github::fetch_readme(&token, &source.id, &source.full_name)?
        .ok_or_else(|| format!("{} 没有可缓存的 README", source.full_name))?;
    storage.save_readme(&readme)?;

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "fetch-repository-readme",
            "readme",
            1,
            1,
            format!("{} 的 README 已缓存", source.full_name),
        ),
    );

    storage.get_repository_detail(&source.id, &source.account_id)
}

fn fetch_repository_readmes_worker(
    app_handle: tauri::AppHandle,
    request: Option<FetchReadmesRequest>,
) -> Result<ReadmeFetchSummary, String> {
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let request = request.unwrap_or(FetchReadmesRequest {
        only_missing: None,
        repository_ids: None,
    });
    let repositories = filter_repositories_by_ids(
        storage.list_active_repositories(Some(&account_id))?,
        request.repository_ids,
    );
    let only_missing = request.only_missing.unwrap_or(true);
    let total_count = repositories.len();
    let mut fetched_count = 0_usize;
    let mut skipped_count = 0_usize;
    let mut missing_count = 0_usize;
    let mut failures = Vec::new();

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "fetch-readmes",
            "readme",
            "fetch",
            0,
            total_count,
            if total_count == 0 {
                "没有需要处理的 README 任务".to_owned()
            } else {
                format!("正在并发抓取仓库 README（最多 {README_FETCH_CONCURRENCY} 个并行请求）")
            },
            None,
        ),
    );

    let (fetch_targets, cached_skipped_count, mut preflight_failures) =
        partition_readme_fetch_targets(repositories, only_missing, |repository_id| {
            storage.get_readme_hash(repository_id)
        });
    skipped_count += cached_skipped_count;
    failures.append(&mut preflight_failures);

    let mut processed_count = skipped_count + failures.len();
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "fetch-readmes",
            "readme",
            "fetch",
            processed_count,
            total_count,
            format!(
                "README 解析准备完成：已跳过 {skipped_count} 个缓存项，待处理 {} 个",
                total_count.saturating_sub(processed_count)
            ),
            None,
        ),
    );
    let mut repository_iter = fetch_targets.into_iter();

    loop {
        let batch = repository_iter
            .by_ref()
            .take(README_FETCH_CONCURRENCY)
            .collect::<Vec<_>>();

        if batch.is_empty() {
            break;
        }

        let batch_label = format_repository_batch_label(&batch);
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "fetch-readmes",
                "readme",
                "fetch",
                processed_count,
                total_count,
                format!("正在抓取 README：{batch_label}"),
                None,
            ),
        );

        let handles = batch
            .into_iter()
            .map(|repository| {
                let token = token.clone();
                thread::spawn(move || {
                    let result =
                        github::fetch_readme(&token, &repository.id, &repository.full_name);
                    (repository, result)
                })
            })
            .collect::<Vec<_>>();

        for handle in handles {
            let (repository, result) = match handle.join() {
                Ok(output) => output,
                Err(_) => {
                    processed_count += 1;
                    failures.push(ReadmeFetchFailure {
                        repository_id: "unknown".to_owned(),
                        full_name: "未知仓库".to_owned(),
                        error: "README 抓取线程异常退出".to_owned(),
                    });
                    emit_task_progress(
                        &app_handle,
                        TaskProgressEvent::running(
                            "fetch-readmes",
                            "readme",
                            "fetch",
                            processed_count,
                            total_count,
                            "README 抓取线程异常退出，已记录失败并继续处理后续仓库",
                            None,
                        ),
                    );
                    continue;
                }
            };

            processed_count += 1;
            emit_task_progress(
                &app_handle,
                TaskProgressEvent::running(
                    "fetch-readmes",
                    "readme",
                    "fetch",
                    processed_count,
                    total_count,
                    format!("已处理 {}", repository.full_name),
                    Some(repository.full_name.clone()),
                ),
            );

            match result {
                Ok(Some(readme)) => match storage.get_readme_hash(&repository.id) {
                    Ok(existing_hash)
                        if existing_hash.as_deref() == Some(readme.content_hash.as_str()) =>
                    {
                        skipped_count += 1;
                    }
                    Ok(_) => match storage.save_readme(&readme) {
                        Ok(()) => fetched_count += 1,
                        Err(error) => failures.push(ReadmeFetchFailure {
                            repository_id: repository.id,
                            full_name: repository.full_name,
                            error,
                        }),
                    },
                    Err(error) => failures.push(ReadmeFetchFailure {
                        repository_id: repository.id,
                        full_name: repository.full_name,
                        error,
                    }),
                },
                Ok(None) => missing_count += 1,
                Err(error) => failures.push(ReadmeFetchFailure {
                    repository_id: repository.id,
                    full_name: repository.full_name,
                    error,
                }),
            }
        }
    }
    let completion_message = format!(
        "README 处理完成：更新 {fetched_count} 个，跳过 {skipped_count} 个，缺失 {missing_count} 个，失败 {} 个",
        failures.len()
    );
    let completion_progress = if failures.is_empty() {
        TaskProgressEvent::succeeded(
            "fetch-readmes",
            "readme",
            total_count,
            total_count,
            completion_message,
        )
    } else {
        TaskProgressEvent::partial(
            "fetch-readmes",
            "readme",
            total_count,
            total_count,
            completion_message,
        )
    };
    emit_task_progress(&app_handle, completion_progress);
    record_manual_readme_follow(&storage, fetched_count);

    let failed_count = failures.len();
    Ok(ReadmeFetchSummary {
        total_count,
        fetched_count,
        skipped_count,
        missing_count,
        failed_count,
        failures,
    })
}

fn partition_readme_fetch_targets<F>(
    repositories: Vec<storage::StoredRepository>,
    only_missing: bool,
    mut readme_hash_for: F,
) -> (
    Vec<storage::StoredRepository>,
    usize,
    Vec<ReadmeFetchFailure>,
)
where
    F: FnMut(&str) -> Result<Option<String>, String>,
{
    if !only_missing {
        return (repositories, 0, Vec::new());
    }

    let mut fetch_targets = Vec::new();
    let mut skipped_count = 0_usize;
    let mut failures = Vec::new();

    for repository in repositories {
        match readme_hash_for(&repository.id) {
            Ok(Some(_)) => skipped_count += 1,
            Ok(None) => fetch_targets.push(repository),
            Err(error) => failures.push(ReadmeFetchFailure {
                repository_id: repository.id,
                full_name: repository.full_name,
                error,
            }),
        }
    }

    (fetch_targets, skipped_count, failures)
}

fn format_repository_batch_label(repositories: &[storage::StoredRepository]) -> String {
    let names = repositories
        .iter()
        .take(3)
        .map(|repository| repository.full_name.as_str())
        .collect::<Vec<_>>()
        .join("、");
    let remaining_count = repositories.len().saturating_sub(3);

    if remaining_count > 0 {
        format!("{names}，另 {remaining_count} 个")
    } else {
        names
    }
}

fn filter_repositories_by_ids(
    repositories: Vec<storage::StoredRepository>,
    repository_ids: Option<Vec<String>>,
) -> Vec<storage::StoredRepository> {
    let Some(repository_ids) = repository_ids else {
        return repositories;
    };
    let requested_ids = repository_ids
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect::<HashSet<_>>();
    if requested_ids.is_empty() {
        return repositories;
    }

    repositories
        .into_iter()
        .filter(|repository| requested_ids.contains(repository.id.as_str()))
        .collect()
}

fn progress_current(current: usize, total: usize) -> usize {
    if total == 0 {
        current
    } else {
        current.min(total)
    }
}

#[tauri::command]
fn list_repositories(
    app_handle: tauri::AppHandle,
    request: RepositoryListRequest,
) -> Result<storage::RepositoryListPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    query_repository_page(&storage, request)
}

fn query_repository_page(
    storage: &AppStorage,
    request: RepositoryListRequest,
) -> Result<storage::RepositoryListPage, String> {
    if request.exact_full_name {
        return storage.repository_by_full_name(
            &request.account_id,
            request.keyword.as_deref().unwrap_or_default(),
        );
    }
    storage.list_repository_page(
        request.limit.unwrap_or(1000),
        request.offset.unwrap_or(0),
        storage::RepositoryListFilters {
            account_id: Some(&request.account_id),
            keyword: request.keyword.as_deref(),
            language: request.language.as_deref(),
            tag_id: request.tag_id.as_deref(),
            reading_status: request.reading_status.as_deref(),
        },
    )
}

#[tauri::command]
fn list_repository_languages(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<Vec<String>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.list_repository_languages(Some(&request.account_id))
}

#[tauri::command]
fn get_repository_filter_counts(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<storage::RepositoryFilterCounts, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.get_repository_filter_counts(&request.account_id)
}

#[tauri::command]
fn get_repository_detail(
    app_handle: tauri::AppHandle,
    request: RepositoryDetailRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.get_repository_detail(&request.repository_id, &request.account_id)
}

#[tauri::command]
fn list_tags(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<Vec<storage::TagItem>, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.list_tags(&request.account_id)
}

#[tauri::command]
fn create_tag(
    app_handle: tauri::AppHandle,
    request: CreateTagRequest,
) -> Result<storage::TagItem, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.create_tag(&request.account_id, &request.name, request.color.as_deref())
}

#[tauri::command]
fn update_tag(
    app_handle: tauri::AppHandle,
    request: UpdateTagRequest,
) -> Result<storage::TagItem, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    let tag = storage.update_tag(
        &request.account_id,
        &request.tag_id,
        &request.name,
        request.color.as_deref(),
    )?;
    notify_embedding_maintenance();
    Ok(tag)
}

#[tauri::command]
fn delete_tag(app_handle: tauri::AppHandle, request: DeleteTagRequest) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.delete_tag(&request.account_id, &request.tag_id)?;
    notify_embedding_maintenance();
    Ok(())
}

#[tauri::command]
fn get_repository_annotation(
    app_handle: tauri::AppHandle,
    request: RepositoryAnnotationRequest,
) -> Result<storage::RepositoryAnnotationView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.get_repository_annotation(&request.repository_id, &request.account_id)
}

#[tauri::command]
fn save_repository_annotation(
    app_handle: tauri::AppHandle,
    request: SaveRepositoryAnnotationRequest,
) -> Result<storage::RepositoryAnnotationView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    storage.save_repository_annotation(
        &request.repository_id,
        &request.account_id,
        &request.note_markdown,
        &request.reading_status,
    )
}

#[tauri::command]
fn set_repository_tags(
    app_handle: tauri::AppHandle,
    request: SetRepositoryTagsRequest,
) -> Result<storage::RepositoryAnnotationView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;

    let annotation = storage.set_repository_tags(
        &request.repository_id,
        &request.account_id,
        &request.tag_ids,
    )?;
    notify_embedding_maintenance();
    Ok(annotation)
}

#[tauri::command]
fn get_dashboard_stats(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<storage::DashboardStatsData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.get_dashboard_stats(Some(&request.account_id))
}

#[tauri::command]
fn get_tag_network_data(
    app_handle: tauri::AppHandle,
    request: ListTagsRequest,
) -> Result<storage::TagNetworkData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.get_tag_network_data(Some(&request.account_id))
}

#[tauri::command]
async fn generate_ai_tag_network(
    app_handle: tauri::AppHandle,
    request: GenerateAiTagNetworkRequest,
) -> Result<storage::ApplyAiTagAssignmentsSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "AI 标签网络生成",
        progress_handle,
        "generate-ai-tag-network",
        "ai",
        move || generate_ai_tag_network_worker(app_handle, request),
    )
    .await
}

fn generate_ai_tag_network_worker(
    app_handle: tauri::AppHandle,
    request: GenerateAiTagNetworkRequest,
) -> Result<storage::ApplyAiTagAssignmentsSummary, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    let limit = request.limit.map(|value| value.clamp(1, 1000));
    let sources = storage.list_repository_tagging_sources(&request.account_id, limit)?;

    let repositories = sources
        .into_iter()
        .map(|source| ai::AiTagRepositoryBrief {
            full_name: source.full_name,
            description: source.description,
            language: source.language,
            topics: source.topics,
            ai_summary: source.ai_summary,
            suggested_tags: source.suggested_tags,
            stars_count: source.stars_count,
        })
        .collect::<Vec<_>>();
    if repositories.is_empty() {
        return Err("没有可用于生成标签网络的 Stars 仓库".to_owned());
    }

    let batch_total = repositories
        .chunks(ai::MAX_TAG_NETWORK_REPOSITORIES)
        .count()
        .max(1);
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "generate-ai-tag-network",
            "ai",
            "analyze",
            0,
            batch_total,
            format!(
                "正在基于 {} 个 Stars 简略信息生成标签网络，预计分 {} 批处理",
                repositories.len(),
                batch_total
            ),
            None,
        ),
    );

    let mut assignments = Vec::new();
    let mut failures = Vec::new();
    let mut failed_batch_count = 0_usize;
    let mut consecutive_failures = 0_usize;
    let mut processed_batch_count = 0_usize;
    for (batch_index, batch) in repositories
        .chunks(ai::MAX_TAG_NETWORK_REPOSITORIES)
        .enumerate()
    {
        processed_batch_count = batch_index + 1;
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "generate-ai-tag-network",
                "ai",
                "analyze",
                batch_index,
                batch_total,
                format!(
                    "正在分析第 {} / {} 批 Stars 简略信息（本批 {} 个仓库）",
                    batch_index + 1,
                    batch_total,
                    batch.len()
                ),
                None,
            ),
        );

        match ai::generate_tag_network(&ai_config, batch) {
            Ok(suggestions) => {
                consecutive_failures = 0;
                assignments.extend(suggestions.into_iter().map(|suggestion| {
                    storage::AiTagAssignment {
                        tag_name: suggestion.tag_name,
                        color: suggestion.color,
                        repository_full_names: suggestion.repository_full_names,
                    }
                }));
            }
            Err(error) => {
                failed_batch_count += 1;
                consecutive_failures += 1;
                let failure_message =
                    format!("第 {} / {} 批失败：{error}", batch_index + 1, batch_total);
                failures.push(failure_message.clone());
                emit_task_progress(
                    &app_handle,
                    TaskProgressEvent::running(
                        "generate-ai-tag-network",
                        "ai",
                        "partial-failure",
                        batch_index + 1,
                        batch_total,
                        format!("{failure_message}。已记录失败并继续处理后续批次"),
                        None,
                    ),
                );

                if consecutive_failures >= 3 {
                    let remaining_batch_count = batch_total.saturating_sub(batch_index + 1);
                    if remaining_batch_count > 0 {
                        failures.push(format!(
                            "连续 3 个批次失败，已停止处理剩余 {remaining_batch_count} 个批次"
                        ));
                    }
                    break;
                }
            }
        }
    }

    let assignments = merge_ai_tag_assignments(assignments);
    if assignments.is_empty() {
        let failure_summary = if failures.is_empty() {
            "AI 未返回可用的标签网络结果".to_owned()
        } else {
            failures.join("；")
        };
        return Err(format!("AI 标签网络生成失败：{failure_summary}"));
    }
    let summary = storage.apply_ai_tag_assignments(&request.account_id, &assignments)?;
    if summary.linked_count == 0 {
        return Err(format!(
            "AI 标签网络生成失败：模型返回的仓库名称未匹配到本地 Stars，已跳过 {} 个仓库引用。请重试，或先同步 Stars 后再生成。",
            summary.skipped_repository_count
        ));
    }
    let summary = storage::ApplyAiTagAssignmentsSummary {
        failed_batch_count,
        failures,
        ..summary
    };

    emit_task_progress(
        &app_handle,
        build_ai_tag_network_completion_progress(&summary, processed_batch_count, batch_total),
    );

    Ok(summary)
}

fn build_ai_tag_network_completion_progress(
    summary: &storage::ApplyAiTagAssignmentsSummary,
    processed_batch_count: usize,
    batch_total: usize,
) -> TaskProgressEvent {
    let total = batch_total.max(1);
    let current = processed_batch_count.min(total);
    let message = format_ai_tag_network_success_message(summary);

    if summary.failed_batch_count > 0 {
        TaskProgressEvent::partial("generate-ai-tag-network", "ai", current, total, message)
    } else {
        TaskProgressEvent::succeeded("generate-ai-tag-network", "ai", total, total, message)
    }
}

fn format_ai_tag_network_success_message(
    summary: &storage::ApplyAiTagAssignmentsSummary,
) -> String {
    let base_message = format!(
        "AI 标签网络已生成：{} 个标签，{} 条仓库关联",
        summary.tag_count, summary.linked_count
    );
    if summary.failed_batch_count > 0 {
        format!(
            "{base_message}，{} 个批次失败，可稍后重试补全",
            summary.failed_batch_count
        )
    } else {
        base_message
    }
}

fn merge_ai_tag_assignments(
    assignments: Vec<storage::AiTagAssignment>,
) -> Vec<storage::AiTagAssignment> {
    struct AssignmentAccumulator {
        tag_name: String,
        color: Option<String>,
        repository_full_names: Vec<String>,
        seen_repositories: HashSet<String>,
    }

    let mut order = Vec::new();
    let mut merged: HashMap<String, AssignmentAccumulator> = HashMap::new();
    for assignment in assignments {
        let tag_name = assignment.tag_name.trim();
        if tag_name.is_empty() {
            continue;
        }

        let key = tag_name.to_ascii_lowercase();
        if !merged.contains_key(&key) {
            order.push(key.clone());
        }

        let entry = merged.entry(key).or_insert_with(|| AssignmentAccumulator {
            tag_name: tag_name.to_owned(),
            color: assignment.color.clone(),
            repository_full_names: Vec::new(),
            seen_repositories: HashSet::new(),
        });
        if entry.color.is_none() {
            entry.color = assignment.color;
        }

        for full_name in assignment.repository_full_names {
            let normalized_full_name = full_name.trim();
            if normalized_full_name.is_empty() {
                continue;
            }
            if entry
                .seen_repositories
                .insert(normalized_full_name.to_owned())
            {
                entry
                    .repository_full_names
                    .push(normalized_full_name.to_owned());
            }
        }
    }

    order
        .into_iter()
        .filter_map(|key| merged.remove(&key))
        .filter(|entry| !entry.repository_full_names.is_empty())
        .map(|entry| storage::AiTagAssignment {
            tag_name: entry.tag_name,
            color: entry.color,
            repository_full_names: entry.repository_full_names,
        })
        .collect()
}

#[tauri::command]
fn get_profile_stats(
    app_handle: tauri::AppHandle,
    request: Option<ListTagsRequest>,
) -> Result<storage::ProfileStatsData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    // 使用传入的 account_id 或尝试从 auth state 获取
    let account_id = match request {
        Some(req) => req.account_id,
        None => {
            let token = auth::require_github_token()?;
            let user = auth::verify_github_token(&token)?;
            user.id.to_string()
        }
    };
    storage.get_profile_stats(&account_id)
}

#[tauri::command]
async fn generate_repository_ai_document(
    app_handle: tauri::AppHandle,
    request: GenerateAiDocumentRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "AI 摘要生成",
        progress_handle,
        "generate-ai-document",
        "ai",
        move || generate_repository_ai_document_worker(app_handle, request),
    )
    .await
}

fn generate_repository_ai_document_worker(
    app_handle: tauri::AppHandle,
    request: GenerateAiDocumentRequest,
) -> Result<storage::RepositoryDetailView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    if storage.has_card_document(&request.repository_id)? {
        return Err("这个收藏已经有新版说明了，旧的「生成中文说明」不会再覆盖它，也不会花 token。（以后会提供「重新整理这一张」。）".to_owned());
    }
    let request_id = request
        .request_id
        .unwrap_or_else(|| format!("repository-ai-{}", request.repository_id));
    let account_id = match request.account_id {
        Some(account_id) => account_id,
        None => {
            let token = auth::require_github_token()?;
            let user = auth::verify_github_token(&token)?;
            user.id.to_string()
        }
    };
    let mut source = storage.get_repository_ai_source(&request.repository_id, Some(&account_id))?;
    let needs_readme_fetch = source.readme.is_none();
    let progress_total = if needs_readme_fetch { 2 } else { 1 };
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "repository-ai-document",
        "prepare",
        "started",
        format!("正在准备解析 {}", source.full_name),
        Some(&source.id),
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "generate-ai-document",
            "ai",
            "prepare",
            0,
            progress_total,
            format!("正在准备 {}", source.full_name),
            Some(source.full_name.clone()),
        ),
    );
    let readme = match source.readme.take() {
        Some(readme) => readme,
        None => {
            let token = auth::require_github_token()?;
            emit_ai_stream_status(
                &app_handle,
                &request_id,
                "repository-ai-document",
                "fetch-readme",
                "started",
                format!("正在补抓 {} 的 README", source.full_name),
                Some(&source.id),
            );
            emit_task_progress(
                &app_handle,
                TaskProgressEvent::running(
                    "generate-ai-document",
                    "ai",
                    "fetch-readme",
                    0,
                    progress_total,
                    format!("正在补抓 {} 的 README", source.full_name),
                    Some(source.full_name.clone()),
                ),
            );
            let fetched = github::fetch_readme(&token, &source.id, &source.full_name)?
                .ok_or_else(|| "该仓库没有可用于 AI 摘要的 README".to_owned())?;
            let content_hash = fetched.content_hash.clone();
            let raw_markdown = fetched.raw_markdown.clone();
            let source_path = fetched.source_path.clone();
            let fetched_at = fetched.fetched_at.clone();
            storage.save_readme(&fetched)?;
            storage::RepositoryReadmeView {
                raw_markdown,
                content_hash,
                source_path,
                fetched_at,
            }
        }
    };
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "repository-ai-document",
        "summarize",
        "started",
        format!("正在生成 {} 的中文解析", source.full_name),
        Some(&source.id),
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "generate-ai-document",
            "ai",
            "summarize",
            progress_total.saturating_sub(1),
            progress_total,
            format!("正在生成 {} 的 AI 摘要", source.full_name),
            Some(source.full_name.clone()),
        ),
    );
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    let stream_app_handle = app_handle.clone();
    let stream_request_id = request_id.clone();
    let stream_repository_id = source.id.clone();
    let mut latest_stream_text = String::new();
    let document = ai::summarize_readme_streaming(
        &ai_config,
        &source.full_name,
        source.description.as_deref(),
        &readme.raw_markdown,
        &mut |stage, status, delta, text, message| {
            if let Some(next_text) = text {
                latest_stream_text = next_text.to_owned();
            }
            match status {
                "delta" => {
                    let delta = delta.unwrap_or_default();
                    let text = text.unwrap_or(latest_stream_text.as_str());
                    emit_ai_stream_delta(
                        &stream_app_handle,
                        &stream_request_id,
                        "repository-ai-document",
                        stage,
                        delta,
                        text,
                        Some(&stream_repository_id),
                    );
                }
                _ => emit_ai_stream_status(
                    &stream_app_handle,
                    &stream_request_id,
                    "repository-ai-document",
                    stage,
                    status,
                    message.unwrap_or("AI 解析状态已更新"),
                    Some(&stream_repository_id),
                ),
            }
        },
    )?;

    storage.save_repository_ai_document(storage::RepositoryAiDocumentInput {
        repository_id: &source.id,
        summary_zh: &document.summary_zh,
        readme_zh: document.readme_zh.as_deref(),
        keywords: &document.keywords,
        suggested_tags: &document.suggested_tags,
        model: &document.model,
        prompt_version: &document.prompt_version,
        source_hash: &readme.content_hash,
        input_tokens: document.input_tokens,
        output_tokens: document.output_tokens,
    })?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "generate-ai-document",
            "ai",
            progress_total,
            progress_total,
            format!("{} 的 AI 摘要已生成", source.full_name),
        ),
    );
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "repository-ai-document",
        "done",
        "finished",
        format!("{} 的 AI 解析已生成", source.full_name),
        Some(&source.id),
    );
    storage.get_repository_detail(&source.id, &source.account_id)
}

#[tauri::command]
async fn batch_generate_repository_ai_documents(
    app_handle: tauri::AppHandle,
    request: BatchGenerateAiDocumentsRequest,
) -> Result<BatchAiDocumentSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "增量 AI 摘要生成",
        progress_handle,
        "batch-generate-ai-documents",
        "ai",
        move || batch_generate_repository_ai_documents_worker(app_handle, request),
    )
    .await
}

fn batch_generate_repository_ai_documents_worker(
    app_handle: tauri::AppHandle,
    request: BatchGenerateAiDocumentsRequest,
) -> Result<BatchAiDocumentSummary, String> {
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let BatchGenerateAiDocumentsRequest {
        ai_config,
        limit,
        only_missing,
        repository_ids,
    } = request;
    let ai_config = hydrate_ai_request_config(&app_handle, ai_config)?;
    let only_missing = only_missing.unwrap_or(true);
    let repositories = filter_repositories_by_ids(
        if only_missing {
            storage.list_repositories_requiring_ai_document(&account_id)?
        } else {
            storage.list_active_repositories(Some(&account_id))?
        },
        repository_ids,
    );
    let processing_limit = limit.map(|value| value.clamp(1, 1000));
    let progress_total = processing_limit
        .map(|limit| limit.min(repositories.len()))
        .unwrap_or(repositories.len());
    let mut scanned_count = 0_usize;
    let mut generated_count = 0_usize;
    let mut skipped_count = 0_usize;
    let mut missing_readme_count = 0_usize;
    let mut failures = Vec::new();
    let mut stopped_by_budget: Option<String> = None;
    let mut breaker = BatchBreaker::default();

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "batch-generate-ai-documents",
            "ai",
            "batch",
            0,
            progress_total,
            if only_missing {
                "正在增量解析缺失或内容已更新的 README"
            } else if processing_limit.is_some() {
                "正在按本次上限批量解析 README"
            } else {
                "正在批量解析全部 Stars 的 README"
            },
            None,
        ),
    );

    for repository in repositories.into_iter().take(progress_total) {
        let repository_name = repository.full_name.clone();
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "batch-generate-ai-documents",
                "ai",
                "check",
                progress_current(scanned_count, progress_total),
                progress_total,
                format!("正在检查 {}", repository_name),
                Some(repository_name.clone()),
            ),
        );
        let result = (|| -> Result<BatchItemOutcome, String> {
            if storage.has_card_document(&repository.id)? {
                return Ok(BatchItemOutcome::Skipped);
            }
            let mut source = storage.get_repository_ai_source(&repository.id, Some(&account_id))?;
            if only_missing {
                if let Some(readme) = source.readme.as_ref() {
                    if storage.get_ai_document_source_hash(&source.id)?.as_deref()
                        == Some(readme.content_hash.as_str())
                    {
                        return Ok(BatchItemOutcome::Skipped);
                    }
                }
            }

            emit_task_progress(
                &app_handle,
                TaskProgressEvent::running(
                    "batch-generate-ai-documents",
                    "ai",
                    "analyze",
                    progress_current(scanned_count, progress_total),
                    progress_total,
                    format!("正在分析 {}", source.full_name),
                    Some(source.full_name.clone()),
                ),
            );
            let readme = match source.readme.take() {
                Some(readme) => readme,
                None => {
                    emit_task_progress(
                        &app_handle,
                        TaskProgressEvent::running(
                            "batch-generate-ai-documents",
                            "ai",
                            "fetch-readme",
                            progress_current(scanned_count, progress_total),
                            progress_total,
                            format!("正在抓取 {} 的 README", source.full_name),
                            Some(source.full_name.clone()),
                        ),
                    );
                    let Some(fetched) =
                        github::fetch_readme(&token, &source.id, &source.full_name)?
                    else {
                        return Ok(BatchItemOutcome::MissingReadme);
                    };
                    let readme_view = storage::RepositoryReadmeView {
                        raw_markdown: fetched.raw_markdown.clone(),
                        content_hash: fetched.content_hash.clone(),
                        source_path: fetched.source_path.clone(),
                        fetched_at: fetched.fetched_at.clone(),
                    };
                    storage.save_readme(&fetched)?;
                    readme_view
                }
            };

            if only_missing
                && storage.get_ai_document_source_hash(&source.id)?.as_deref()
                    == Some(readme.content_hash.as_str())
            {
                return Ok(BatchItemOutcome::Skipped);
            }

            emit_task_progress(
                &app_handle,
                TaskProgressEvent::running(
                    "batch-generate-ai-documents",
                    "ai",
                    "summarize",
                    progress_current(scanned_count, progress_total),
                    progress_total,
                    format!("正在让 AI 解析 {}", source.full_name),
                    Some(source.full_name.clone()),
                ),
            );
            let document = ai::summarize_readme(
                &ai_config,
                &source.full_name,
                source.description.as_deref(),
                &readme.raw_markdown,
            )?;
            storage.save_repository_ai_document(storage::RepositoryAiDocumentInput {
                repository_id: &source.id,
                summary_zh: &document.summary_zh,
                readme_zh: document.readme_zh.as_deref(),
                keywords: &document.keywords,
                suggested_tags: &document.suggested_tags,
                model: &document.model,
                prompt_version: &document.prompt_version,
                source_hash: &readme.content_hash,
                input_tokens: document.input_tokens,
                output_tokens: document.output_tokens,
            })?;
            Ok(BatchItemOutcome::Generated)
        })();

        match result {
            Ok(BatchItemOutcome::Generated) => {
                generated_count += 1;
                breaker.succeeded();
            }
            Ok(BatchItemOutcome::Skipped) => skipped_count += 1,
            Ok(BatchItemOutcome::MissingReadme) => missing_readme_count += 1,
            // 额度用完（或被暂停）：后面的每一个都会被同样拒绝，不要把整批都记成失败，到这里停下。
            Err(error) if spend_guard::is_refusal(&error) => {
                stopped_by_budget = Some(error);
                break;
            }
            Err(error) => {
                failures.push(BatchAiDocumentFailure {
                    repository_id: repository.id,
                    full_name: repository.full_name,
                    error: error.clone(),
                });
                if let Some(limit) = breaker.failed(&error, generated_count > 0) {
                    stopped_by_budget = Some(format!(
                        "连续 {limit} 个仓库都失败了，先停下（最后一个错误：{error}）。请检查 AI 引擎设置、账户余额和网络后再试。"
                    ));
                    // 这一个已经试过了，要算进「已处理」
                    scanned_count += 1;
                    break;
                }
            }
        }
        scanned_count += 1;
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "batch-generate-ai-documents",
                "ai",
                "save",
                progress_current(scanned_count, progress_total),
                progress_total,
                format!("已处理 {}", repository_name),
                Some(repository_name),
            ),
        );
    }
    let completion_message = if let Some(reason) = stopped_by_budget.as_deref() {
        format!("已停止：已生成 {generated_count} 个，跳过 {skipped_count} 个。{reason}")
    } else if skipped_count == progress_total {
        "中文说明已经是最新的，不用再整理。".to_owned()
    } else {
        format!(
            "增量 AI 完成：生成 {generated_count} 个，跳过 {skipped_count} 个，缺少 README {missing_readme_count} 个，失败 {} 个",
            failures.len(),
        )
    };
    let completion_progress = if failures.is_empty() && stopped_by_budget.is_none() {
        TaskProgressEvent::succeeded(
            "batch-generate-ai-documents",
            "ai",
            progress_current(scanned_count, progress_total),
            progress_total,
            completion_message,
        )
    } else {
        TaskProgressEvent::partial(
            "batch-generate-ai-documents",
            "ai",
            progress_current(scanned_count, progress_total),
            progress_total,
            completion_message,
        )
    };
    emit_task_progress(&app_handle, completion_progress);

    Ok(BatchAiDocumentSummary {
        total_count: scanned_count,
        generated_count,
        skipped_count,
        missing_readme_count,
        failed_count: failures.len(),
        failures,
    })
}

/// 整批解析的断路器：连续失败太多就停下，别把几百个仓库一个个试完。
/// - 连续 5 个失败：多半是配置的问题（密钥 / 模型 / 额度 / 网络），不是某个仓库的问题；
/// - 成功过一次之后，某个仓库自己的问题（README 太长、内容被服务商拒绝）只按更宽的 20 个算：
///   一小撮特殊仓库不该让每次「增量」都卡在它们前面，但连着 20 个都被拒绝也不对劲（比如账户余额没了）。
const BATCH_STOP_AFTER_FAILURES: usize = 5;
const BATCH_STOP_AFTER_OWN_FAILURES: usize = 20;

#[derive(Default)]
struct BatchBreaker {
    failures: usize,
    own_failures: usize,
}

impl BatchBreaker {
    fn succeeded(&mut self) {
        self.failures = 0;
        self.own_failures = 0;
    }

    /// 记一次失败。该停了就返回触发的上限（连续多少个）。`proven`：这一批里已经成功过。
    fn failed(&mut self, error: &str, proven: bool) -> Option<usize> {
        if proven && ai::is_repository_specific_failure(error) {
            self.own_failures += 1;
            (self.own_failures >= BATCH_STOP_AFTER_OWN_FAILURES)
                .then_some(BATCH_STOP_AFTER_OWN_FAILURES)
        } else {
            self.failures += 1;
            (self.failures >= BATCH_STOP_AFTER_FAILURES).then_some(BATCH_STOP_AFTER_FAILURES)
        }
    }
}

enum BatchItemOutcome {
    Generated,
    Skipped,
    MissingReadme,
}

#[tauri::command]
async fn search_repositories(
    app_handle: tauri::AppHandle,
    request: SearchRepositoriesRequest,
) -> Result<storage::AiSearchResponseData, String> {
    let progress_handle = app_handle.clone();
    run_immediate_blocking_task_with_failure_progress(
        "本地知识搜索",
        progress_handle,
        "ai-search",
        "ai",
        move || search_repositories_worker(app_handle, request),
    )
    .await
}

#[tauri::command]
async fn explain_ai_search_topic(
    app_handle: tauri::AppHandle,
    request: ExplainAiSearchTopicRequest,
) -> Result<String, String> {
    let progress_handle = app_handle.clone();
    run_immediate_blocking_task_with_failure_progress(
        "AI 搜索解释",
        progress_handle,
        "ai-search-explanation",
        "ai",
        move || explain_ai_search_topic_worker(app_handle, request),
    )
    .await
}

fn explain_ai_search_topic_worker(
    app_handle: tauri::AppHandle,
    request: ExplainAiSearchTopicRequest,
) -> Result<String, String> {
    let topic = request.topic.trim().to_owned();
    if topic.is_empty() {
        return Err("请选择要解释的问题".to_owned());
    }
    let request_id = request
        .request_id
        .clone()
        .unwrap_or_else(|| format!("ai-search-explain-{}", current_event_timestamp()));
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "explain",
        "started",
        "正在生成解释",
        None,
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "ai-search-explanation",
            "ai",
            "explain",
            0,
            1,
            format!("正在解释：{topic}"),
            Some(topic.clone()),
        ),
    );
    let ai_config = hydrate_ai_request_config(&app_handle, Some(request.ai_config))?;
    let stream_app_handle = app_handle.clone();
    let mut latest_stream_text = String::new();
    let content = ai::explain_search_topic_streaming(
        &ai_config,
        &topic,
        &mut |stage, status, delta, text, message| {
            if let Some(next_text) = text {
                latest_stream_text = next_text.to_owned();
            }
            match status {
                "delta" => {
                    let delta = delta.unwrap_or_default();
                    let text = text.unwrap_or(latest_stream_text.as_str());
                    emit_ai_stream_delta(
                        &stream_app_handle,
                        &request_id,
                        "ai-search",
                        stage,
                        delta,
                        text,
                        None,
                    );
                }
                _ => emit_ai_stream_status(
                    &stream_app_handle,
                    &request_id,
                    "ai-search",
                    stage,
                    status,
                    message.unwrap_or("AI 解释状态已更新"),
                    None,
                ),
            }
        },
    )?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded("ai-search-explanation", "ai", 1, 1, "解释完成"),
    );
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "done",
        "finished",
        "解释完成",
        None,
    );
    Ok(content)
}

fn search_repositories_worker(
    app_handle: tauri::AppHandle,
    request: SearchRepositoriesRequest,
) -> Result<storage::AiSearchResponseData, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let original_query = request.query.trim().to_owned();
    if let Some(answer) = conversational_query_reply(&original_query) {
        return Ok(storage::AiSearchResponseData {
            query: original_query,
            mode: "conversation".to_owned(),
            results: Vec::new(),
            total_count: 0,
            context_queries_used: Vec::new(),
            context_applied: false,
            ai_enhanced: false,
            ai_query: None,
            ai_rationale_zh: Some("当前内容是对话问候，不应触发仓库召回。".to_owned()),
            ai_error: None,
            answer_zh: Some(answer),
            retrieval_mode: "none".to_owned(),
            vector_applied: false,
            vector_error: None,
        });
    }
    let request_id = request
        .request_id
        .clone()
        .unwrap_or_else(|| format!("ai-search-{}", original_query));
    let context_queries = request.context_queries.unwrap_or_default();
    let context_repository_ids = request.context_repository_ids.unwrap_or_default();
    let ai_config = request.ai_config.clone();
    let progress_total = if ai_config.is_some() { 4 } else { 3 };
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "plan",
        "started",
        if ai_config.is_some() {
            "正在理解你的搜索问题"
        } else {
            "正在准备本地知识搜索"
        },
        None,
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "ai-search",
            "ai",
            "plan",
            0,
            progress_total,
            if ai_config.is_some() {
                "正在理解搜索问题并准备 AI 增强"
            } else {
                "正在准备本地知识搜索"
            },
            Some(original_query.clone()),
        ),
    );
    let (effective_query, metadata) = build_ai_search_query(
        &app_handle,
        &request_id,
        original_query.clone(),
        &context_queries,
        ai_config.clone(),
    )?;
    let should_ai_filter = metadata.ai_enhanced && ai_config.is_some();
    let fallback_metadata = metadata.clone();

    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "vector",
        "started",
        "正在从本地向量索引召回候选仓库",
        None,
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "ai-search",
            "ai",
            "vector",
            progress_total.saturating_sub(2),
            progress_total,
            "正在执行向量召回与严格相关度过滤",
            Some(original_query.clone()),
        ),
    );
    let vector_search = match build_vector_search_scores(
        &app_handle,
        &storage,
        &request.account_id,
        &effective_query,
        request.embedding_config,
        should_ai_filter,
    ) {
        Ok(result) => result,
        Err(error) => VectorSearchOutcome {
            scores: HashMap::new(),
            strict_scores: HashMap::new(),
            error: Some(format!("向量检索已降级：{error}")),
            max_results: 8,
        },
    };
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "vector",
        "finished",
        format!(
            "向量召回完成，获得 {} 个候选仓库",
            vector_search.scores.len()
        ),
        None,
    );

    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "analyze",
        "started",
        "正在核对仓库名称、描述、Topics 和本地摘要",
        None,
    );
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "ai-search",
            "ai",
            "analyze",
            progress_total.saturating_sub(1),
            progress_total,
            "正在融合向量、Stars 元数据、README、AI 摘要、标签和笔记",
            Some(original_query.clone()),
        ),
    );
    let search_limit = if should_ai_filter {
        AI_SEARCH_CANDIDATE_LIMIT
    } else {
        request.limit.unwrap_or(vector_search.max_results)
    };
    let search_max_results = if should_ai_filter {
        AI_SEARCH_CANDIDATE_LIMIT
    } else {
        vector_search.max_results
    };
    let mut response = storage.search_repositories(storage::RepositorySearchOptions {
        query: &effective_query,
        context_queries: &context_queries,
        context_repository_ids: &context_repository_ids,
        limit: search_limit,
        offset: if should_ai_filter {
            0
        } else {
            request.offset.unwrap_or(0)
        },
        max_results: search_max_results,
        candidate_limit: should_ai_filter.then_some(AI_SEARCH_CANDIDATE_LIMIT),
        account_id: Some(&request.account_id),
        vector_scores: &vector_search.scores,
        vector_error: vector_search.error.clone(),
        metadata: Some(metadata),
    })?;
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "analyze",
        "finished",
        format!(
            "本地证据核对完成，保留 {} 个待筛选候选",
            response.total_count
        ),
        None,
    );
    let mut ai_answer_applied = false;
    let mut ai_answer_error = None;
    if response.ai_enhanced && !response.results.is_empty() {
        if let Some(config) = ai_config {
            emit_ai_stream_status(
                &app_handle,
                &request_id,
                "ai-search",
                "answer",
                "started",
                "正在根据检索结果生成回答",
                None,
            );
            let evidence = response
                .results
                .iter()
                .map(|result| ai::AiSearchEvidence {
                    repository_full_name: result.repository.full_name.clone(),
                    description: result.repository.description.clone(),
                    topics: result.repository.topics.clone(),
                    summary_zh: result.ai_summary.clone(),
                })
                .collect::<Vec<_>>();
            match hydrate_ai_request_config(&app_handle, Some(config))
                .and_then(|config| ai::answer_search_results(&config, &original_query, &evidence))
            {
                Ok(answer) => {
                    retain_ai_selected_search_results(&mut response, &answer.repository_full_names);
                    response.answer_zh = Some(answer.answer_zh);
                    ai_answer_applied = true;
                    emit_ai_stream_status(
                        &app_handle,
                        &request_id,
                        "ai-search",
                        "answer",
                        "finished",
                        "已根据检索结果生成回答",
                        None,
                    );
                }
                Err(error) => {
                    eprintln!("AI 搜索筛选失败，已降级到本地证据：{error}");
                    // 被额度拒绝（用完 / 暂停 / 额度是 0）时，原因就是那句话；「去测试 AI 连接」是错的建议
                    let answer_error = if spend_guard::is_refusal(&error) {
                        format!("AI 筛选没有进行，已改用本地证据生成结果。{error}")
                    } else {
                        "AI 筛选未完成，已改用本地证据生成结果。可在设置中测试 AI 连接后重试。"
                            .to_owned()
                    };
                    ai_answer_error = Some(answer_error.clone());
                    emit_ai_stream_status(
                        &app_handle,
                        &request_id,
                        "ai-search",
                        "answer",
                        "fallback",
                        answer_error,
                        None,
                    );
                }
            }
        }
    }
    if !ai_answer_applied {
        if should_ai_filter && ai_answer_error.is_some() {
            response = storage.search_repositories(storage::RepositorySearchOptions {
                query: &effective_query,
                context_queries: &context_queries,
                context_repository_ids: &context_repository_ids,
                limit: request.limit.unwrap_or(vector_search.max_results),
                offset: request.offset.unwrap_or(0),
                max_results: vector_search.max_results,
                candidate_limit: None,
                account_id: Some(&request.account_id),
                vector_scores: &vector_search.strict_scores,
                vector_error: vector_search.error.clone(),
                metadata: Some(fallback_metadata),
            })?;
        }
        if let Some(answer_error) = ai_answer_error {
            response.ai_error = Some(match response.ai_error.take() {
                Some(existing) => format!("{existing}；{answer_error}"),
                None => answer_error,
            });
        }
        limit_search_results(&mut response, AI_SEARCH_FINAL_LIMIT);
        response.answer_zh = Some(build_local_search_answer(&original_query, &response));
    }
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "ai-search",
            "ai",
            progress_total,
            progress_total,
            format!("搜索完成：找到 {} 个匹配仓库", response.total_count),
        ),
    );
    emit_ai_stream_status(
        &app_handle,
        &request_id,
        "ai-search",
        "done",
        "finished",
        format!("搜索完成：找到 {} 个匹配仓库", response.total_count),
        None,
    );
    Ok(response)
}

fn retain_ai_selected_search_results(
    response: &mut storage::AiSearchResponseData,
    repository_full_names: &[String],
) {
    let selected_order = repository_full_names
        .iter()
        .enumerate()
        .map(|(index, name)| (name.to_ascii_lowercase(), index))
        .collect::<HashMap<_, _>>();
    response.results.retain(|result| {
        selected_order.contains_key(&result.repository.full_name.to_ascii_lowercase())
    });
    response.results.sort_by_key(|result| {
        selected_order
            .get(&result.repository.full_name.to_ascii_lowercase())
            .copied()
            .unwrap_or(usize::MAX)
    });
    refresh_search_response_result_state(response);
}

fn limit_search_results(response: &mut storage::AiSearchResponseData, limit: usize) {
    response.results.truncate(limit);
    refresh_search_response_result_state(response);
}

fn refresh_search_response_result_state(response: &mut storage::AiSearchResponseData) {
    response.total_count = response.results.len();
    response.context_applied = response.results.iter().any(|result| {
        result
            .reasons
            .iter()
            .any(|reason| reason.label.starts_with("上下文") || reason.label == "上一轮结果命中")
    });
    response.vector_applied = response.results.iter().any(|result| {
        result
            .reasons
            .iter()
            .any(|reason| reason.label == "语义相似命中")
    });
    response.retrieval_mode = if response.vector_applied {
        "vector+keyword".to_owned()
    } else {
        "keyword".to_owned()
    };
    response.mode = if response.vector_applied && response.ai_enhanced {
        "hybrid".to_owned()
    } else if response.vector_applied {
        "vector".to_owned()
    } else if response.ai_enhanced {
        "ai_enhanced".to_owned()
    } else {
        "local_knowledge".to_owned()
    };
}

fn conversational_query_reply(query: &str) -> Option<String> {
    let normalized = query
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|character| !character.is_whitespace() && !"，。！？,.!?~～".contains(*character))
        .collect::<String>();
    let is_greeting = matches!(
        normalized.as_str(),
        "你好"
            | "您好"
            | "嗨"
            | "哈喽"
            | "hello"
            | "hi"
            | "hey"
            | "谢谢"
            | "感谢"
            | "你是谁"
            | "在吗"
    );
    is_greeting.then(|| {
        "你好！这里用于精准查找你的 GitHub Stars。请描述你想找的项目能力，例如“支持离线缓存的 Rust HTTP 客户端”，我会最多返回 10 个高相关结果。".to_owned()
    })
}

struct VectorSearchOutcome {
    scores: HashMap<String, f64>,
    strict_scores: HashMap<String, f64>,
    error: Option<String>,
    max_results: usize,
}

fn build_vector_search_scores(
    app_handle: &tauri::AppHandle,
    storage: &AppStorage,
    account_id: &str,
    query: &str,
    embedding_config: Option<ai::EmbeddingRequestConfig>,
    allow_broad_candidates: bool,
) -> Result<VectorSearchOutcome, String> {
    let Some(config) = hydrate_embedding_request_config(app_handle, embedding_config)? else {
        return Ok(VectorSearchOutcome {
            scores: HashMap::new(),
            strict_scores: HashMap::new(),
            error: None,
            max_results: 8,
        });
    };
    let cache_dir = app_handle
        .path()
        .app_cache_dir()
        .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
    let service = embedding::EmbeddingService::new(config.clone(), cache_dir);
    service.prepare(&|_| {})?;
    let query_vector = service.embed_query(query)?;
    let storage_model = embedding_storage_model(&config);
    let storage_version = embedding_storage_version(&config);
    let index = vector_index::ZvecRepositoryIndex::from_app_handle(app_handle)?;
    let is_local = config
        .provider
        .trim()
        .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID);
    let request = vector_index::VectorSearchRequest {
        account_id: account_id.to_owned(),
        model: storage_model.clone(),
        vector: query_vector,
        limit: AI_SEARCH_CANDIDATE_LIMIT,
        min_score: vector_candidate_min_score(is_local, config.min_score, allow_broad_candidates),
    };
    let sqlite_state = storage.get_repository_embedding_state(
        account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    let zvec_count = index
        .count(account_id, &storage_model, config.dimensions)
        .ok();
    let zvec_fingerprint = index
        .bucket_fingerprint(account_id, &storage_model, config.dimensions)
        .ok()
        .flatten();
    let mut hits = index.search(&request);
    let should_restore = vector_index_needs_restore(
        hits.is_err(),
        zvec_count,
        sqlite_state.count,
        zvec_fingerprint.as_deref(),
        &sqlite_state.fingerprint,
    );
    if should_restore {
        if sqlite_state.count == 0 {
            index.replace_bucket(account_id, &storage_model, config.dimensions, &[])?;
            hits = Ok(Vec::new());
        } else {
            let stored = storage.list_stored_repository_embeddings(
                account_id,
                &storage_model,
                config.dimensions,
                &storage_version,
            )?;
            let records = stored
                .into_iter()
                .map(|record| vector_index::RepositoryVectorRecord {
                    account_id: record.account_id,
                    repo_id: record.repo_id,
                    source_hash: record.source_hash,
                    model: record.model,
                    vector: record.vector,
                })
                .collect::<Vec<_>>();
            index.replace_bucket(account_id, &storage_model, config.dimensions, &records)?;
            hits = index.search(&request);
        }
    }
    let hits = hits?;
    let scores = hits
        .into_iter()
        .map(|hit| {
            let score = if is_local {
                embedding::normalize_local_similarity(hit.score)
            } else {
                hit.score
            };
            (hit.repo_id, f64::from(score))
        })
        .collect::<HashMap<_, _>>();
    let strict_scores = scores
        .iter()
        .filter(|(_, score)| **score >= f64::from(config.min_score))
        .map(|(repo_id, score)| (repo_id.clone(), *score))
        .collect::<HashMap<_, _>>();
    let message = scores
        .is_empty()
        .then(|| "向量索引尚无达到阈值的候选，已使用严格关键词检索。".to_owned());
    Ok(VectorSearchOutcome {
        scores,
        strict_scores,
        error: message,
        max_results: config.max_results.clamp(1, 10),
    })
}

fn vector_candidate_min_score(
    is_local: bool,
    configured_min_score: f32,
    allow_broad_candidates: bool,
) -> f32 {
    if allow_broad_candidates && is_local {
        embedding::raw_local_similarity_threshold(0.0)
    } else if allow_broad_candidates {
        0.0
    } else if is_local {
        embedding::raw_local_similarity_threshold(configured_min_score)
    } else {
        configured_min_score
    }
}

fn vector_index_needs_restore(
    search_failed: bool,
    zvec_count: Option<usize>,
    sqlite_count: usize,
    zvec_fingerprint: Option<&str>,
    sqlite_fingerprint: &str,
) -> bool {
    search_failed
        || zvec_count != Some(sqlite_count)
        || zvec_fingerprint != Some(sqlite_fingerprint)
}

fn build_local_search_answer(query: &str, response: &storage::AiSearchResponseData) -> String {
    if response.results.is_empty() {
        return format!(
            "没有找到与“{query}”达到相关度门槛的仓库。可以补充技术栈、使用场景或关键能力后再试。"
        );
    }
    let recommendations = response
        .results
        .iter()
        .take(3)
        .map(|result| {
            let summary = result
                .ai_summary
                .as_deref()
                .or(result.repository.description.as_deref())
                .unwrap_or("暂无摘要");
            format!(
                "- {}：{}",
                result.repository.full_name,
                summary.chars().take(100).collect::<String>()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "为“{query}”筛选出 {} 个高相关仓库，优先建议：\n{}",
        response.total_count, recommendations
    )
}

fn build_ai_search_query(
    app_handle: &tauri::AppHandle,
    request_id: &str,
    original_query: String,
    context_queries: &[String],
    ai_config: Option<ai::AiRequestConfig>,
) -> Result<(String, storage::AiSearchMetadata), String> {
    let mut metadata = storage::AiSearchMetadata {
        original_query: original_query.clone(),
        ai_enhanced: false,
        ai_query: None,
        ai_rationale_zh: None,
        ai_error: None,
    };
    let Some(ai_config) = ai_config else {
        return Ok((original_query, metadata));
    };
    if ai_config.provider.trim().eq_ignore_ascii_case("none") {
        return Ok((original_query, metadata));
    }
    if storage::requires_exact_ascii_query_anchor(&original_query) {
        metadata.ai_enhanced = true;
        metadata.ai_query = Some(original_query.clone());
        metadata.ai_rationale_zh =
            Some("短技术词使用完整词精确检索，避免 AI 扩写引入宽泛或无关候选。".to_owned());
        return Ok((original_query, metadata));
    }

    let stream_app_handle = app_handle.clone();
    let mut latest_stream_text = String::new();
    match hydrate_ai_request_config(app_handle, Some(ai_config)).and_then(|config| {
        ai::plan_search_query_streaming(
            &config,
            &original_query,
            context_queries,
            &mut |stage, status, delta, text, message| {
                if let Some(next_text) = text {
                    latest_stream_text = next_text.to_owned();
                }
                match status {
                    "delta" => {
                        let delta = delta.unwrap_or_default();
                        let text = text.unwrap_or(latest_stream_text.as_str());
                        emit_ai_stream_delta(
                            &stream_app_handle,
                            request_id,
                            "ai-search",
                            stage,
                            delta,
                            text,
                            None,
                        );
                    }
                    _ => emit_ai_stream_status(
                        &stream_app_handle,
                        request_id,
                        "ai-search",
                        stage,
                        status,
                        message.unwrap_or("AI 搜索状态已更新"),
                        None,
                    ),
                }
            },
        )
    }) {
        Ok(plan) => {
            let mut terms = vec![plan.search_query.clone()];
            terms.extend(plan.keywords.iter().cloned());
            let effective_query = terms
                .into_iter()
                .map(|term| term.trim().to_owned())
                .filter(|term| !term.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            metadata.ai_enhanced = true;
            metadata.ai_query = Some(effective_query.clone());
            metadata.ai_rationale_zh = Some(plan.rationale_zh);
            emit_ai_stream_status(
                app_handle,
                request_id,
                "ai-search",
                "plan",
                "finished",
                "已经理解问题，开始匹配本地知识库",
                None,
            );
            Ok((effective_query, metadata))
        }
        Err(error) => {
            metadata.ai_error = Some(format!("AI 搜索增强失败，已改用本地知识搜索：{error}"));
            emit_ai_stream_status(
                app_handle,
                request_id,
                "ai-search",
                "plan",
                "failed",
                format!("AI 理解失败，已改用本地知识搜索：{error}"),
                None,
            );
            Ok((original_query, metadata))
        }
    }
}

#[tauri::command]
async fn list_github_rankings(
    app_handle: tauri::AppHandle,
    request: ListGithubRankingsRequest,
) -> Result<RankingPage, String> {
    run_background_task("加载开源榜单", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let page = request.page.unwrap_or(1).max(1);
        let limit = request.limit.unwrap_or(20).clamp(1, 50);
        let language = request
            .language
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let cache_key = format!(
            "{}:{}:{}:{}:{}",
            request.account_id,
            request.kind.trim(),
            language.unwrap_or("all"),
            page,
            limit,
        );
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let cached = storage.get_github_ranking_cache(&cache_key)?;
        let starred_full_names = storage.list_active_repository_full_names(&request.account_id)?;

        if !request.force_refresh.unwrap_or(false) {
            if let Some(cache) = cached.as_ref() {
                if ranking_query::is_ranking_cache_fresh(cache.fetched_at, now) {
                    return parse_cached_ranking_page(cache, false, &starred_full_names);
                }
            }
        }

        let thirty_days_ago = (time::OffsetDateTime::now_utc() - time::Duration::days(30))
            .date()
            .to_string();
        let ninety_days_ago = (time::OffsetDateTime::now_utc() - time::Duration::days(90))
            .date()
            .to_string();
        let one_year_ago = (time::OffsetDateTime::now_utc() - time::Duration::days(365))
            .date()
            .to_string();
        let query = ranking_query::build_global_ranking_query(
            request.kind.trim(),
            language,
            ranking_query::RankingDateThresholds {
                thirty_days_ago: &thirty_days_ago,
                ninety_days_ago: &ninety_days_ago,
                one_year_ago: &one_year_ago,
            },
        )?;
        let token = auth::require_github_token()?;
        match github::search_repository_page(&token, &query, "stars", "desc", page, limit) {
            Ok(result) => {
                let accessible_total = result.total_count.min(1_000);
                let response = RankingPage {
                    kind: request.kind.trim().to_owned(),
                    items: result
                        .items
                        .into_iter()
                        .map(|repository| RankingItem {
                            is_starred: starred_full_names.contains(&repository.full_name),
                            full_name: repository.full_name,
                            description: repository.description,
                            language: repository.language,
                            topics: repository.topics,
                            html_url: repository.html_url,
                            stars_count: repository.stars_count,
                            forks_count: repository.forks_count,
                            pushed_at: repository.pushed_at,
                            starred_at: None,
                        })
                        .collect(),
                    total_count: accessible_total,
                    page,
                    limit,
                    has_more: page.saturating_mul(limit) < accessible_total,
                    generated_at: current_ranking_timestamp()?,
                    is_stale: false,
                    from_cache: false,
                };
                let payload_json = serde_json::to_string(&response)
                    .map_err(|error| format!("GitHub 排行榜缓存序列化失败：{error}"))?;
                storage.save_github_ranking_cache(&cache_key, &payload_json, now)?;
                Ok(response)
            }
            Err(error) => match cached.as_ref() {
                Some(cache) => parse_cached_ranking_page(cache, true, &starred_full_names),
                None => Err(error),
            },
        }
    })
    .await
}

#[tauri::command]
fn list_personal_rankings(
    app_handle: tauri::AppHandle,
    request: ListPersonalRankingsRequest,
) -> Result<RankingPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let page = request.page.unwrap_or(1).max(1);
    let limit = request.limit.unwrap_or(20).clamp(1, 50);
    let repository_page = storage.list_personal_ranking_page(
        limit,
        (page - 1).saturating_mul(limit),
        &request.account_id,
        request.language.as_deref(),
        request.kind.trim(),
    )?;
    let total_count = repository_page.total_count;

    Ok(RankingPage {
        kind: request.kind.trim().to_owned(),
        items: repository_page
            .items
            .into_iter()
            .map(|repository| RankingItem {
                full_name: repository.full_name,
                description: repository.description,
                language: repository.language,
                topics: repository.topics,
                html_url: repository.html_url,
                stars_count: repository.stars_count,
                forks_count: repository.forks_count,
                pushed_at: repository.pushed_at,
                starred_at: Some(repository.starred_at),
                is_starred: true,
            })
            .collect(),
        total_count,
        page,
        limit,
        has_more: page.saturating_mul(limit) < total_count,
        generated_at: current_ranking_timestamp()?,
        is_stale: false,
        from_cache: false,
    })
}

#[tauri::command]
async fn fetch_github_ranking_readme(
    app_handle: tauri::AppHandle,
    request: FetchGithubRankingReadmeRequest,
) -> Result<GithubRecommendationReadme, String> {
    run_background_task("读取排行榜项目介绍", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let full_name = request.full_name.trim().to_owned();
        if let Some(readme) =
            storage.get_github_recommendation_readme(&request.account_id, &full_name)?
        {
            return github_recommendation_readme_response(
                &storage,
                &request.account_id,
                &full_name,
                readme,
                true,
            );
        }

        let token = auth::require_github_token()?;
        let readme = github::fetch_readme(&token, &full_name, &full_name)?
            .ok_or_else(|| format!("{full_name} 暂未提供 README"))?;
        storage.save_github_recommendation_readme(&request.account_id, &full_name, &readme)?;
        github_recommendation_readme_response(
            &storage,
            &request.account_id,
            &full_name,
            readme,
            false,
        )
    })
    .await
}

#[tauri::command]
async fn star_github_ranking_repository(
    app_handle: tauri::AppHandle,
    request: StarGithubRankingRepositoryRequest,
) -> Result<RankingStarResult, String> {
    run_background_task("加入 GitHub Stars", move || {
        let token = auth::require_github_token()?;
        let user = auth::verify_github_token(&token)?;
        if request.account_id != user.id.to_string() {
            return Err("当前 GitHub 账号与排行榜所属账号不一致，请重新连接后再操作。".to_owned());
        }
        let full_name = request.full_name.trim().to_owned();
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let lock = github::star_reconciliation_lock(storage.database_path(), &request.account_id)?;
        let _guard = lock.lock().map_err(|_| "收藏同步暂不可用".to_owned())?;
        github::star_repository(&token, &full_name)?;
        Ok(RankingStarResult {
            full_name,
            is_starred: true,
        })
    })
    .await
}

fn parse_cached_ranking_page(
    cache: &storage::GithubRankingCacheEntry,
    is_stale: bool,
    starred_full_names: &HashSet<String>,
) -> Result<RankingPage, String> {
    let mut response = serde_json::from_str::<RankingPage>(&cache.payload_json)
        .map_err(|error| format!("GitHub 排行榜缓存内容解析失败：{error}"))?;
    response.from_cache = true;
    response.is_stale = is_stale;
    for repository in &mut response.items {
        repository.is_starred = starred_full_names.contains(&repository.full_name);
    }
    Ok(response)
}

fn current_ranking_timestamp() -> Result<String, String> {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|error| format!("排行榜生成时间格式化失败：{error}"))
}

#[tauri::command]
async fn recommend_github_repositories(
    app_handle: tauri::AppHandle,
    request: RecommendGithubRepositoriesRequest,
) -> Result<GithubRecommendationResponse, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "GitHub 相似项目发现",
        progress_handle,
        "recommend-github-repositories",
        "ai",
        move || recommend_github_repositories_worker(app_handle, request),
    )
    .await
}

#[tauri::command]
fn list_github_recommendation_candidates(
    app_handle: tauri::AppHandle,
    request: ListGithubRecommendationCandidatesRequest,
) -> Result<GithubRecommendationPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let candidates = storage.list_github_recommendation_candidates(
        &request.account_id,
        request.status.as_deref(),
        request.category.as_deref(),
        request.limit.unwrap_or(12),
        request.offset.unwrap_or(0),
    )?;

    Ok(GithubRecommendationPage {
        rationale_zh: candidates.rationale_zh,
        queries: candidates.queries,
        results: candidates.repositories,
        total_count: candidates.total_count,
        limit: candidates.limit,
        offset: candidates.offset,
        categories: candidates.categories,
    })
}

#[tauri::command]
fn update_github_recommendation_candidate_status(
    app_handle: tauri::AppHandle,
    request: UpdateGithubRecommendationCandidateRequest,
) -> Result<storage::GithubRecommendationCandidateState, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.update_github_recommendation_candidate_status(
        &request.account_id,
        &request.full_name,
        &request.status,
    )
}

#[tauri::command]
async fn fetch_github_recommendation_readme(
    app_handle: tauri::AppHandle,
    request: FetchGithubRecommendationReadmeRequest,
) -> Result<GithubRecommendationReadme, String> {
    run_background_task("读取推荐项目介绍", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let full_name = request.full_name.trim().to_owned();
        ensure_github_recommendation_candidate(&storage, &request.account_id, &full_name)?;

        if !request.force_refresh.unwrap_or(false) {
            if let Some(readme) =
                storage.get_github_recommendation_readme(&request.account_id, &full_name)?
            {
                return github_recommendation_readme_response(
                    &storage,
                    &request.account_id,
                    &full_name,
                    readme,
                    true,
                );
            }
        }

        let token = auth::require_github_token()?;
        let readme = github::fetch_readme(&token, &full_name, &full_name)?
            .ok_or_else(|| format!("{full_name} 暂未提供 README"))?;
        storage.save_github_recommendation_readme(&request.account_id, &full_name, &readme)?;
        github_recommendation_readme_response(
            &storage,
            &request.account_id,
            &full_name,
            readme,
            false,
        )
    })
    .await
}

#[tauri::command]
async fn translate_github_recommendation_readme(
    app_handle: tauri::AppHandle,
    request: TranslateGithubRecommendationReadmeRequest,
) -> Result<ai::AiReadmeTranslation, String> {
    run_background_task("翻译推荐项目介绍", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let full_name = request.full_name.trim().to_owned();
        ensure_github_recommendation_candidate(&storage, &request.account_id, &full_name)?;
        let readme = storage
            .get_github_recommendation_readme(&request.account_id, &full_name)?
            .ok_or_else(|| "请先加载项目 README，再生成中文翻译。".to_owned())?;
        if !request.force_refresh.unwrap_or(false) {
            if let Some(translation) = storage.get_github_recommendation_translation(
                &request.account_id,
                &full_name,
                &readme.content_hash,
            )? {
                return Ok(cached_github_translation_response(translation));
            }
        }

        let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
        let translation = ai::translate_readme(&ai_config, &full_name, &readme.raw_markdown)?;
        storage.save_github_recommendation_translation(
            &request.account_id,
            &full_name,
            &readme.content_hash,
            &translation.markdown_zh,
            &translation.model,
            translation.input_tokens,
            translation.output_tokens,
            translation.source_char_count,
            translation.translated_char_count,
            translation.is_truncated,
        )?;
        Ok(translation)
    })
    .await
}

fn ensure_github_recommendation_candidate(
    storage: &AppStorage,
    account_id: &str,
    full_name: &str,
) -> Result<(), String> {
    let candidate_exists = storage
        .list_github_recommendation_candidate_states(account_id, &[full_name.to_owned()])?
        .contains_key(full_name);
    if candidate_exists {
        Ok(())
    } else {
        Err("推荐候选项目不存在，请刷新发现列表后重试。".to_owned())
    }
}

fn github_recommendation_readme_response(
    storage: &AppStorage,
    account_id: &str,
    full_name: &str,
    readme: github::ReadmeDocument,
    from_cache: bool,
) -> Result<GithubRecommendationReadme, String> {
    let translation = storage
        .get_github_recommendation_translation(account_id, full_name, &readme.content_hash)?
        .map(cached_github_translation_response);
    Ok(GithubRecommendationReadme {
        full_name: full_name.to_owned(),
        raw_markdown: readme.raw_markdown,
        source_path: readme.source_path,
        fetched_at: readme.fetched_at,
        from_cache,
        translation,
    })
}

fn cached_github_translation_response(
    translation: storage::GithubRecommendationCachedTranslation,
) -> ai::AiReadmeTranslation {
    ai::AiReadmeTranslation {
        markdown_zh: translation.markdown_zh,
        model: translation.model,
        input_tokens: translation.input_tokens,
        output_tokens: translation.output_tokens,
        source_char_count: translation.source_char_count,
        translated_char_count: translation.translated_char_count,
        is_truncated: translation.is_truncated,
    }
}

#[tauri::command]
async fn star_github_recommendation_candidate(
    app_handle: tauri::AppHandle,
    request: StarGithubRecommendationCandidateRequest,
) -> Result<storage::GithubRecommendationCandidateState, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "加入 GitHub Stars",
        progress_handle,
        "star-github-recommendation-candidate",
        "sync",
        move || star_github_recommendation_candidate_worker(app_handle, request),
    )
    .await
}

fn star_github_recommendation_candidate_worker(
    app_handle: tauri::AppHandle,
    request: StarGithubRecommendationCandidateRequest,
) -> Result<storage::GithubRecommendationCandidateState, String> {
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    if request.account_id != account_id {
        return Err(
            "当前 GitHub 账号与候选项目所属账号不一致，请重新连接账号后再操作。".to_owned(),
        );
    }

    let storage = AppStorage::from_app_handle(&app_handle)?;
    let full_name = request.full_name.trim().to_owned();
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "star-github-recommendation-candidate",
            "sync",
            "github-star",
            0,
            2,
            format!("正在确认推荐候选 {}", full_name),
            Some(full_name.clone()),
        ),
    );
    let candidate = storage
        .list_github_recommendation_candidate_states(&account_id, std::slice::from_ref(&full_name))?
        .remove(&full_name)
        .ok_or_else(|| "推荐候选项目不存在，请重新发现后再操作。".to_owned())?;

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "star-github-recommendation-candidate",
            "sync",
            "github-star",
            1,
            2,
            format!("正在加入 {} 到 GitHub Stars", candidate.full_name),
            Some(candidate.full_name.clone()),
        ),
    );
    let lock = github::star_reconciliation_lock(storage.database_path(), &account_id)?;
    let _guard = lock.lock().map_err(|_| "收藏同步暂不可用".to_owned())?;
    github::star_repository(&token, &full_name)?;
    let next_candidate = storage.update_github_recommendation_candidate_status(
        &account_id,
        &candidate.full_name,
        "starred",
    )?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "star-github-recommendation-candidate",
            "sync",
            2,
            2,
            format!("{} 已加入 GitHub Stars", candidate.full_name),
        ),
    );

    Ok(next_candidate)
}

fn recommend_github_repositories_worker(
    app_handle: tauri::AppHandle,
    request: RecommendGithubRepositoriesRequest,
) -> Result<GithubRecommendationResponse, String> {
    let selected_repository_ids = normalize_recommendation_reference_ids(
        request.repository_ids,
        GITHUB_RECOMMENDATION_REFERENCE_LIMIT,
    );
    if selected_repository_ids.is_empty() {
        return Err("请先选择至少一个仓库".to_owned());
    }

    let token = auth::require_github_token()?;
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    let sources = storage
        .list_repository_tagging_sources_by_ids(&request.account_id, &selected_repository_ids)?;
    if sources.is_empty() {
        return Err("选中的仓库不存在或不属于当前账号".to_owned());
    }

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "recommend-github-repositories",
            "ai",
            "plan",
            0,
            sources.len(),
            "正在根据选中仓库生成 GitHub 搜索策略",
            None,
        ),
    );

    let selected_full_names = sources
        .iter()
        .map(|source| source.full_name.clone())
        .collect::<HashSet<_>>();
    let existing_full_names = storage.list_active_repository_full_names(&request.account_id)?;
    let briefs = sources
        .into_iter()
        .map(|source| ai::AiTagRepositoryBrief {
            full_name: source.full_name,
            description: source.description,
            language: source.language,
            topics: source.topics,
            ai_summary: source.ai_summary,
            suggested_tags: source.suggested_tags,
            stars_count: source.stars_count,
        })
        .collect::<Vec<_>>();
    let plan = ai::plan_github_recommendations(&ai_config, &briefs)?;
    let limit = request.limit.unwrap_or(12).clamp(1, 30);
    let per_query = ((limit + plan.queries.len()).max(6) / plan.queries.len()).clamp(5, 10);
    let mut seen_full_names = HashSet::new();
    let mut results = Vec::new();
    let mut search_failures = Vec::new();

    for (index, query) in plan.queries.iter().enumerate() {
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "recommend-github-repositories",
                "ai",
                "github-search",
                index + 1,
                plan.queries.len(),
                format!("正在搜索 GitHub：{query}"),
                None,
            ),
        );

        let repositories = match github::search_repositories(&token, query, per_query) {
            Ok(repositories) => repositories,
            Err(error) => {
                search_failures.push(GithubRecommendationSearchFailure {
                    query: query.clone(),
                    error,
                });
                continue;
            }
        };

        for repository in repositories {
            if selected_full_names.contains(&repository.full_name)
                || existing_full_names.contains(&repository.full_name)
                || !seen_full_names.insert(repository.full_name.clone())
            {
                continue;
            }

            results.push(repository);
            if results.len() >= limit {
                break;
            }
        }

        if results.len() >= limit {
            break;
        }
    }

    if results.is_empty() && search_failures.len() == plan.queries.len() {
        return Err(format_recommendation_search_failure(&search_failures));
    }

    let candidate_states = storage.replace_github_recommendation_candidates(
        &request.account_id,
        &plan.rationale_zh,
        &plan.queries,
        &results,
    )?;
    for repository in &mut results {
        if let Some(candidate_state) = candidate_states.get(&repository.full_name) {
            repository.candidate_id = Some(candidate_state.id.clone());
            repository.candidate_status = Some(candidate_state.status.clone());
        }
    }

    let completion_message = if search_failures.is_empty() {
        format!("已找到 {} 个 GitHub 候选项目", results.len())
    } else {
        format!(
            "已找到 {} 个 GitHub 候选项目，{} 个搜索式暂未完成",
            results.len(),
            search_failures.len(),
        )
    };

    let completion_progress = build_github_recommendation_completion_progress(
        results.len(),
        limit,
        search_failures.len(),
        completion_message,
    );
    emit_task_progress(&app_handle, completion_progress);

    Ok(GithubRecommendationResponse {
        rationale_zh: plan.rationale_zh,
        queries: plan.queries,
        search_failures,
        results,
    })
}

fn format_recommendation_search_failure(
    search_failures: &[GithubRecommendationSearchFailure],
) -> String {
    let first_failure = search_failures
        .first()
        .map(|failure| format!("首个失败搜索式：{}，原因：{}", failure.query, failure.error))
        .unwrap_or_else(|| "没有返回可用候选项目。".to_owned());

    format!(
        "GitHub 相似项目发现失败：所有 GitHub 搜索式都未完成。{first_failure} 请检查网络连接、GitHub Token 权限或稍后重试。"
    )
}

fn build_github_recommendation_completion_progress(
    result_count: usize,
    _limit: usize,
    search_failure_count: usize,
    message: impl Into<String>,
) -> TaskProgressEvent {
    let completed_count = result_count.max(1);
    let message = message.into();

    if search_failure_count > 0 {
        TaskProgressEvent::partial(
            "recommend-github-repositories",
            "ai",
            completed_count,
            completed_count,
            message,
        )
    } else {
        TaskProgressEvent::succeeded(
            "recommend-github-repositories",
            "ai",
            completed_count,
            completed_count,
            message,
        )
    }
}

fn normalize_recommendation_reference_ids(
    repository_ids: Vec<String>,
    limit: usize,
) -> Vec<String> {
    let mut seen_repository_ids = HashSet::new();
    let mut normalized_repository_ids = Vec::new();
    for repository_id in repository_ids {
        let repository_id = repository_id.trim().to_owned();
        if repository_id.is_empty() || !seen_repository_ids.insert(repository_id.clone()) {
            continue;
        }
        normalized_repository_ids.push(repository_id);
        if normalized_repository_ids.len() >= limit {
            break;
        }
    }

    normalized_repository_ids
}

#[tauri::command]
async fn export_annotation_gist(
    app_handle: tauri::AppHandle,
) -> Result<GistAnnotationExportSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Gist 注解导出",
        progress_handle,
        "export-annotation-gist",
        "backup",
        move || export_annotation_gist_worker(app_handle),
    )
    .await
}

fn export_annotation_gist_worker(
    app_handle: tauri::AppHandle,
) -> Result<GistAnnotationExportSummary, String> {
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-annotation-gist",
            "backup",
            "auth",
            0,
            4,
            "正在校验 GitHub Token",
            Some("GitHub Gist".to_owned()),
        ),
    );
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    let storage = AppStorage::from_app_handle(&app_handle)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-annotation-gist",
            "backup",
            "prepare",
            1,
            4,
            "正在读取本地注解快照",
            Some("GitHub Gist".to_owned()),
        ),
    );
    let snapshot = storage.export_annotation_snapshot(&account_id)?;
    let tag_count = snapshot.tags.len();
    let repository_count = snapshot.repositories.len();
    let snapshot_json = serde_json::to_string_pretty(&snapshot)
        .map_err(|error| format!("注解快照序列化失败：{error}"))?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-annotation-gist",
            "backup",
            "save",
            2,
            4,
            format!("正在创建 Gist 备份：{tag_count} 个标签，{repository_count} 条仓库注解"),
            Some("GitHub Gist".to_owned()),
        ),
    );
    let gist = github::create_annotation_gist(&token, &snapshot_json)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "export-annotation-gist",
            "backup",
            4,
            4,
            format!("注解已导出到 Gist {}", gist.gist_id),
        ),
    );

    Ok(GistAnnotationExportSummary {
        gist_id: gist.gist_id,
        html_url: gist.html_url,
        tag_count,
        repository_count,
    })
}

#[tauri::command]
async fn import_annotation_gist(
    app_handle: tauri::AppHandle,
    request: ImportAnnotationGistRequest,
) -> Result<GistAnnotationImportSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Gist 注解导入",
        progress_handle,
        "import-annotation-gist",
        "backup",
        move || import_annotation_gist_worker(app_handle, request),
    )
    .await
}

fn import_annotation_gist_worker(
    app_handle: tauri::AppHandle,
    request: ImportAnnotationGistRequest,
) -> Result<GistAnnotationImportSummary, String> {
    let gist_id = request.gist_id.trim().to_owned();
    if gist_id.is_empty() {
        return Err("请输入 Gist ID".to_owned());
    }
    let gist_label = format!("Gist {gist_id}");
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "auth",
            0,
            4,
            "正在校验 GitHub Token",
            Some(gist_label.clone()),
        ),
    );
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "fetch",
            1,
            4,
            "正在读取 Gist 备份",
            Some(gist_label.clone()),
        ),
    );
    let snapshot_json = github::fetch_annotation_gist(&token, &gist_id)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "parse",
            2,
            4,
            "正在解析 Gist 注解快照",
            Some(gist_label.clone()),
        ),
    );
    let snapshot = serde_json::from_str::<storage::AnnotationSnapshot>(&snapshot_json)
        .map_err(|error| format!("注解快照解析失败：{error}"))?;
    let storage = AppStorage::from_app_handle(&app_handle)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-annotation-gist",
            "backup",
            "save",
            3,
            4,
            "正在写入本地注解数据库",
            Some(gist_label.clone()),
        ),
    );
    let summary = storage.import_annotation_snapshot(&account_id, &snapshot)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "import-annotation-gist",
            "backup",
            4,
            4,
            format!(
                "注解已导入：{} 个标签，{} 条仓库注解",
                summary.tag_count, summary.repository_count
            ),
        ),
    );

    Ok(GistAnnotationImportSummary {
        tag_count: summary.tag_count,
        repository_count: summary.repository_count,
        skipped_repository_count: summary.skipped_repository_count,
    })
}

#[tauri::command]
async fn export_repository_library_gist(
    app_handle: tauri::AppHandle,
) -> Result<GistRepositoryLibraryExportSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Gist 仓库清单导出",
        progress_handle,
        "export-repository-library-gist",
        "backup",
        move || export_repository_library_gist_worker(app_handle),
    )
    .await
}

fn export_repository_library_gist_worker(
    app_handle: tauri::AppHandle,
) -> Result<GistRepositoryLibraryExportSummary, String> {
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-repository-library-gist",
            "backup",
            "auth",
            0,
            4,
            "正在校验 GitHub Token",
            Some("GitHub Gist".to_owned()),
        ),
    );
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.upsert_github_account(&user)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-repository-library-gist",
            "backup",
            "prepare",
            1,
            4,
            "正在读取本地仓库清单",
            Some("GitHub Gist".to_owned()),
        ),
    );
    let snapshot = storage.export_repository_library_snapshot(&account_id)?;
    let tag_count = snapshot.tags.len();
    let repository_count = snapshot.repositories.len();
    let snapshot_json = serde_json::to_string_pretty(&snapshot)
        .map_err(|error| format!("仓库快照序列化失败：{error}"))?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "export-repository-library-gist",
            "backup",
            "save",
            2,
            4,
            format!("正在创建 Gist 备份：{repository_count} 个仓库，{tag_count} 个标签"),
            Some("GitHub Gist".to_owned()),
        ),
    );
    let gist = github::create_repository_library_gist(&token, &snapshot_json)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "export-repository-library-gist",
            "backup",
            4,
            4,
            format!("仓库清单已导出到 Gist {}", gist.gist_id),
        ),
    );

    Ok(GistRepositoryLibraryExportSummary {
        gist_id: gist.gist_id,
        html_url: gist.html_url,
        tag_count,
        repository_count,
    })
}

#[tauri::command]
async fn import_repository_library_gist(
    app_handle: tauri::AppHandle,
    request: ImportAnnotationGistRequest,
) -> Result<GistRepositoryLibraryImportSummary, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "Gist 仓库清单导入",
        progress_handle,
        "import-repository-library-gist",
        "backup",
        move || import_repository_library_gist_worker(app_handle, request),
    )
    .await
}

fn import_repository_library_gist_worker(
    app_handle: tauri::AppHandle,
    request: ImportAnnotationGistRequest,
) -> Result<GistRepositoryLibraryImportSummary, String> {
    let gist_id = request.gist_id.trim().to_owned();
    if gist_id.is_empty() {
        return Err("请输入 Gist ID".to_owned());
    }
    let gist_label = format!("Gist {gist_id}");
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "auth",
            0,
            4,
            "正在校验 GitHub Token",
            Some(gist_label.clone()),
        ),
    );
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "fetch",
            1,
            4,
            "正在读取 Gist 仓库清单",
            Some(gist_label.clone()),
        ),
    );
    let snapshot_json = github::fetch_repository_library_gist(&token, &gist_id)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "parse",
            2,
            4,
            "正在解析 Gist 仓库快照",
            Some(gist_label.clone()),
        ),
    );
    let snapshot = serde_json::from_str::<storage::RepositoryLibrarySnapshot>(&snapshot_json)
        .map_err(|error| format!("仓库快照解析失败：{error}"))?;
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.upsert_github_account(&user)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "import-repository-library-gist",
            "backup",
            "save",
            3,
            4,
            "正在写入本地仓库清单",
            Some(gist_label.clone()),
        ),
    );
    let summary = storage.import_repository_library_snapshot(&account_id, &snapshot)?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "import-repository-library-gist",
            "backup",
            4,
            4,
            format!(
                "仓库清单已导入：新增 {} 个，更新 {} 个",
                summary.created_repository_count, summary.updated_repository_count
            ),
        ),
    );

    Ok(GistRepositoryLibraryImportSummary {
        tag_count: summary.tag_count,
        repository_count: summary.repository_count,
        created_repository_count: summary.created_repository_count,
        updated_repository_count: summary.updated_repository_count,
    })
}

fn enforce_dev_data_isolation(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let identifier = app.config().identifier.clone();
    auth::configure_credential_service(&identifier);
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("应用数据目录解析失败，已停止启动，避免误开正式库：{error}"))?;
    if dev_guard::must_refuse_production_data_dir(cfg!(debug_assertions), &identifier, &data_dir) {
        return Err(dev_guard::production_data_dir_refusal_message().into());
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            enforce_dev_data_isolation(app.handle())?;
            // 恢复必须在任何数据库连接之前：后面的嵌入维护和 AppStorage 都会开库。
            let restore_ready = apply_pending_restore_at_startup(app.handle())?;
            if dev_guard::is_dev_identifier(&app.config().identifier) {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_title("Fox Stars Lab Dev");
                }
            }
            // 旧版 AI 功能（整批解析、标签网络、AI 搜索……）和队列共用同一个每日额度：
            // 必须在起任何后台线程、打开数据库之前装上闸，并且只靠路径，不依赖数据库能不能打开。
            // 以前装在「打开数据库成功」的分支里，那一步失败时闸门就一直是开着的。
            match AppStorage::database_path_from_app_handle(app.handle()) {
                Ok(path) => spend_guard::install(&path),
                Err(error) => eprintln!("额度闸门没有装上，旧版 AI 功能会被拒绝：{error}"),
            }
            start_embedding_maintenance(app.handle().clone());
            if let Ok(storage) = AppStorage::from_app_handle(app.handle()) {
                let _ = local_api::start_if_enabled(storage.database_path());
                let database_path = storage.database_path().to_path_buf();
                let settings_handle = app.handle().clone();
                // 闭包只被放进处理器，这里不调用，所以启动时不读钥匙串。
                let handler = card_handler::RepoCardHandler::new(Arc::new(move || {
                    load_card_ai_config(&settings_handle)
                }));
                item_commands::observe(app.handle().clone());
                let worker = jobs::start_worker(&database_path, vec![Arc::new(handler)]);
                app.manage(worker);
                if restore_ready {
                    durable_followups::start(storage);
                }
                // 场景：补种子，库里还没有规则归类时给全部有效仓库做一次（不联网、不读钥匙串、不花钱）。
                // 放在后台线程里，失败只记日志，不挡启动。
                let scenarios_db = database_path.clone();
                std::thread::spawn(move || {
                    match scenarios::ensure_initial_classification(&scenarios_db) {
                        Ok(Some(stats)) => eprintln!(
                            "场景首次归类完成：{} 个仓库，写入 {} 条",
                            stats.repositories, stats.assigned
                        ),
                        Ok(None) => {}
                        Err(error) => eprintln!("场景首次归类没有完成：{error}"),
                    }
                });
            }
            start_auto_backup(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_backend_status,
            get_today_overview,
            get_today_actions,
            list_workspace_cards,
            get_workspace_detail,
            search_command_palette,
            list_ai_jobs,
            pause_ai_queue,
            resume_ai_queue,
            retry_failed_ai_jobs,
            cancel_ai_job,
            set_ai_daily_budget,
            get_ai_queue_status,
            get_local_api_status,
            mcp_setup::mcp_setup_status,
            local_captures::preview_local_capture,
            local_captures::save_local_capture,
            local_captures::list_local_captures,
            local_captures::archive_local_capture,
            local_captures::star_local_repository,
            set_local_api_enabled,
            get_local_api_token,
            rotate_local_api_token,
            get_local_api_capture_token,
            rotate_local_api_capture_token,
            get_local_api_search_token,
            rotate_local_api_search_token,
            export_library_csv,
            prepare_knowledge,
            commit_capture_batch,
            save_capture_source,
            get_capture_source,
            save_capture_source_body,
            collect_capture_candidates,
            preview_capture,
            list_inbox,
            fetch_inbox_pending,
            set_inbox_status,
            set_inbox_note,
            get_graph_overview,
            solve_problem,
            solve_v2,
            solve_rerank_v2,
            create_reference_pack,
            build_reference_pack_v2,
            copy_item_for_codex,
            create_dev_backup,
            list_backups,
            create_backup_now,
            request_restore_backup,
            get_backup_status,
            export_library_markdown,
            log_repository_usage,
            list_ranking_board,
            get_health_summary,
            refresh_ranking_sources,
            set_repository_reading_status,
            merge_knowledge_concepts,
            search_library_semantic,
            enqueue_missing_cards,
            confirm_library_card,
            regenerate_library_card,
            get_ai_automation,
            set_ai_automation,
            enqueue_cards_now,
            start_full_scan,
            stop_full_scan,
            list_scenarios,
            reclassify_scenarios,
            set_repository_scenario,
            list_discover,
            refresh_discover,
            list_discover_feed,
            refresh_discover_feed,
            search_discover_github,
            get_repo_community,
            list_library_cards,
            get_library_item,
            list_library_view,
            get_library_detail,
            item_commands::get_item_progress,
            item_commands::retry_item_step,
            set_library_reading,
            get_today_view,
            extract_links_from_text,
            get_app_identity,
            open_data_directory,
            macos_notice::macos_update_notice,
            get_github_auth_state,
            save_github_token,
            clear_github_token,
            has_ai_api_key,
            save_ai_api_key,
            clear_ai_api_key,
            has_embedding_api_key,
            save_embedding_api_key,
            clear_embedding_api_key,
            test_embedding_connection,
            get_embedding_runtime_status,
            enable_local_embedding,
            disable_embedding_runtime,
            retry_embedding_setup,
            delete_local_embedding_model,
            rebuild_vector_index,
            get_vector_index_status,
            get_app_settings,
            save_app_settings,
            clear_app_settings,
            clear_local_database,
            open_external_url,
            test_ai_connection,
            diagnose_ai_request,
            list_ai_models,
            check_runtime_readiness,
            sync_github_stars,
            fetch_repository_readme,
            fetch_repository_readmes,
            list_repositories,
            list_repository_languages,
            get_repository_filter_counts,
            get_repository_detail,
            list_tags,
            create_tag,
            update_tag,
            delete_tag,
            get_repository_annotation,
            save_repository_annotation,
            set_repository_tags,
            export_annotation_gist,
            import_annotation_gist,
            export_repository_library_gist,
            import_repository_library_gist,
            get_dashboard_stats,
            get_tag_network_data,
            generate_ai_tag_network,
            get_profile_stats,
            generate_repository_ai_document,
            batch_generate_repository_ai_documents,
            explain_ai_search_topic,
            search_repositories,
            list_github_rankings,
            list_personal_rankings,
            fetch_github_ranking_readme,
            commands::capture_inbox::star_inbox_repository,
            commands::capture_inbox::reconcile_inbox_repository,
            star_github_ranking_repository,
            recommend_github_repositories,
            list_github_recommendation_candidates,
            update_github_recommendation_candidate_status,
            fetch_github_recommendation_readme,
            translate_github_recommendation_readme,
            star_github_recommendation_candidate,
            local_scan::scan_local_capabilities,
        ])
        .run(tauri::generate_context!())
        .expect("Tauri 应用运行失败");
}

#[cfg(test)]
mod repository_snapshot_tests;
#[cfg(test)]
mod sync_contract_tests;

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
            api_key: "secret-key".to_owned(),
        };
        let serialized = serde_json::to_string(&credential).expect("凭据测试数据应可序列化");

        assert_eq!(
            embedding_api_key_from_serialized(&serialized, "openai\nhttps://api.openai.com/v1")
                .as_deref(),
            Some("secret-key")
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
                "apiKey": "sk-secret",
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
        let source = include_str!("lib.rs");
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
        assert_eq!(version, "2.2.1");
    }
}
