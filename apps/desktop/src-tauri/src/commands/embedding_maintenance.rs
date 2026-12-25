use crate::commands::ai_config::load_saved_embedding_request_config;
use crate::commands::embedding_runtime::{read_local_runtime_status, run_local_embedding_setup};
use crate::embedding;
use crate::storage::AppStorage;
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

static EMBEDDING_MAINTENANCE_WAKE: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();

fn embedding_maintenance_wake() -> &'static (Mutex<bool>, Condvar) {
    EMBEDDING_MAINTENANCE_WAKE.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

pub(crate) fn notify_embedding_maintenance() {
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

pub(crate) fn start_embedding_maintenance(
    app_handle: tauri::AppHandle,
    generation: crate::storage::DatabaseGeneration,
) {
    thread::spawn(move || loop {
        {
            let Ok(_db) = generation.enter() else { break };
            let _ = run_embedding_maintenance_once(&app_handle);
        }
        wait_for_embedding_maintenance();
    });
}
