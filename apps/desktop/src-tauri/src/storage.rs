//! 桌面存储入口。数据路径与公开接口保留在此，各业务模块在同一连接上完成一次读或写。
mod accounts;
mod annotations;
#[cfg(test)]
mod clear_tests;
mod connection;
mod detail;
mod documents;
mod embeddings;
mod generation;
mod library;
pub(crate) mod local_clear;
mod local_id;
mod models;
mod process_owner;
mod public_vector;
pub(crate) use public_vector::with_private_tag_edit;
mod recommendation_cache;
mod recommendations;
mod rows;
pub(crate) mod schema;
mod search;
mod search_scoring;
mod snapshots;
mod stats;
mod switching;
#[cfg(test)]
mod tests;
pub(crate) mod trial;

use crate::github::{GitHubRepositoryRecommendation, ReadmeDocument};
use connection::{query_rows, SqlStep};
pub(crate) use generation::{DatabaseGeneration, DatabaseUse, LibrarySwitch};
use process_owner::ProcessLibrary;
use switching::clear_after_revocation;
pub(crate) use switching::{
    check_files as check_library_files, reconcile_interrupted_revocation, RestartHandoff,
};

pub(crate) fn prepare_for_restore_restart(path: &Path) -> Result<RestartHandoff, String> {
    switching::prepare_for_restore_restart(path)
}
pub use models::*;
use rows::*;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
pub(crate) use search_scoring::requires_exact_ascii_query_anchor;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::Manager;

pub(crate) const SQLITE_DATABASE_FILE_NAME: &str = "fox-stars-lab.sqlite3";
const LEGACY_SQLITE_DATABASE_FILE_NAMES: &[&str] = &["stars-ai-tools.sqlite3"];
const OTHER_LANGUAGE_LABEL: &str = "其他";

pub struct AppStorage {
    database_path: PathBuf,
    generation: DatabaseGeneration,
    github_session: Option<accounts::GitHubSession>,
    // 老命令还会把裸路径传给独立的 SQLite 读写器。在整个命令期间禁止切换，
    // 而不保留任何 SQLite 锁；纯存储句柄的每次实际读写也独立检查世代。
    _operation: Option<DatabaseUse>,
}

#[cfg(test)]
impl AppStorage {
    /// 测试里直接指定库文件：不经过 Tauri 的数据目录，也不做迁移（调用方自己先建好库）。
    pub(crate) fn for_test(database_path: PathBuf) -> Self {
        let generation = DatabaseGeneration::capture(&database_path).expect("绑定合成库世代");
        Self {
            database_path,
            generation,
            github_session: None,
            _operation: None,
        }
    }
}

impl AppStorage {
    /// 启动恢复前先独占目录；此处不开库、不迁移、不动历史文件。
    pub(crate) fn claim_process(app_handle: &tauri::AppHandle) -> Result<(), String> {
        let path = Self::database_path_from_app_handle(app_handle)?;
        if !app_handle.manage(ProcessLibrary::claim(&path)?) {
            return Err("当前进程已绑定资料库。".into());
        }
        Ok(())
    }

    /// 仅在启动恢复成功后从 setup 调用。已有 IPC 不能把旧宿主重新绑定到另一代库。
    pub(crate) fn activate_process(app_handle: &tauri::AppHandle) -> Result<(), String> {
        let owner = Self::process(app_handle)?;
        Self::bootstrap(&owner)
    }

    // 唯一允许迁移/建库的宿主入口，不让普通窗口调用和后台轮询偷偷创建同名空库。
    fn bootstrap(owner: &ProcessLibrary) -> Result<(), String> {
        owner.activate(|generation| {
            let path = &owner.database_path;
            switching::check_files(path)?;
            let storage = Self {
                database_path: path.clone(),
                generation: generation.clone(),
                github_session: None,
                _operation: None,
            };
            storage.migrate()?;
            remove_legacy_sqlite_database_files(path.parent().ok_or("资料库目录无效")?)
        })
    }

