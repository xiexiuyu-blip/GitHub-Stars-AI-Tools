//! settings commands.
use crate::*;

#[tauri::command]
pub(crate) async fn get_vector_index_status(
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
pub(crate) fn get_app_settings(
    app_handle: tauri::AppHandle,
) -> Result<Option<serde_json::Value>, String> {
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
pub(crate) fn save_app_settings(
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
pub(crate) fn clear_app_settings(app_handle: tauri::AppHandle) -> Result<(), String> {
    let settings_path = app_settings_path(&app_handle)?;
    if settings_path.exists() {
        fs::remove_file(settings_path).map_err(|error| format!("应用设置清理失败：{error}"))?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn clear_local_database(app_handle: tauri::AppHandle) -> Result<(), String> {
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

pub(crate) fn app_settings_path(
    app_handle: &tauri::AppHandle,
) -> Result<std::path::PathBuf, String> {
    let config_dir = app_handle
        .path()
        .app_config_dir()
        .map_err(|error| format!("应用设置目录初始化失败：{error}"))?;

    Ok(config_dir.join(APP_SETTINGS_FILE))
}

/// 只读设置文件。给自动整理状态用，不读钥匙串，也不看密钥字段。
pub(crate) fn read_app_settings_value(
    app_handle: &tauri::AppHandle,
) -> Result<serde_json::Value, String> {
    let settings_path = app_settings_path(app_handle)?;
    if !settings_path.exists() {
        return Ok(serde_json::json!({}));
    }
    let content =
        fs::read_to_string(&settings_path).map_err(|error| format!("应用设置读取失败：{error}"))?;
    serde_json::from_str(&content).map_err(|error| format!("应用设置解析失败：{error}"))
}

pub(crate) fn display_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub(crate) fn sanitize_app_settings_value(mut settings: serde_json::Value) -> serde_json::Value {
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
pub(crate) fn open_external_url(url: String) -> Result<(), String> {
    let normalized_url = normalize_external_url(&url)?;
    open_url_in_system_browser(&normalized_url)
}

pub(crate) fn normalize_external_url(url: &str) -> Result<String, String> {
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

pub(crate) fn open_url_in_system_browser(url: &str) -> Result<(), String> {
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
pub(crate) async fn test_ai_connection(
    app_handle: tauri::AppHandle,
    request: TestAiConnectionRequest,
) -> Result<ai::AiSummaryDocument, String> {
    run_background_task("AI 配置测试", move || {
        test_ai_connection_worker(app_handle, request)
    })
    .await
}

pub(crate) fn test_ai_connection_worker(
    app_handle: tauri::AppHandle,
    request: TestAiConnectionRequest,
) -> Result<ai::AiSummaryDocument, String> {
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    let request_id = request
        .request_id
        .unwrap_or_else(|| format!("ai-config-test-{}", current_event_timestamp()));
    run_ai_connection_probe(&app_handle, &request_id, &ai_config)
}

pub(crate) fn run_ai_connection_probe(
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
pub(crate) fn diagnose_ai_request(
    app_handle: tauri::AppHandle,
    request: DiagnoseAiRequest,
) -> Result<ai::AiRequestDiagnostics, String> {
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    Ok(ai::diagnose_request_config(&ai_config))
}

#[tauri::command]
pub(crate) async fn list_ai_models(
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
pub(crate) async fn check_runtime_readiness(
    app_handle: tauri::AppHandle,
    request: RuntimeReadinessCheckRequest,
) -> Result<RuntimeReadinessCheckResult, String> {
    run_background_task("运行检查", move || {
        check_runtime_readiness_worker(app_handle, request)
    })
    .await
}

pub(crate) fn check_runtime_readiness_worker(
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

pub(crate) fn check_runtime_storage(storage: &AppStorage) -> RuntimeReadinessCheckItem {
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

pub(crate) fn check_runtime_settings_storage(
    app_handle: &tauri::AppHandle,
) -> RuntimeReadinessCheckItem {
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
pub(crate) fn check_runtime_settings_dir(settings_dir: &Path) -> RuntimeReadinessCheckItem {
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

pub(crate) fn check_runtime_readme(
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

pub(crate) const READINESS_STORAGE_FIX: &str = "先到「设置 → 自动整理与备份」看看有没有可以恢复的备份。没有的话，到「设置 → 通用」点「清空本机数据」后重新打开应用（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。还是不行，请检查应用的数据文件夹能不能读写。";

pub(crate) fn readiness_reason(error: String) -> Option<String> {
    Some(format!("原因：{error}"))
}

// 资料库文件

pub(crate) fn readiness_storage_ready(total_count: usize) -> RuntimeReadinessCheckItem {
    runtime_check_passed(
        format!("能正常读取，资料库里有 {total_count} 个收藏。"),
        None,
    )
}

pub(crate) fn readiness_storage_unreadable(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "资料库文件读不出来。".to_owned(),
        readiness_reason(error),
        READINESS_STORAGE_FIX,
    )
}

pub(crate) fn readiness_storage_unopenable(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "打不开资料库文件。".to_owned(),
        readiness_reason(error),
        READINESS_STORAGE_FIX,
    )
}

// 应用设置

pub(crate) fn readiness_settings_ready(settings_dir: &Path) -> RuntimeReadinessCheckItem {
    runtime_check_passed(
        "设置能正常保存。".to_owned(),
        Some(format!("设置文件夹：{}", settings_dir.display())),
    )
}

/// `error` 是 `None` 表示连设置文件夹在哪都没能确定。
pub(crate) fn readiness_settings_dir_unavailable(
    error: Option<String>,
) -> RuntimeReadinessCheckItem {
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

pub(crate) fn readiness_settings_dir_not_created(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "没能建好保存设置的文件夹。".to_owned(),
        readiness_reason(error),
        "请检查应用的数据文件夹有没有读写权限；如果里面有损坏的文件夹，手动删掉它再重新打开应用。",
    )
}

pub(crate) fn readiness_settings_not_saved(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "设置没能保存。".to_owned(),
        readiness_reason(error),
        "请给应用的数据文件夹开放读写权限，然后再点一次「开始检查」。",
    )
}

pub(crate) fn readiness_settings_leftover(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "设置能保存，但检查用的临时文件没能删掉。".to_owned(),
        readiness_reason(error),
        "请检查设置文件夹的权限，删掉里面残留的临时文件后再点一次「开始检查」。",
    )
}

// GitHub 令牌、读取我的收藏

pub(crate) fn readiness_github_ready(login: &str) -> RuntimeReadinessCheckItem {
    runtime_check_passed(format!("GitHub 连接正常，当前账号 @{login}。"), None)
}

pub(crate) fn readiness_github_rejected(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "GitHub 令牌不能用。".to_owned(),
        readiness_reason(error),
        "到「设置 → GitHub」重新生成一个令牌，粘贴进去再连接。",
    )
}

pub(crate) fn readiness_github_missing(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "还没有连接 GitHub 账号。".to_owned(),
        readiness_reason(error),
        "到「设置 → GitHub」粘贴令牌，连接 GitHub 账号。",
    )
}

pub(crate) fn readiness_stars_ready(read_count: usize) -> RuntimeReadinessCheckItem {
    runtime_check_passed(
        format!("能读到你在 GitHub 上的收藏，这次试读了 {read_count} 个。"),
        None,
    )
}

pub(crate) fn readiness_stars_failed(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "读不到你在 GitHub 上的收藏。".to_owned(),
        readiness_reason(error),
        "请检查网络（或代理）是否正常。如果是 GitHub 限制了请求次数，过几分钟再点「开始检查」。",
    )
}

pub(crate) fn readiness_stars_skipped_token() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "GitHub 令牌不能用，这一项没法检查。".to_owned(),
        None,
        "先到「设置 → GitHub」换一个能用的令牌，再点「开始检查」。",
    )
}

pub(crate) fn readiness_stars_skipped_account() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "还没有连接 GitHub 账号，这一项没法检查。".to_owned(),
        None,
        "先到「设置 → GitHub」连接账号，再点「开始检查」。",
    )
}

// 下载项目说明

pub(crate) fn readiness_readme_skipped_storage() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "资料库文件有问题，这一项没法检查。".to_owned(),
        None,
        "先处理上面「资料库文件」的问题，再点「开始检查」。",
    )
}

pub(crate) fn readiness_readme_skipped_github() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "GitHub 还没有连接好，这一项没法检查。".to_owned(),
        None,
        "先到「设置 → GitHub」连接好账号，再点「开始检查」。",
    )
}

pub(crate) fn readiness_readme_library_unreadable(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "读不到资料库里的收藏。".to_owned(),
        readiness_reason(error),
        "点顶栏的「同步」重新同步一次；还不行，到「设置 → 通用」点「清空本机数据」后重新连接 GitHub（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。",
    )
}

