use crate::auth;
use crate::background::run_immediate_blocking_task_with_failure_progress;
use crate::events::{emit_task_progress, TaskProgressEvent};
use crate::storage::AppStorage;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

// 仅串行化凭据和连接状态的本机更新，远端验真不占锁。
fn credential_change() -> Result<MutexGuard<'static, ()>, String> {
    static CHANGE: Mutex<()> = Mutex::new(());
    CHANGE
        .lock()
        .map_err(|_| "账号连接暂时不可用，请重启应用。".into())
}

const GITHUB_AUTH_STATE_TOTAL_TIMEOUT_SECONDS: u64 = 25;

const GITHUB_CONNECT_TOTAL_TIMEOUT_SECONDS: u64 = 25;

#[tauri::command]
pub(crate) async fn get_github_auth_state(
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
    let epoch = storage.generation().github_epoch()?;
    let auth_check = auth::get_auth_state_check()?;
    let _change = credential_change()?;
    if timeout_guard.load(Ordering::SeqCst) || storage.generation().github_epoch()? != epoch {
        return restore_cached_github_auth_state(&storage);
    }
    if let Some(user) = auth_check.state.user.as_ref() {
        // 今日和主窗口都会复查当前账号。被动验真同一身份不作重连。
        if !storage.is_current_github_account(&user.id.to_string())? {
            storage.upsert_github_account(user)?;
        }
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
        crate::reading::invalidate();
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

pub(crate) fn verify_github_token_for_required_action(
    storage: &AppStorage,
    token: &str,
) -> Result<auth::GitHubUser, String> {
    verify_session(
        storage,
        || auth::verify_github_token(token),
        auth::clear_github_token,
    )
}

pub(super) fn verify_session(
    storage: &AppStorage,
    verify: impl FnOnce() -> Result<auth::GitHubUser, String>,
    clear: impl FnOnce() -> Result<(), String>,
) -> Result<auth::GitHubUser, String> {
    storage.check_github()?;
    let result = verify();
    let _change = credential_change()?;
    let _active = storage.generation().enter()?;
    storage.check_github()?;
    match result {
        Ok(user) => Ok(user),
        Err(error) => {
            if !auth::can_restore_cached_user_after_auth_error(&error) {
                clear().map_err(|clear_error| {
                    format!("{error}；本机 GitHub Token 清理失败：{clear_error}")
                })?;
                crate::reading::invalidate();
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
pub(crate) async fn save_github_token(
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
    // 验证和写入令牌前先进入活动世代，整个连接期间不允许清库。
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let epoch = storage.generation().github_epoch()?;
    let token = token.trim();
    let user = auth::verify_github_token_for_connect(token)?;
    let _change = credential_change()?;
    if timeout_guard.load(Ordering::SeqCst) || storage.generation().github_epoch()? != epoch {
        return Err("连接已更新或超时，请确认当前账号。".into());
    }
    auth::save_github_token_to_secure_store(token)?;
    crate::reading::invalidate();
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
pub(crate) async fn run_keychain_blocking<T, F>(job: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|error| format!("钥匙串操作没有执行完：{error}"))?
}

#[tauri::command]
pub(crate) async fn clear_github_token(app_handle: tauri::AppHandle) -> Result<(), String> {
    run_keychain_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let _change = credential_change()?;
        auth::clear_github_token()?;
        crate::reading::invalidate();
        storage.mark_github_accounts_disconnected()
    })
    .await
}
