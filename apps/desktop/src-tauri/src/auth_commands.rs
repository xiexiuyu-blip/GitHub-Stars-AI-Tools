//! auth commands.
use crate::*;

#[tauri::command]
pub(crate) fn get_backend_status() -> BackendStatus {
    BackendStatus {
        backend: "本地服务已就绪",
        storage: "本地数据库已就绪",
        worker: "后台任务队列已就绪",
        provider: "AI 接口已支持 OpenAI 与 Anthropic 协议",
    }
}

#[tauri::command]
pub(crate) fn open_data_directory(app_handle: tauri::AppHandle) -> Result<(), String> {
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
pub(crate) fn get_app_identity(app_handle: tauri::AppHandle) -> Result<AppIdentity, String> {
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

pub(crate) fn get_github_auth_state_worker(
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

pub(crate) fn restore_cached_github_auth_state(
    storage: &AppStorage,
) -> Result<auth::GitHubAuthState, String> {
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

pub(crate) fn save_github_token_worker(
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

pub(crate) fn clear_github_token_after_account_cache_failure(error: String) -> String {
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
        auth::clear_github_token()?;
        let storage = AppStorage::from_app_handle(&app_handle)?;
        storage.mark_github_accounts_disconnected()
    })
    .await
}
