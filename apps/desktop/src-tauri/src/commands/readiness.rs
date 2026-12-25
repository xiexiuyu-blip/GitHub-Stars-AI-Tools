use crate::background::run_background_task;
use crate::commands::ai_config::hydrate_ai_request_config;
use crate::commands::ai_probe::run_ai_connection_probe;
use crate::commands::settings::app_settings_path;
use crate::events::current_event_timestamp;
use crate::storage::AppStorage;
use crate::{ai, auth, github, storage};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeReadinessCheckRequest {
    ai_config: Option<ai::AiRequestConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeReadinessCheckResult {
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

#[tauri::command]
pub(crate) async fn check_runtime_readiness(
    app_handle: tauri::AppHandle,
    request: RuntimeReadinessCheckRequest,
) -> Result<RuntimeReadinessCheckResult, String> {
    run_background_task("运行诊断", move || {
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

    // 整个「运行诊断」只在这里调用一次 AI（连接测试，包在 `spend_guard::probe` 里：不看额度，用量照样记账）。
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

// ───────────── 「运行诊断」里每一项的话（卡 37） ─────────────
// 写给不懂技术的人：先说结论，再说怎么办；服务商或系统返回的原话放进 detail（「原因：…」）。
// 每一项在界面上的名字在前端 `RUNTIME_CHECK_TITLES`（`lib/automation-view.ts`）。
// 下面都是纯函数（拿不到应用句柄、不联网、不碰钥匙串），测试逐字断言。
const READINESS_STORAGE_FIX: &str = "先到「设置 → 备份、恢复与导出」看看有没有可以恢复的备份。没有的话，到「设置 → 外观与关于」点「清空本机数据」后重新打开应用（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。还是不行，请检查应用的数据文件夹能不能读写。";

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
            "请检查应用的数据文件夹有没有读写权限，再重新打开应用；还不行，到「设置 → 外观与关于」点「清空本机数据」后重新打开（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。",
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
        "到「设置 → GitHub 账号与同步」重新生成一个令牌，粘贴进去再连接。",
    )
}

fn readiness_github_missing(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "还没有连接 GitHub 账号。".to_owned(),
        readiness_reason(error),
        "到「设置 → GitHub 账号与同步」粘贴令牌，连接 GitHub 账号。",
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
        "先到「设置 → GitHub 账号与同步」换一个能用的令牌，再点「开始检查」。",
    )
}

fn readiness_stars_skipped_account() -> RuntimeReadinessCheckItem {
    runtime_check_skipped_with_action(
        "还没有连接 GitHub 账号，这一项没法检查。".to_owned(),
        None,
        "先到「设置 → GitHub 账号与同步」连接账号，再点「开始检查」。",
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
        "先到「设置 → GitHub 账号与同步」连接好账号，再点「开始检查」。",
    )
}

fn readiness_readme_library_unreadable(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "读不到资料库里的收藏。".to_owned(),
        readiness_reason(error),
        "点顶栏的「同步」重新同步一次；还不行，到「设置 → 外观与关于」点「清空本机数据」后重新连接 GitHub（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。",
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
        "到「设置 → AI 接口与模型」选一个服务商，填好密钥和模型名，再点「测试连接」。",
    )
}

fn readiness_ai_ready(model: &str) -> RuntimeReadinessCheckItem {
    runtime_check_passed(format!("AI 服务连接正常，用的模型是 {model}。"), None)
}

fn readiness_ai_failed(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "AI 服务没连上。".to_owned(),
        readiness_reason(error),
        "请检查「设置 → AI 接口与模型」里的服务商、模型名和密钥有没有填对，账户里还有没有余额，网络（或代理）是否正常，然后再点「开始检查」。",
    )
}

fn readiness_ai_config_unreadable(error: String) -> RuntimeReadinessCheckItem {
    runtime_check_failed_with_action(
        "没能读到 AI 设置。".to_owned(),
        readiness_reason(error),
        "到「设置 → AI 接口与模型」重新保存一次；如果用的是本机上的 AI 服务，请确认它的请求地址能打开。",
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

#[cfg(test)]
mod tests;
