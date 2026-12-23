//! 桌面存储入口。数据路径与公开接口保留在此，各业务模块在同一连接上完成一次读或写。
mod accounts;
mod annotations;
mod connection;
mod detail;
mod documents;
mod embeddings;
mod library;
mod local_id;
mod models;
mod recommendation_cache;
mod recommendations;
mod rows;
mod schema;
mod search;
mod search_scoring;
mod snapshots;
mod stats;
#[cfg(test)]
mod tests;

use crate::github::{GitHubRepositoryRecommendation, ReadmeDocument};
use connection::{query_rows, SqlStep};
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
}

#[cfg(test)]
impl AppStorage {
    /// 测试里直接指定库文件：不经过 Tauri 的数据目录，也不做迁移（调用方自己先建好库）。
    pub(crate) fn for_test(database_path: PathBuf) -> Self {
        Self { database_path }
    }
}

impl AppStorage {
    pub fn from_app_handle(app_handle: &tauri::AppHandle) -> Result<Self, String> {
        let database_path = Self::database_path_from_app_handle(app_handle)?;
        let storage = Self { database_path };
        storage.migrate()?;

        Ok(storage)
    }

    pub fn database_path(&self) -> &Path {
        &self.database_path
    }

    pub fn clear_local_database(app_handle: &tauri::AppHandle) -> Result<(), String> {
        let database_path = Self::database_path_from_app_handle(app_handle)?;
        remove_sqlite_database_files(&database_path)?;
        // 用量记在数据库里，清空后「最近 24 小时已用」归零，而额度写在数据库外的控制文件里还留着：
        // 下一次同步会把所有仓库重新排队，不重新授权就又开始花钱。清空时把额度一并归零、全量整理也一并结束。
        let _ = crate::jobs::reset_spending_authorization(&crate::jobs::queue_control_path(
            &database_path,
        ));
        Ok(())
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
        remove_legacy_sqlite_database_files(&data_dir)?;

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
