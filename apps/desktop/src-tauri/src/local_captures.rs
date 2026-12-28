//! 本机原文永远不随登录态迁移。仅明确点击 Star 才委派给账号侧命令。
use crate::{capture, commands::capture_inbox, run_background_task, storage::AppStorage, v2_ops};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::Path};
pub(crate) mod candidates;
pub(crate) mod delivery;
mod discovery;
pub(crate) use discovery::{active_discoveries, active_discovery_alias};
mod identity;
pub(crate) use identity::confirm_project;
mod store;
#[cfg(test)]
pub(crate) use store::save as save_for_test;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::{check_restored, pair_for_acceptance, seed_for_restore, seed_project};

fn failure(_: rusqlite::Error) -> String {
    "本机收集箱读写失败，请检查可用空间后重试。".into()
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Draft {
    request_id: String,
    source_id: Option<String>,
    revision: i64,
    title: String,
    body: String,
    source_url: String,
    channel: String,
    note: String,
    selected: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    preview_stamps: Option<std::collections::BTreeMap<String, String>>,
    read_later: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    github_repository_id: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Target {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) url: String,
    pub(crate) label: String,
    origins: i64,
    #[serde(flatten)]
    matched: Option<crate::capture_match::Match>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    repository_id: Option<String>,
}
#[derive(Serialize)]
pub(crate) struct Receipt {
    id: String,
    archived: bool,
    duplicate: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Source {
    archived: bool,
    id: String,
    revision: i64,
    title: String,
    body: String,
    source_url: String,
    platform: String,
    channel: String,
    note: String,
    targets: Vec<Target>,
    project_urls: Vec<String>,
}

#[tauri::command]
pub(crate) async fn preview_local_capture(
    app_handle: tauri::AppHandle,
    request: Draft,
) -> Result<Vec<Target>, String> {
    run_background_task("提取本机候选", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let db = Connection::open_with_flags(
            storage.database_path(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(failure)?;
        let tx = db.unchecked_transaction().map_err(failure)?;
        candidates::preview(&tx, &request)
    })
    .await
}
#[tauri::command]
pub(crate) async fn save_local_capture(
    app_handle: tauri::AppHandle,
    request: Draft,
) -> Result<Receipt, String> {
    run_background_task("保存到本机", move || {
        store::save_with_state(
            AppStorage::from_app_handle(&app_handle)?.database_path(),
            &request,
        )
    })
    .await
}
#[tauri::command]
pub(crate) async fn list_local_captures(
    app_handle: tauri::AppHandle,
    keyword: String,
    archived: bool,
    offset: u32,
    target_id: Option<String>,
) -> Result<Vec<Source>, String> {
    run_background_task("查找本机资料", move || {
        store::query(
            AppStorage::from_app_handle(&app_handle)?.database_path(),
            &keyword,
            archived,
            offset,
            target_id.as_deref(),
        )
    })
    .await
}
#[tauri::command]
pub(crate) async fn archive_local_capture(
    app_handle: tauri::AppHandle,
    id: String,
    archived: bool,
) -> Result<(), String> {
    run_background_task("归档本机资料", move || {
        store::archive(
            AppStorage::from_app_handle(&app_handle)?.database_path(),
            &id,
            archived,
        )
    })
    .await
}
#[tauri::command]
pub(crate) async fn star_local_repository(
    app_handle: tauri::AppHandle,
    account_id: String,
    target_id: String,
    repair: bool,
) -> Result<capture_inbox::StarInboxRepositoryResult, String> {
    run_background_task("收藏本机仓库", move || {
        capture_inbox::local::star(
            &AppStorage::from_app_handle(&app_handle)?,
            &account_id,
            &target_id,
            repair,
        )
    })
    .await
}

#[tauri::command]
pub(crate) fn get_local_capture_record(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<Source, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    store::one(storage.database_path(), &id)
}
