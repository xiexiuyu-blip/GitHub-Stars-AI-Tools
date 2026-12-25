use crate::commands::ai_config::load_saved_embedding_request_config;
use crate::commands::embedding_runtime::{read_local_runtime_status, run_local_embedding_setup};
use crate::embedding;
use crate::storage::AppStorage;
use std::sync::{Condvar, LazyLock, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Default, Clone, Copy)]
struct Revision {
    settings: u64,
    work: u64,
    closed: bool,
}

#[derive(Default)]
struct Wake {
    revision: Mutex<Revision>,
    changed: Condvar,
}
static WAKE: LazyLock<Wake> = LazyLock::new(Wake::default);

impl Wake {
    fn update(&self, change: impl FnOnce(&mut Revision)) {
        if let Ok(mut state) = self.revision.lock() {
            change(&mut state);
            self.changed.notify_all();
        }
    }
    fn run(&self, interval: Duration, mut tick: impl FnMut() -> Option<bool>) {
        // 先取版本再读取配置，避免在读取与入睡之间错过通知。睡眠期间不持有数据库使用权。
        while let Some(before) = self.revision.lock().ok().map(|v| *v) {
            if before.closed {
                return;
            }
            let Some(enabled) = tick() else { return };
            let Ok(now) = self.revision.lock() else {
                return;
            };
            let unchanged = |s: &mut Revision| !s.closed && s.settings == before.settings;
            if enabled {
                if self
                    .changed
                    .wait_timeout_while(now, interval, |s| unchanged(s) && s.work == before.work)
                    .is_err()
                {
                    return;
                }
            } else if self.changed.wait_while(now, unchanged).is_err() {
                return;
            }
        }
    }
}

pub(crate) fn notify_embedding_maintenance() {
    WAKE.update(|s| s.work = s.work.wrapping_add(1));
}
pub(crate) fn settings_changed() {
    WAKE.update(|s| s.settings = s.settings.wrapping_add(1));
}
pub(crate) fn shutdown() {
    WAKE.update(|s| s.closed = true);
}

fn run_embedding_maintenance_once(
    app_handle: &tauri::AppHandle,
    config: crate::ai::EmbeddingRequestConfig,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(app_handle)?;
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

pub(crate) fn start_embedding_maintenance(
    app_handle: tauri::AppHandle,
    generation: crate::storage::DatabaseGeneration,
) {
    if generation.on_retire(settings_changed).is_err() {
        return;
    }
    thread::spawn(move || {
        WAKE.run(Duration::from_secs(30), || {
            let _db = generation.enter().ok()?;
            let Some(config) = load_saved_embedding_request_config(&app_handle)
                .ok()
                .flatten()
            else {
                return Some(false);
            };
            if !config.enabled
                || !config
                    .provider
                    .trim()
                    .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
            {
                return Some(false);
            }
            let _ = run_embedding_maintenance_once(&app_handle, config);
            Some(true)
        })
    });
}

#[cfg(test)]
mod tests;
