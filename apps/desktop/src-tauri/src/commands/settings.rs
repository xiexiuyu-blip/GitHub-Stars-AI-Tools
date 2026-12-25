use crate::storage::{
    local_clear::{Step, PROCESS},
    AppStorage,
};
use std::fs;
use std::path::Path;
use tauri::Manager;

pub(crate) const APP_SETTINGS_FILE: &str = "fox-stars-lab.settings.json";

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
    let _storage = AppStorage::from_app_handle(&app_handle)?;
    let settings_path = app_settings_path(&app_handle)?;
    if let Some(parent) = settings_path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("应用设置目录创建失败：{error}"))?;
    }

    let mut sanitized_settings = sanitize_app_settings_value(settings);
    super::credentials::pin_legacy_address(&mut sanitized_settings);
    let content = serde_json::to_string_pretty(&sanitized_settings)
        .map_err(|error| format!("应用设置序列化失败：{error}"))?;
    fs::write(settings_path, content).map_err(|error| format!("应用设置保存失败：{error}"))
}

#[tauri::command]
pub(crate) fn clear_app_settings(app_handle: tauri::AppHandle) -> Result<(), String> {
    let _storage = AppStorage::from_app_handle(&app_handle)?;
    remove_settings(&app_settings_path(&app_handle)?)
}

fn remove_settings(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("应用设置清理失败：{e}")),
    }
}

#[tauri::command]
pub(crate) fn clear_local_database(app_handle: tauri::AppHandle) -> Result<(), String> {
    let db = AppStorage::database_path_from_app_handle(&app_handle)?;
    let settings = app_settings_path(&app_handle)?;
    let next = PROCESS.begin(|| AppStorage::clear_local_database(&app_handle))?;
    crate::reading::invalidate();
    // 历史同步命令返回只表示资料库已退役。页面从 get_backend_status 读取后续清理结果。
    tauri::async_runtime::spawn_blocking(move || {
        PROCESS.finish(&db, next, |step| match step {
            Step::Settings => remove_settings(&settings),
            Step::Github => crate::auth::clear_github_token(),
            other => super::credentials::clear_slot(other),
        });
    });
    Ok(())
}

pub(crate) fn app_settings_path(
    app_handle: &tauri::AppHandle,
) -> Result<std::path::PathBuf, String> {
    let config_dir = app_handle
        .path()
        .app_config_dir()
        .map_err(|error| format!("应用设置目录初始化失败：{error}"))?;

    let path = config_dir.join(APP_SETTINGS_FILE);
    super::credentials::observe_settings(&path);
    Ok(path)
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

fn sanitize_app_settings_value(mut settings: serde_json::Value) -> serde_json::Value {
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

fn normalize_external_url(url: &str) -> Result<String, String> {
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

fn open_url_in_system_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(url);
        command
    };

    #[cfg(windows)]
    {
        return super::windows_open::open(std::ffi::OsStr::new(url))
            .then_some(())
            .ok_or_else(|| "系统浏览器打开失败，请复制链接手动打开".to_owned());
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(url);
        command
    };

    #[cfg(not(windows))]
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("系统浏览器打开失败：{error}"))
}

#[cfg(test)]
mod tests;
