use crate::{local_api, storage::AppStorage};
use std::path::{Path, PathBuf};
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
    let resource_dir = app_handle
        .path()
        .resource_dir()
        .map_err(|_| "未找到应用资源目录")?;
    Ok(setup_from_paths(
        detect_node(),
        &resource_dir,
        local_api::search_token(storage.database_path()).is_some(),
    ))
}

fn setup_from_paths(node: Option<PathBuf>, resource_dir: &Path, search_configured: bool) -> Setup {
    let script = resource_dir.join("fox-stars-lab-mcp-server.mjs");
    Setup {
        node: node.and_then(|p| p.into_os_string().into_string().ok()),
        script: (resource_dir.is_absolute() && script.is_file())
            .then(|| script.into_os_string().into_string().ok())
            .flatten(),
        search_configured,
    }
}

// 不启动 Node 或命令解释器，也不从当前目录、PATH 或口令环境变量找可执行文件。
#[cfg(windows)]
fn detect_node() -> Option<PathBuf> {
    let root = |key| std::env::var_os(key).map(PathBuf::from);
    windows_node(
        root("ProgramFiles"),
        root("ProgramFiles(x86)"),
        root("LOCALAPPDATA"),
    )
}

#[cfg(any(windows, test))]
fn windows_node(
    program_files: Option<PathBuf>,
    program_files_x86: Option<PathBuf>,
    local_app_data: Option<PathBuf>,
) -> Option<PathBuf> {
    [
        program_files,
        program_files_x86,
        local_app_data.map(|dir| dir.join("Programs")),
    ]
    .into_iter()
    .flatten()
    .filter(|root| local_install_root(root))
    .map(|root| root.join("nodejs").join("node.exe"))
    .find(|path| path.is_file())
}

#[cfg(any(windows, test))]
fn local_install_root(root: &Path) -> bool {
    use std::path::Component;
    if !root.is_absolute() || root.components().any(|part| part == Component::ParentDir) {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        // 只接受本机盘符，不对 UNC 共享或设备命名空间做元数据探测。
        return matches!(root.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)));
    }
    #[cfg(not(windows))]
    true
}

#[cfg(unix)]
fn detect_node() -> Option<PathBuf> {
    unix_node(
        [
            "/opt/homebrew/bin/node",
            "/usr/local/bin/node",
            "/usr/bin/node",
        ]
        .map(PathBuf::from),
    )
}

#[cfg(unix)]
fn unix_node(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    candidates.into_iter().find(|path| {
        path.metadata()
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    })
}

#[cfg(not(any(unix, windows)))]
fn detect_node() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests;