pub(crate) fn readiness_readme_library_empty() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "资料库里还没有收藏，这一项没法检查。".to_owned(),
        None,
        "先点顶栏的「同步」，同步完再点「开始检查」。",
    )
}

pub(crate) fn readiness_readme_ready(full_name: &str) -> RuntimeReadinessCheckItem {
    runtime_check_passed(format!("能下载项目说明，这次试了 {full_name}。"), None)
}

pub(crate) fn readiness_readme_missing(full_name: &str) -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        format!("试了 {full_name}，它没有项目说明，这一项没法确认。"),
        None,
        "不影响使用；想再确认一次，可以先同步更多收藏，再点「开始检查」。",
    )
}

pub(crate) fn readiness_readme_failed(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "下载项目说明失败。".to_owned(),
        readiness_reason(error),
        "请检查网络、GitHub 令牌的权限，以及这个工具的项目说明能不能打开，然后再点「开始检查」。",
    )
}

// AI 服务（整个检查里唯一会调用 AI 的一项）

pub(crate) fn readiness_ai_off() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "AI 还没有设置，这一项没法检查。".to_owned(),
        None,
        "到「设置 → AI 设置」选一个服务商，填好密钥和模型名，再点「测试连接」。",
    )
}

pub(crate) fn readiness_ai_ready(model: &str) -> RuntimeReadinessCheckItem {
    runtime_check_passed(format!("AI 服务连接正常，用的模型是 {model}。"), None)
}

