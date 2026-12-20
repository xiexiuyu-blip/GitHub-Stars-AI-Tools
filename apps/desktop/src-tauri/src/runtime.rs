//! Shared runtime contracts, progress events and background-task gates.
use crate::storage::AppStorage;
use crate::*;

pub(crate) const SYNC_SCENARIOS_CHANGED_EVENT: &str = "sync-scenarios-changed";
pub(crate) const TASK_PROGRESS_EVENT: &str = "task-progress";
pub(crate) const AI_STREAM_EVENT: &str = "ai-stream";
pub(crate) const APP_DISPLAY_NAME: &str = "Fox Stars Lab";
pub(crate) const APP_BUNDLE_NAME: &str = "Fox Stars Lab.app";
pub(crate) const APP_DMG_FILE_PATTERN: &str = "Fox-Stars-Lab_<version>.dmg";
pub(crate) const APP_REPOSITORY_URL: &str =
    "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/tree/fox-product-lab";
pub(crate) const APP_UPDATE_ENDPOINT: &str =
    "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/latest/download/latest.json";
pub(crate) const EMBEDDING_RUNTIME_EVENT: &str = "embedding-runtime-status";
pub(crate) const README_FETCH_CONCURRENCY: usize = 6;
pub(crate) const GITHUB_RECOMMENDATION_REFERENCE_LIMIT: usize = 8;
pub(crate) const AI_SEARCH_CANDIDATE_LIMIT: usize = 30;
pub(crate) const AI_SEARCH_FINAL_LIMIT: usize = 10;
pub(crate) const DEFAULT_OPENAI_EMBEDDING_BASE_URL: &str = "https://api.openai.com/v1";
pub(crate) const APP_SETTINGS_FILE: &str = "fox-stars-lab.settings.json";
pub(crate) const GITHUB_AUTH_STATE_TOTAL_TIMEOUT_SECONDS: u64 = 25;
pub(crate) const GITHUB_CONNECT_TOTAL_TIMEOUT_SECONDS: u64 = 25;
pub(crate) static BACKGROUND_TASK_QUEUE: OnceLock<(Mutex<BackgroundTaskQueueState>, Condvar)> =
    OnceLock::new();
pub(crate) static EMBEDDING_MAINTENANCE_WAKE: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();

