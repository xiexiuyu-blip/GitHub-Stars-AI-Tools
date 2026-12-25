use crate::commands::settings::{app_settings_path, display_path, APP_SETTINGS_FILE};
use crate::storage::AppStorage;
use crate::{auth, github, storage, v2_ops};
use serde::Serialize;
use std::{ffi::OsStr, path::Path};
use tauri::Manager;

const APP_DISPLAY_NAME: &str = "Fox Stars Lab";

const APP_REPOSITORY_URL: &str = "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools";

const APP_UPDATE_ENDPOINT: &str = "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackendStatus {
    backend: &'static str,
    storage: &'static str,
    worker: &'static str,
    provider: &'static str,
    local_clear: storage::local_clear::Status,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppIdentity {
    display_name: String,
    bundle_identifier: String,
    #[serde(flatten)]
    package: PackageIdentity,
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PackageIdentity {
    app_bundle_name: String,
    // 旧 IPC 键也用于 Windows 安装包；已安装的前端仍能按原键读取。
    dmg_file_pattern: &'static str,
}

fn package_identity(
    os: &str,
    arch: &str,
    display_name: &str,
    executable: Option<&OsStr>,
) -> PackageIdentity {
    let app_bundle_name = if os == "macos" {
        format!("{display_name}.app")
    } else {
        executable
            .and_then(OsStr::to_str)
            .unwrap_or(display_name)
            .to_owned()
    };
    let dmg_file_pattern = match (os, arch) {
        ("windows", "x86_64") => "Fox-Stars-Lab_<version>_x64-setup.exe",
        ("macos", "aarch64") => "Fox-Stars-Lab_<version>_aarch64.dmg",
        _ => "此平台暂无安装包",
    };
    PackageIdentity {
        app_bundle_name,
        dmg_file_pattern,
    }
}

#[tauri::command]
pub(crate) fn get_health_summary(app_handle: tauri::AppHandle) -> Result<String, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::health_summary(storage.database_path())
}

#[tauri::command]
pub(crate) fn get_backend_status() -> BackendStatus {
    BackendStatus {
        local_clear: storage::local_clear::PROCESS.status(),
        backend: "本地服务已就绪",
        storage: "本地数据库已就绪",
        worker: "后台任务队列已就绪",
        provider: "AI 接口已支持 OpenAI 与 Anthropic 协议",
    }
}

#[tauri::command]
pub(crate) fn open_data_directory(app_handle: tauri::AppHandle) -> Result<(), String> {
    let dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|_| "未找到本机数据目录")?;
    open_existing_directory(&dir, reveal_directory)
}

fn open_existing_directory(dir: &Path, reveal: impl FnOnce(&Path) -> bool) -> Result<(), String> {
    if dir.is_absolute()
        && dir.symlink_metadata().is_ok_and(|metadata| {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                // 目录联接也是重解析点，不只检查符号链接。
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
                if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return false;
                }
            }
            metadata.is_dir()
        })
        && reveal(dir)
    {
        Ok(())
    } else {
        Err("请复制路径手动打开本机数据目录".into())
    }
}

#[cfg(target_os = "macos")]
fn reveal_directory(dir: &Path) -> bool {
    std::process::Command::new("/usr/bin/open")
        .arg(dir)
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(windows)]
fn reveal_directory(dir: &Path) -> bool {
    super::windows_open::open(dir.as_os_str())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn reveal_directory(_: &Path) -> bool {
    false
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

    let executable = std::env::current_exe().ok();
    let package = package_identity(
        std::env::consts::OS,
        std::env::consts::ARCH,
        &display_name,
        executable.as_deref().and_then(Path::file_name),
    );
    Ok(AppIdentity {
        display_name,
        bundle_identifier: identifier,
        package,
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

#[cfg(test)]
mod win01 {
    use super::*;
    use std::{cell::Cell, ffi::OsStr, fs, path::Path};

    #[test]
    fn package_fields_preserve_ipc_keys_and_identify_the_running_windows_binary() {
        let package = package_identity(
            "windows",
            "x86_64",
            "Fox Stars Lab",
            Some(OsStr::new("星图.exe")),
        );
        assert_eq!(
            serde_json::to_value(package).unwrap(),
            serde_json::json!({
                "appBundleName": "星图.exe",
                "dmgFilePattern": "Fox-Stars-Lab_<version>_x64-setup.exe"
            })
        );
    }

    #[test]
    fn mac_bundle_keeps_its_display_name_and_other_targets_do_not_offer_a_wrong_installer() {
        let package = package_identity("macos", "aarch64", "Fox Stars Lab Dev", None);
        assert_eq!(package.app_bundle_name, "Fox Stars Lab Dev.app");
        assert_eq!(
            package.dmg_file_pattern,
            "Fox-Stars-Lab_<version>_aarch64.dmg"
        );
        for (os, arch) in [
            ("windows", "aarch64"),
            ("macos", "x86_64"),
            ("linux", "x86_64"),
        ] {
            let package = package_identity(os, arch, "Fox Stars Lab", None);
            assert!(!package.dmg_file_pattern.ends_with(".exe"));
            assert!(!package.dmg_file_pattern.ends_with(".dmg"));
        }
    }

    #[test]
    fn only_the_existing_absolute_directory_is_handed_to_the_desktop_and_failure_can_retry() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("资料 副本 (1) & 2");
        let file = root.path().join("普通文件");
        fs::create_dir(&dir).unwrap();
        fs::write(&file, b"test").unwrap();
        let calls = Cell::new(0);
        let open = |path: &Path| {
            assert_eq!(path, dir);
            calls.set(calls.get() + 1);
            calls.get() == 2
        };
        for invalid in [Path::new("."), &file, &root.path().join("缺失")] {
            assert_eq!(
                open_existing_directory(invalid, open).unwrap_err(),
                "请复制路径手动打开本机数据目录"
            );
        }
        assert_eq!(calls.get(), 0);
        assert!(open_existing_directory(&dir, open).is_err());
        open_existing_directory(&dir, open).unwrap();
        assert_eq!(calls.get(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_an_existing_directory_is_not_opened() {
        let root = tempfile::tempdir().unwrap();
        let link = root.path().join("链接");
        std::os::unix::fs::symlink(root.path(), &link).unwrap();
        assert!(open_existing_directory(&link, |_| panic!("不可跟随目录链接")).is_err());
    }

    #[test]
    fn explorer_receives_one_lossless_wide_path_and_shell_rejection_is_not_success() {
        let path = format!(r"C:\资料 & 空格\{}\𠮷", "长路径".repeat(90));
        let expected = path.encode_utf16().chain([0]).collect::<Vec<_>>();
        for (result, accepted) in [(33, true), (32, false), (0, false)] {
            assert_eq!(
                super::super::windows_open::with_target(path.encode_utf16(), |wide| {
                    assert_eq!(wide, expected);
                    result
                }),
                accepted
            );
        }
        assert!(!super::super::windows_open::with_target(
            "路径\0后缀".encode_utf16(),
            |_| panic!("含零字符不得调用系统")
        ));
    }
}