pub(crate) fn readiness_ai_failed(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "AI 服务没连上。".to_owned(),
        readiness_reason(error),
        "请检查「设置 → AI 设置」里的服务商、模型名和密钥有没有填对，账户里还有没有余额，网络（或代理）是否正常，然后再点「开始检查」。",
    )
}

pub(crate) fn readiness_ai_config_unreadable(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "没能读到 AI 设置。".to_owned(),
        readiness_reason(error),
        "到「设置 → AI 设置」重新保存一次；如果用的是本机上的 AI 服务，请确认它的请求地址能打开。",
    )
}

/// 已经不检查的两项（见 `RuntimeReadinessCheckResult` 的 `tag_network` / `recommendation`）：什么都不调用，固定是「没检查」。
pub(crate) fn readiness_retired() -> RuntimeReadinessCheckItem {
    runtime_check_skipped(
        "这一项已经不检查了。".to_owned(),
        Some("对应的功能在新界面里没有入口，检查它只会白白花 AI 的费用。".to_owned()),
    )
}

pub(crate) fn runtime_check_passed(
    message: String,
    detail: Option<String>,
) -> RuntimeReadinessCheckItem {
    RuntimeReadinessCheckItem {
        status: "passed".to_owned(),
        message,
        detail,
        action: None,
    }
}

pub(crate) fn runtime_check_failed(
    message: String,
    detail: Option<String>,
) -> RuntimeReadinessCheckItem {
    RuntimeReadinessCheckItem {
        status: "failed".to_owned(),
        message,
        detail,
        action: None,
    }
}

pub(crate) fn runtime_check_skipped(
    message: String,
    detail: Option<String>,
) -> RuntimeReadinessCheckItem {
    RuntimeReadinessCheckItem {
        status: "skipped".to_owned(),
        message,
        detail,
        action: None,
    }
}

pub(crate) fn runtime_check_failed_with_action(
    message: String,
    detail: Option<String>,
    action: &str,
) -> RuntimeReadinessCheckItem {
    RuntimeReadinessCheckItem {
        action: Some(action.to_owned()),
        ..runtime_check_failed(message, detail)
    }
}

pub(crate) fn runtime_check_skipped_with_action(
    message: String,
    detail: Option<String>,
    action: &str,
) -> RuntimeReadinessCheckItem {
    RuntimeReadinessCheckItem {
        action: Some(action.to_owned()),
        ..runtime_check_skipped(message, detail)
    }
}