#[derive(Deserialize, Serialize)]
pub(crate) struct StoredEmbeddingApiCredential {
    pub(crate) scope: String,
    pub(crate) api_key: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackendStatus {
    pub(crate) backend: &'static str,
    pub(crate) storage: &'static str,
    pub(crate) worker: &'static str,
    pub(crate) provider: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppIdentity {
    pub(crate) display_name: String,
    pub(crate) bundle_identifier: String,
    pub(crate) app_bundle_name: &'static str,
    pub(crate) dmg_file_pattern: &'static str,
    pub(crate) data_dir: String,
    pub(crate) config_dir: String,
    pub(crate) database_file: &'static str,
    pub(crate) database_path: String,
    pub(crate) settings_file: &'static str,
    pub(crate) settings_path: String,
    pub(crate) credential_service: String,
    pub(crate) annotation_gist_file: &'static str,
    pub(crate) update_endpoint: &'static str,
    pub(crate) repository_url: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StarSyncSummary {
    pub(crate) account_id: String,
    pub(crate) scenarios_changed: bool,
    pub(crate) account_login: String,
    pub(crate) active_count: usize,
    pub(crate) created_count: usize,
    pub(crate) updated_count: usize,
    pub(crate) removed_count: usize,
    pub(crate) scanned_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReadmeFetchSummary {
    pub(crate) total_count: usize,
    pub(crate) fetched_count: usize,
    pub(crate) skipped_count: usize,
    pub(crate) missing_count: usize,
    pub(crate) failed_count: usize,
    pub(crate) failures: Vec<ReadmeFetchFailure>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReadmeFetchFailure {
    pub(crate) repository_id: String,
    pub(crate) full_name: String,
    pub(crate) error: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FetchReadmesRequest {
    pub(crate) only_missing: Option<bool>,
    pub(crate) repository_ids: Option<Vec<String>>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StarSyncCommit {
    pub(crate) request_id: u32,
    pub(crate) account_id: String,
    pub(crate) created_count: usize,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskProgressEvent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sync_commit: Option<StarSyncCommit>,
    pub(crate) task_id: &'static str,
    pub(crate) task_type: &'static str,
    pub(crate) status: &'static str,
    pub(crate) stage: &'static str,
    pub(crate) current: usize,
    pub(crate) total: usize,
    pub(crate) message: String,
    pub(crate) repository_name: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AiStreamEvent {
    pub(crate) request_id: String,
    pub(crate) task_type: &'static str,
    pub(crate) stage: String,
    pub(crate) status: String,
    pub(crate) delta: Option<String>,
    pub(crate) text: Option<String>,
    pub(crate) message: Option<String>,
    pub(crate) repository_id: Option<String>,
    pub(crate) created_at: String,
}

impl TaskProgressEvent {
    pub(crate) fn running(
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

    pub(crate) fn succeeded(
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

    pub(crate) fn partial(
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

    pub(crate) fn failed(
        task_id: &'static str,
        task_type: &'static str,
        message: impl Into<String>,
    ) -> Self {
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

pub(crate) fn emit_task_progress(app_handle: &tauri::AppHandle, payload: TaskProgressEvent) {
    let _ = app_handle.emit(TASK_PROGRESS_EVENT, payload);
}

pub(crate) fn emit_ai_stream(app_handle: &tauri::AppHandle, payload: AiStreamEvent) {
    let _ = app_handle.emit(AI_STREAM_EVENT, payload);
}

pub(crate) fn emit_ai_stream_status(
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

pub(crate) fn emit_ai_stream_delta(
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

pub(crate) fn current_event_timestamp() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

pub(crate) struct BackgroundTaskGuard {
    pub(crate) task_label: &'static str,
    pub(crate) ticket: u64,
}

pub(crate) struct BackgroundTaskQueueState {
    pub(crate) running_task_label: Option<&'static str>,
    pub(crate) next_ticket: u64,
    pub(crate) serving_ticket: u64,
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

pub(crate) fn background_task_queue() -> &'static (Mutex<BackgroundTaskQueueState>, Condvar) {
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

pub(crate) fn acquire_background_task(
    task_label: &'static str,
) -> Result<BackgroundTaskGuard, String> {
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

pub(crate) async fn run_background_task<T, F>(
    task_label: &'static str,
    operation: F,
) -> Result<T, String>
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

pub(crate) async fn run_background_task_with_failure_progress<T, F>(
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

pub(crate) async fn run_immediate_blocking_task_with_failure_progress<T, F>(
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
pub(crate) struct GistAnnotationExportSummary {
    pub(crate) gist_id: String,
    pub(crate) html_url: String,
    pub(crate) tag_count: usize,
    pub(crate) repository_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GistAnnotationImportSummary {
    pub(crate) tag_count: usize,
    pub(crate) repository_count: usize,
    pub(crate) skipped_repository_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GistRepositoryLibraryExportSummary {
    pub(crate) gist_id: String,
    pub(crate) html_url: String,
    pub(crate) tag_count: usize,
    pub(crate) repository_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GistRepositoryLibraryImportSummary {
    pub(crate) tag_count: usize,
    pub(crate) repository_count: usize,
    pub(crate) created_repository_count: usize,
    pub(crate) updated_repository_count: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepositoryListRequest {
    #[serde(default)]
    pub(crate) exact_full_name: bool,
    pub(crate) limit: Option<usize>,
    pub(crate) offset: Option<usize>,
    pub(crate) account_id: String,
    pub(crate) keyword: Option<String>,
    pub(crate) language: Option<String>,
    pub(crate) tag_id: Option<String>,
    pub(crate) reading_status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListTagsRequest {
    pub(crate) account_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateTagRequest {
    pub(crate) account_id: String,
    pub(crate) name: String,
    pub(crate) color: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateTagRequest {
    pub(crate) account_id: String,
    pub(crate) tag_id: String,
    pub(crate) name: String,
    pub(crate) color: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeleteTagRequest {
    pub(crate) account_id: String,
    pub(crate) tag_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepositoryAnnotationRequest {
    pub(crate) account_id: String,
    pub(crate) repository_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepositoryDetailRequest {
    pub(crate) account_id: String,
    pub(crate) repository_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SaveRepositoryAnnotationRequest {
    pub(crate) account_id: String,
    pub(crate) repository_id: String,
    pub(crate) note_markdown: String,
    pub(crate) reading_status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetRepositoryTagsRequest {
    pub(crate) account_id: String,
    pub(crate) repository_id: String,
    pub(crate) tag_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GenerateAiDocumentRequest {
    pub(crate) repository_id: String,
    pub(crate) account_id: Option<String>,
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
    pub(crate) request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BatchGenerateAiDocumentsRequest {
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
    pub(crate) limit: Option<usize>,
    pub(crate) only_missing: Option<bool>,
    pub(crate) repository_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GenerateAiTagNetworkRequest {
    pub(crate) account_id: String,
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
    pub(crate) limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TestAiConnectionRequest {
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
    pub(crate) request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiagnoseAiRequest {
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListAiModelsRequest {
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeReadinessCheckRequest {
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeReadinessCheckResult {
    pub(crate) storage: RuntimeReadinessCheckItem,
    pub(crate) settings: RuntimeReadinessCheckItem,
    pub(crate) github: RuntimeReadinessCheckItem,
    pub(crate) stars: RuntimeReadinessCheckItem,
    pub(crate) readme: RuntimeReadinessCheckItem,
    pub(crate) ai: RuntimeReadinessCheckItem,
    /// 已经不检查了：对应的功能在新界面里没有入口，检查它只会白花 AI 费用，所以不再调用 AI，固定是「没检查」。
    /// 字段还留着，是因为设置页（`pages/settings.tsx`）和 `types.ts` 还按这两个键取值；
    /// 那两处去掉这两项之后，这两个字段（和 `readiness_retired`）可以一起删。
    pub(crate) tag_network: RuntimeReadinessCheckItem,
    /// 同上。
    pub(crate) recommendation: RuntimeReadinessCheckItem,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeReadinessCheckItem {
    pub(crate) status: String,
    pub(crate) message: String,
    pub(crate) detail: Option<String>,
    pub(crate) action: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BatchAiDocumentSummary {
    pub(crate) total_count: usize,
    pub(crate) generated_count: usize,
    pub(crate) skipped_count: usize,
    pub(crate) missing_readme_count: usize,
    pub(crate) failed_count: usize,
    pub(crate) failures: Vec<BatchAiDocumentFailure>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BatchAiDocumentFailure {
    pub(crate) repository_id: String,
    pub(crate) full_name: String,
    pub(crate) error: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchRepositoriesRequest {
    pub(crate) query: String,
    pub(crate) limit: Option<usize>,
    pub(crate) offset: Option<usize>,
    pub(crate) account_id: String,
    pub(crate) context_queries: Option<Vec<String>>,
    pub(crate) context_repository_ids: Option<Vec<String>>,
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
    pub(crate) embedding_config: Option<ai::EmbeddingRequestConfig>,
    pub(crate) request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TestEmbeddingConnectionRequest {
    pub(crate) embedding_config: ai::EmbeddingRequestConfig,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RebuildVectorIndexRequest {
    pub(crate) account_id: String,
    pub(crate) embedding_config: Option<ai::EmbeddingRequestConfig>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VectorIndexStatusRequest {
    pub(crate) account_id: String,
    pub(crate) embedding_config: Option<ai::EmbeddingRequestConfig>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EmbeddingRuntimeRequest {
    pub(crate) account_id: String,
    pub(crate) embedding_config: Option<ai::EmbeddingRequestConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VectorIndexBuildSummary {
    pub(crate) total_count: usize,
    pub(crate) indexed_count: usize,
    pub(crate) restored_count: usize,
    pub(crate) skipped_count: usize,
    pub(crate) failed_count: usize,
    pub(crate) failures: Vec<String>,
    #[serde(skip_serializing)]
    pub(crate) failed_repository_ids: Vec<String>,
}

pub(crate) enum VectorBuildState {
    Restored,
    Indexed,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VectorIndexStatusData {
    pub(crate) enabled: bool,
    pub(crate) model: Option<String>,
    pub(crate) dimensions: Option<usize>,
    pub(crate) sqlite_count: usize,
    pub(crate) zvec_count: usize,
    pub(crate) ready: bool,
    pub(crate) message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExplainAiSearchTopicRequest {
    pub(crate) topic: String,
    pub(crate) ai_config: ai::AiRequestConfig,
    pub(crate) request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecommendGithubRepositoriesRequest {
    pub(crate) account_id: String,
    pub(crate) repository_ids: Vec<String>,
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
    pub(crate) limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListGithubRecommendationCandidatesRequest {
    pub(crate) account_id: String,
    pub(crate) status: Option<String>,
    pub(crate) category: Option<String>,
    pub(crate) limit: Option<usize>,
    pub(crate) offset: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpdateGithubRecommendationCandidateRequest {
    pub(crate) account_id: String,
    pub(crate) full_name: String,
    pub(crate) status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StarGithubRecommendationCandidateRequest {
    pub(crate) account_id: String,
    pub(crate) full_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FetchGithubRecommendationReadmeRequest {
    pub(crate) account_id: String,
    pub(crate) full_name: String,
    pub(crate) force_refresh: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TranslateGithubRecommendationReadmeRequest {
    pub(crate) account_id: String,
    pub(crate) full_name: String,
    pub(crate) ai_config: Option<ai::AiRequestConfig>,
    pub(crate) force_refresh: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListGithubRankingsRequest {
    pub(crate) account_id: String,
    pub(crate) kind: String,
    pub(crate) language: Option<String>,
    pub(crate) page: Option<usize>,
    pub(crate) limit: Option<usize>,
    pub(crate) force_refresh: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListPersonalRankingsRequest {
    pub(crate) account_id: String,
    pub(crate) kind: String,
    pub(crate) language: Option<String>,
    pub(crate) page: Option<usize>,
    pub(crate) limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FetchGithubRankingReadmeRequest {
    pub(crate) account_id: String,
    pub(crate) full_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StarGithubRankingRepositoryRequest {
    pub(crate) account_id: String,
    pub(crate) full_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GithubRecommendationResponse {
    pub(crate) rationale_zh: String,
    pub(crate) queries: Vec<String>,
    pub(crate) search_failures: Vec<GithubRecommendationSearchFailure>,
    pub(crate) results: Vec<github::GitHubRepositoryRecommendation>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GithubRecommendationPage {
    pub(crate) rationale_zh: String,
    pub(crate) queries: Vec<String>,
    pub(crate) results: Vec<github::GitHubRepositoryRecommendation>,
    pub(crate) total_count: usize,
    pub(crate) limit: usize,
    pub(crate) offset: usize,
    pub(crate) categories: Vec<storage::GithubRecommendationCategoryCount>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GithubRecommendationReadme {
    pub(crate) full_name: String,
    pub(crate) raw_markdown: String,
    pub(crate) source_path: String,
    pub(crate) fetched_at: String,
    pub(crate) from_cache: bool,
    pub(crate) translation: Option<ai::AiReadmeTranslation>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RankingItem {
    pub(crate) full_name: String,
    pub(crate) description: Option<String>,
    pub(crate) language: Option<String>,
    pub(crate) topics: Vec<String>,
    pub(crate) html_url: String,
    pub(crate) stars_count: u64,
    pub(crate) forks_count: u64,
    pub(crate) pushed_at: Option<String>,
    pub(crate) starred_at: Option<String>,
    pub(crate) is_starred: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RankingPage {
    pub(crate) kind: String,
    pub(crate) items: Vec<RankingItem>,
    pub(crate) total_count: usize,
    pub(crate) page: usize,
    pub(crate) limit: usize,
    pub(crate) has_more: bool,
    pub(crate) generated_at: String,
    pub(crate) is_stale: bool,
    pub(crate) from_cache: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RankingStarResult {
    pub(crate) full_name: String,
    pub(crate) is_starred: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GithubRecommendationSearchFailure {
    pub(crate) query: String,
    pub(crate) error: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImportAnnotationGistRequest {
    pub(crate) gist_id: String,
}
