use crate::commands::settings::{app_settings_path, display_path, APP_SETTINGS_FILE};
use crate::storage::AppStorage;
use crate::{auth, github, storage, v2_ops};
use serde::Serialize;
use tauri::Manager;

const APP_DISPLAY_NAME: &str = "Fox Stars Lab";

const APP_BUNDLE_NAME: &str = "Fox Stars Lab.app";

const APP_DMG_FILE_PATTERN: &str = "Fox-Stars-Lab_<version>.dmg";

const APP_REPOSITORY_URL: &str =
    "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/tree/fox-product-lab";

const APP_UPDATE_ENDPOINT: &str =
    "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/latest/download/latest.json";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackendStatus {
    backend: &'static str,
    storage: &'static str,
    worker: &'static str,
    provider: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppIdentity {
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

#[tauri::command]
pub(crate) fn get_health_summary(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::health_summary(storage.database_path())
}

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

#[cfg(test)]
mod tests;
