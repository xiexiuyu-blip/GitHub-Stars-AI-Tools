use crate::{local_api, storage::AppStorage};
use tauri::Manager;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Setup {
    node: Option<String>,
    script: Option<String>,
    #[serde(rename = "hasSearchToken")]
    search_configured: bool,
}
#[tauri::command]
pub(crate) fn mcp_setup_status(app_handle: tauri::AppHandle) -> Result<Setup, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let script = app_handle
        .path()
        .resource_dir()
        .map_err(|_| "未找到应用资源目录")?
        .join("fox-stars-lab-mcp-server.mjs");
    // 仅检查标准位置，不执行外部程序或读取进程环境中的密钥。
    let node = [
        "/opt/homebrew/bin/node",
        "/usr/local/bin/node",
        "/usr/bin/node",
    ]
    .into_iter()
    .find(|path| {
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if meta.permissions().mode() & 0o111 == 0 {
                return false;
            }
        }
        meta.is_file()
    })
    .map(String::from);
    let configured = local_api::search_token(storage.database_path()).is_some();
    Ok(Setup {
        node,
        script: script.is_file().then(|| script.display().to_string()),
        search_configured: configured,
    })
}
