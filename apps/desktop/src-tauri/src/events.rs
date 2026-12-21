use serde::Serialize;
use tauri::Emitter;

pub(crate) const SYNC_SCENARIOS_CHANGED_EVENT: &str = "sync-scenarios-changed";

pub(crate) const TASK_PROGRESS_EVENT: &str = "task-progress";

const AI_STREAM_EVENT: &str = "ai-stream";

pub(crate) const EMBEDDING_RUNTIME_EVENT: &str = "embedding-runtime-status";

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

fn emit_ai_stream(app_handle: &tauri::AppHandle, payload: AiStreamEvent) {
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

pub(crate) fn progress_current(current: usize, total: usize) -> usize {
    if total == 0 {
        current
    } else {
        current.min(total)
    }
}
