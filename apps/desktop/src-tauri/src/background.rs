use crate::commands::embedding_maintenance::notify_embedding_maintenance;
use crate::events::{emit_task_progress, TaskProgressEvent};
use std::sync::{Condvar, Mutex, OnceLock};

static BACKGROUND_TASK_QUEUE: OnceLock<(Mutex<BackgroundTaskQueueState>, Condvar)> =
    OnceLock::new();

pub(crate) struct BackgroundTaskGuard {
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

#[cfg(test)]
mod tests;