    fn process(app_handle: &tauri::AppHandle) -> Result<tauri::State<'_, ProcessLibrary>, String> {
        app_handle
            .try_state::<ProcessLibrary>()
            .ok_or_else(|| "本机资料库尚未通过启动检查。".into())
    }

    /// 常驻工作线程保存世代，不保留活动凭证；每一轮实际工作用 enter() 排除切换。
    pub(crate) fn generation(&self) -> &DatabaseGeneration {
        &self.generation
    }

    pub(crate) fn into_idle_handle(mut self) -> Self {
        self._operation = None;
        self
    }

    pub fn from_app_handle(app_handle: &tauri::AppHandle) -> Result<Self, String> {
        Self::from_owner(Self::process(app_handle)?.inner())
    }

    fn from_owner(owner: &ProcessLibrary) -> Result<Self, String> {
        let database_path = owner.database_path.clone();
        let generation = owner.generation()?.clone();
        let operation = generation.enter()?;
        if !fs::symlink_metadata(&database_path).is_ok_and(|m| m.file_type().is_file()) {
            return Err("已打开的资料库文件不在原处，没有重新建库。".into());
        }
        Ok(Self {
            database_path,
            generation,
            github_session: None,
            _operation: Some(operation),
        })
    }

    pub fn database_path(&self) -> &Path {
        &self.database_path
    }

    pub fn clear_local_database(app_handle: &tauri::AppHandle) -> Result<(), String> {
        let owner = Self::process(app_handle)?;
        owner.generation()?.enter().map(drop)?;
        clear_after_revocation(&owner.database_path)
    }

    /// 只算出数据库路径（并做正式库保护），不打开、不迁移数据库。
    pub(crate) fn database_path_from_app_handle(
        app_handle: &tauri::AppHandle,
    ) -> Result<PathBuf, String> {
        let data_dir = app_handle
            .path()
            .app_data_dir()
            .map_err(|error| format!("本地数据目录初始化失败：{error}"))?;
        crate::dev_guard::refuse_if_production_data_dir(
            cfg!(debug_assertions),
            app_handle.config().identifier.as_str(),
            &data_dir,
        )?;

        std::fs::create_dir_all(&data_dir)
            .map_err(|error| format!("本地数据目录创建失败：{error}"))?;

        Ok(data_dir.join(SQLITE_DATABASE_FILE_NAME))
    }
}

fn remove_sqlite_database_files(database_path: &Path) -> Result<(), String> {
    for path in sqlite_database_files(database_path) {
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|error| format!("本地数据库文件清理失败：{}：{error}", path.display()))?;
        }
    }

    Ok(())
}

fn remove_legacy_sqlite_database_files(data_dir: &Path) -> Result<(), String> {
    for file_name in LEGACY_SQLITE_DATABASE_FILE_NAMES {
        remove_sqlite_database_files(&data_dir.join(file_name))?;
    }

    Ok(())
}

fn sqlite_database_files(database_path: &Path) -> Vec<PathBuf> {
    let mut paths = vec![database_path.to_path_buf()];

    if let Some(file_name) = database_path.file_name() {
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut name = file_name.to_os_string();
            name.push(suffix);
            paths.push(database_path.with_file_name(name));
        }
    }

    paths
}

pub(crate) fn normalize_repository_full_name_lookup_key(value: &str) -> String {
    let trimmed = value.trim().trim_matches(|character: char| {
        character.is_whitespace() || character == '`' || character == '"' || character == '\''
    });
    let lower_trimmed = trimmed.to_ascii_lowercase();
    let without_host = lower_trimmed
        .find("github.com/")
        .map(|index| &trimmed[index + "github.com/".len()..])
        .unwrap_or(trimmed);
    let without_suffix = without_host.trim_end_matches('/').trim_end_matches(".git");
    let parts = without_suffix
        .split('/')
        .filter(|part| !part.trim().is_empty())
        .map(str::trim)
        .collect::<Vec<_>>();

    if parts.len() >= 2 {
        format!("{}/{}", parts[0], parts[1]).to_ascii_lowercase()
    } else {
        without_suffix.to_ascii_lowercase()
    }
}

fn parse_optional_json_array(value: Option<&str>) -> Result<Vec<String>, String> {
    match value {
        Some(value) if !value.trim().is_empty() => {
            parse_json_string_array(value, "SQLite 搜索数组解析失败")
        }
        _ => Ok(Vec::new()),
    }
}

fn parse_json_string_array(value: &str, error_message: &str) -> Result<Vec<String>, String> {
    serde_json::from_str::<Vec<String>>(value).map_err(|error| format!("{error_message}：{error}"))
}

fn normalize_optional_text(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

pub(crate) fn normalize_required_text(value: &str, error_message: &str) -> Result<String, String> {
    let normalized = value.trim();

    if normalized.is_empty() {
        Err(error_message.to_owned())
    } else {
        Ok(normalized.to_owned())
    }
}

pub(crate) fn normalize_reading_status(value: &str) -> Result<&'static str, String> {
    match value {
        "unread" => Ok("unread"),
        "read" => Ok("read"),
        "later" => Ok("later"),
        "want_to_try" => Ok("want_to_try"),
        "tried" => Ok("tried"),
        "in_use" => Ok("in_use"),
        "watching" => Ok("watching"),
        "deprecated" => Ok("deprecated"),
        _ => Err("选型状态只能是 unread、read、later、want_to_try、tried、in_use、watching 或 deprecated".to_owned()),
    }
}
