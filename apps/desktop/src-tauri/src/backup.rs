//! 资料库备份与两阶段恢复。
//!
//! 这个模块不依赖 Tauri：路径都由调用方传入。前端只能把备份文件名交给
//! `request_restore`，含路径的名字会在这里被拒绝。

mod atomic_io;
pub(crate) mod pending_restart;
mod restore;
mod snapshot;
pub(crate) use restore::{lock as lock_library_switch, open_locked as lock_existing_database};

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 与 `storage::SQLITE_DATABASE_FILE_NAME` 保持一致。恢复在打开数据库之前运行，不能去调用会开库的存储层。
const DATABASE_FILE_NAME: &str = "fox-stars-lab.sqlite3";
pub(crate) const PENDING_RESTORE_FILE: &str = "pending-restore.json";
const RESTORE_RESULT_FILE: &str = "restore-result.json";
const AUTO_BACKUP_INTERVAL_HOURS: i64 = 20;

#[cfg(test)]
thread_local! {
    static FAIL_BEFORE_PUBLISH: std::cell::Cell<bool> = std::cell::Cell::new(false);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BackupKind {
    Auto,
    Manual,
    PreRestore,
    PreMigrate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub file_name: String,
    pub kind: BackupKind,
    pub created_at: String,
    pub bytes: u64,
    pub repository_count: Option<i64>,
    pub schema_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    #[serde(default)]
    pub requested_at: Option<String>,
    pub ok: bool,
    pub file_name: String,
    pub backup_created_at: Option<String>,
    pub pre_restore_file_name: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    pub restore_state: pending_restart::RestoreState,
    pub last_auto_at: Option<String>,
    pub next_auto_at: String,
    pub last_restore: Option<RestoreReport>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PendingRestore {
    file_name: String,
    requested_at: String,
    app_max_schema_version: u32,
    #[serde(default)]
    source_hash: Option<String>,
    #[serde(default)]
    phase: RestorePhase,
    #[serde(default)]
    pre_restore_file_name: Option<String>,
    #[serde(default)]
    backup_created_at: Option<String>,
    #[serde(default)]
    replacement_hash: Option<String>,
    #[serde(default)]
    install_id: Option<String>,
    #[serde(default)]
    report_error: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum RestorePhase {
    #[default]
    Requested,
    Prepared,
    Switching,
    ResetPending,
    Reporting,
}

pub fn create_backup(
    db_path: &Path,
    backups_dir: &Path,
    kind: BackupKind,
) -> Result<BackupInfo, String> {
    create_backup_at(db_path, backups_dir, kind, time::OffsetDateTime::now_utc())
}

fn create_backup_at(
    db_path: &Path,
    backups_dir: &Path,
    kind: BackupKind,
    now: time::OffsetDateTime,
) -> Result<BackupInfo, String> {
    let _use = crate::storage::DatabaseGeneration::capture(db_path)?.enter()?;
    let source = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| format!("打开备份源库失败：{error}"))?;
    snapshot::publish(&source, backups_dir, kind, now)
}

pub fn list_backups(backups_dir: &Path) -> Vec<BackupInfo> {
    let entries = match fs::read_dir(backups_dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut infos = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if file_name.contains(".partial") {
            continue;
        }
        let Some((kind, from_name)) = classify_backup_name(file_name) else {
            continue;
        };
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        let created_at = match from_name {
            Some(created) => format_rfc3339(created),
            None => match metadata.modified().ok().and_then(system_time_to_rfc3339) {
                Some(created) => created,
                None => continue,
            },
        };
        let (repository_count, schema_version) = read_stats(&path);
        infos.push(BackupInfo {
            file_name: file_name.to_owned(),
            kind,
            created_at,
            bytes: metadata.len(),
            repository_count,
            schema_version,
        });
    }
    infos.sort_by(|left, right| {
        parse_rfc3339(&right.created_at)
            .cmp(&parse_rfc3339(&left.created_at))
            .then_with(|| right.file_name.cmp(&left.file_name))
    });
    infos
}

/// 返回要删除的文件名。自动备份保留最近 14 份，再加最近 3 个日历月里每月最新的一份。
/// 手动、恢复前、迁移前备份不在返回值里。月份按 UTC 计算。
pub fn plan_retention(entries: &[BackupInfo], now: time::OffsetDateTime) -> Vec<String> {
    let mut autos: Vec<&BackupInfo> = entries
        .iter()
        .filter(|entry| entry.kind == BackupKind::Auto)
        .collect();
    autos.sort_by(|left, right| backup_time_desc(left, right));

    let mut keep = HashSet::new();
    for entry in autos.iter().take(14) {
        keep.insert(entry.file_name.clone());
    }
    for entry in &autos {
        if parse_rfc3339(&entry.created_at).is_none() {
            keep.insert(entry.file_name.clone());
        }
    }
    for month in recent_month_keys(now, 3) {
        let newest = autos
            .iter()
            .copied()
            .filter(|entry| backup_month(entry) == Some(month))
            .max_by(|left, right| backup_time_asc(left, right));
        if let Some(entry) = newest {
            keep.insert(entry.file_name.clone());
        }
    }

    let mut delete = Vec::new();
    for entry in &autos {
        if !keep.contains(&entry.file_name) {
            delete.push(entry.file_name.clone());
        }
    }
    delete.sort_by(|left_name, right_name| {
        let left_time = entries
            .iter()
            .find(|entry| entry.file_name == *left_name)
            .and_then(|entry| parse_rfc3339(&entry.created_at));
        let right_time = entries
            .iter()
            .find(|entry| entry.file_name == *right_name)
            .and_then(|entry| parse_rfc3339(&entry.created_at));
        left_time.cmp(&right_time).then(left_name.cmp(right_name))
    });
    delete
}

pub fn auto_backup_due(last_auto: Option<time::OffsetDateTime>, now: time::OffsetDateTime) -> bool {
    match last_auto {
        None => true,
        Some(last) => now - last >= time::Duration::hours(AUTO_BACKUP_INTERVAL_HOURS),
    }
}

pub fn request_restore(
    data_dir: &Path,
    backups_dir: &Path,
    file_name: &str,
    app_max_schema_version: u32,
) -> Result<(), String> {
    let _lock = restore::lock(data_dir)?;
    let backup_path = pending_restart::source_path(backups_dir, file_name)?;
    validate_backup_file(&backup_path, app_max_schema_version)?;
    let pending = PendingRestore {
        file_name: file_name.to_owned(),
        requested_at: time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .map_err(|e| format!("生成恢复时间失败：{e}"))?,
        source_hash: Some(file_hash(&backup_path)?),
        app_max_schema_version,
        phase: RestorePhase::Requested,
        pre_restore_file_name: None,
        backup_created_at: None,
        replacement_hash: None,
        install_id: None,
        report_error: None,
    };
    if restore::exists(&data_dir.join(PENDING_RESTORE_FILE))? {
        return Err("已有待完成的恢复，请先重启应用完成恢复".to_owned());
    }
    write_json(&data_dir.join(PENDING_RESTORE_FILE), &pending)?;
    Ok(())
}

/// 在打开数据库前执行；更换数据库后，必须先重置额度授权才能清除标记。
pub fn apply_pending_restore(
    data_dir: &Path,
    backups_dir: &Path,
    reset_authorization: impl FnOnce() -> Result<(), String>,
) -> Result<Option<RestoreReport>, String> {
    restore::apply(data_dir, backups_dir, reset_authorization)
}

/// 仅保留消费历史。单张和全量授权一起撤销、回读，失败时保留待恢复标记。
pub(crate) fn clear_restored_job_authorizations(conn: &mut Connection) -> Result<(), String> {
    let failure = |error| format!("清除恢复资料中的单张额度授权失败，已停止启动：{error}");
    let tx = conn.transaction().map_err(failure)?;
    let has_single:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('ai_jobs') WHERE name='spend_authorized_until')",[],|r|r.get(0)).map_err(failure)?;
    if has_single {
        tx.execute("UPDATE ai_jobs SET spend_authorized_until = NULL WHERE spend_authorized_until IS NOT NULL", []).map_err(failure)?;
    }
    // 保留原批次、成员和费用证据，撤销消费资格。旧版本可能没有通用任务表。
    let has_jobs: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='jobs')",
            [],
            |r| r.get(0),
        )
        .map_err(failure)?;
    if has_jobs {
        tx.execute(
            "UPDATE jobs SET payload_json=json_set(payload_json,'$.revokedByRestore',1)
          WHERE type='summarize' AND idempotency_key GLOB 'spend-batch:v1:*'
          AND json_extract(payload_json,'$.revokedByRestore') IS NOT 1",
            [],
        )
        .map_err(|e| format!("恢复后撤销全量授权失败，已停止启动：{e}"))?;
    }
    let single = has_single
        && tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM ai_jobs WHERE spend_authorized_until IS NOT NULL)",
                [],
                |r| r.get::<_, bool>(0),
            )
            .map_err(failure)?;
    let batch=has_jobs && tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs WHERE type='summarize' AND idempotency_key GLOB 'spend-batch:v1:*'
            AND json_extract(payload_json,'$.revokedByRestore') IS NOT 1)",
        [],|r|r.get::<_,bool>(0)).map_err(failure)?;
    if single || batch {
        return Err("恢复后仍有消费授权，已停止启动。".into());
    }
    tx.commit().map_err(failure)?;
    Ok(())
}

pub fn backup_status(
    data_dir: &Path,
    backups_dir: &Path,
    now: time::OffsetDateTime,
) -> BackupStatus {
    let backups = list_backups(backups_dir);
    let last_auto_at = backups
        .iter()
        .find(|item| item.kind == BackupKind::Auto)
        .map(|item| item.created_at.clone());
    let next_auto_at = match last_auto_at.as_deref().and_then(parse_rfc3339) {
        Some(last) => last
            .checked_add(time::Duration::hours(AUTO_BACKUP_INTERVAL_HOURS))
            .unwrap_or(now),
        None => now,
    };
    let (restore_state, last_restore) = pending_restart::status(data_dir);
    BackupStatus {
        restore_state,
        last_auto_at,
        next_auto_at: format_rfc3339(next_auto_at),
        last_restore,
    }
}

pub(crate) fn parse_rfc3339(text: &str) -> Option<time::OffsetDateTime> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (body, offset_seconds) = split_rfc3339_offset(text)?;
    let (date_part, time_part) = body.split_once('T')?;
    let time_part = time_part.split('.').next().unwrap_or(time_part);
    let mut date_fields = date_part.split('-');
    let year: i32 = date_fields.next()?.parse().ok()?;
    let month: u8 = date_fields.next()?.parse().ok()?;
    let day: u8 = date_fields.next()?.parse().ok()?;
    if date_fields.next().is_some() {
        return None;
    }
    let mut clock_fields = time_part.split(':');
    let hour: u8 = clock_fields.next()?.parse().ok()?;
    let minute: u8 = clock_fields.next()?.parse().ok()?;
    let second: u8 = clock_fields.next()?.parse().ok()?;
    if clock_fields.next().is_some() {
        return None;
    }
    let month = time::Month::try_from(month).ok()?;
    let date = time::Date::from_calendar_date(year, month, day).ok()?;
    let clock = time::Time::from_hms(hour, minute, second).ok()?;
    let offset = time::UtcOffset::from_whole_seconds(offset_seconds).ok()?;
    Some(time::PrimitiveDateTime::new(date, clock).assume_offset(offset))
}

fn backup_file_name(kind: BackupKind, now: time::OffsetDateTime, suffix: Option<u32>) -> String {
    let stamp = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    );
    match suffix {
        None => format!("{}-{stamp}.sqlite3", kind_prefix(kind)),
        Some(index) => format!("{}-{stamp}-{index}.sqlite3", kind_prefix(kind)),
    }
}

fn kind_prefix(kind: BackupKind) -> &'static str {
    match kind {
        BackupKind::Auto => "auto",
        BackupKind::Manual => "manual",
        BackupKind::PreRestore => "pre-restore",
        BackupKind::PreMigrate => "pre-migrate",
    }
}

fn classify_backup_name(file_name: &str) -> Option<(BackupKind, Option<time::OffsetDateTime>)> {
    if !file_name.ends_with(".sqlite3") {
        return None;
    }
    let stem = file_name.trim_end_matches(".sqlite3");
    if let Some(index) = stem.rfind(".pre-migration-") {
        let stamp = &stem[index + ".pre-migration-".len()..];
        if !stamp.is_empty() && stamp.chars().all(|ch| ch.is_ascii_digit()) {
            return Some((BackupKind::PreMigrate, parse_epoch_digits(stamp)));
        }
    }
    let (kind, rest) = if let Some(rest) = stem.strip_prefix("auto-") {
        (BackupKind::Auto, rest)
    } else if let Some(rest) = stem.strip_prefix("pre-restore-") {
        (BackupKind::PreRestore, rest)
    } else if let Some(rest) = stem.strip_prefix("pre-migrate-") {
        (BackupKind::PreMigrate, rest)
    } else if let Some(rest) = stem.strip_prefix("manual-") {
        (BackupKind::Manual, rest)
    } else {
        return None;
    };
    if !rest.contains('-') && rest.chars().all(|ch| ch.is_ascii_digit()) {
        return Some((kind, parse_epoch_digits(rest)));
    }
    Some((kind, Some(parse_compact_stamp(rest)?)))
}

fn parse_compact_stamp(rest: &str) -> Option<time::OffsetDateTime> {
    let (date, tail) = rest.split_once('-')?;
    let hms = match tail.split_once('-') {
        Some((hms, suffix)) => {
            if suffix.is_empty() || !suffix.chars().all(|ch| ch.is_ascii_digit()) {
                return None;
            }
            hms
        }
        None => tail,
    };
    if date.len() != 8 || hms.len() != 6 {
        return None;
    }
    if !date.chars().all(|ch| ch.is_ascii_digit()) || !hms.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let year: i32 = date[0..4].parse().ok()?;
    let month: u8 = date[4..6].parse().ok()?;
    let day: u8 = date[6..8].parse().ok()?;
    let hour: u8 = hms[0..2].parse().ok()?;
    let minute: u8 = hms[2..4].parse().ok()?;
    let second: u8 = hms[4..6].parse().ok()?;
    let month = time::Month::try_from(month).ok()?;
    let date = time::Date::from_calendar_date(year, month, day).ok()?;
    let clock = time::Time::from_hms(hour, minute, second).ok()?;
    Some(time::PrimitiveDateTime::new(date, clock).assume_utc())
}

fn parse_epoch_digits(digits: &str) -> Option<time::OffsetDateTime> {
    if digits.len() < 10 || !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let value: i128 = digits.parse().ok()?;
    let seconds = if digits.len() >= 13 {
        value / 1000
    } else {
        value
    };
    let seconds = i64::try_from(seconds).ok()?;
    time::OffsetDateTime::from_unix_timestamp(seconds).ok()
}

fn reject_untrusted_file_name(file_name: &str) -> Result<(), String> {
    let path = Path::new(file_name);
    // DOS 设备名不区分大小写，扩展名和设备名后的空格都不能使它成为普通文件。
    let stem = file_name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || matches!(
        port,
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    );
    let invalid = file_name.is_empty()
        || device
        || file_name.ends_with(['.', ' '])
        || file_name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || file_name.chars().any(|ch| ch.is_ascii_control())
        || file_name.contains("..")
        || path.is_absolute()
        || path.components().count() != 1;
    if invalid {
        return Err("只能使用备份目录里的文件名，不能带路径".to_owned());
    }
    Ok(())
}

fn located_backup(backups_dir: &Path, file_name: &str) -> Result<PathBuf, String> {
    reject_untrusted_file_name(file_name)?;
    let path = backups_dir.join(file_name);
    if !path.starts_with(backups_dir) {
        return Err("只能使用备份目录里的文件名，不能带路径".to_owned());
    }
    Ok(path)
}

fn validate_backup_file(path: &Path, app_max_schema_version: u32) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| "找不到这份备份".to_owned())?;
    if metadata.file_type().is_symlink() {
        return Err("不能恢复符号链接".to_owned());
    }
    if !metadata.is_file() {
        return Err("找不到这份备份".to_owned());
    }
    if let Err(error) = integrity_is_ok(path) {
        return Err(format!("这份备份已损坏，已拒绝恢复：{error}"));
    }
    let version = read_stats(path)
        .1
        .ok_or_else(|| "读不出这份备份的迁移版本，已拒绝恢复".to_owned())?;
    let number = version
        .trim()
        .parse::<u32>()
        .map_err(|_| "读不出这份备份的迁移版本，已拒绝恢复".to_owned())?;
    if number > app_max_schema_version {
        return Err(format!(
            "这份备份来自更新的版本（备份是 {version}，本应用只到 {app_max_schema_version:03}），已拒绝恢复"
        ));
    }
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    crate::db::migrations::validate_restore(&c)
}

fn integrity_is_ok(path: &Path) -> Result<(), String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| format!("打开失败：{error}"))?;
    let _ = connection.execute_batch("PRAGMA query_only = ON;");
    let result: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|error| format!("校验失败：{error}"))?;
    if result != "ok" {
        return Err(format!("完整性不是 ok：{result}"));
    }
    Ok(())
}

fn read_stats(path: &Path) -> (Option<i64>, Option<String>) {
    let Ok(connection) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return (None, None);
    };
    let _ = connection.execute_batch("PRAGMA query_only = ON;");
    let repository_count = connection
        .query_row(
            "SELECT COUNT(*) FROM repositories WHERE sync_status = 'active'",
            [],
            |row| row.get(0),
        )
        .ok();
    let schema_version = connection
        .query_row(
            "SELECT CAST(MAX(version) AS TEXT) FROM schema_migrations",
            [],
            |row| row.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten()
        .filter(|version| !version.is_empty());
    (repository_count, schema_version)
}

// 旧版 Switching 中断夹具：先留下旧版格式的快照/标记，再由当前实现接手。
#[cfg(test)]
fn snapshot_current_database(
    data_dir: &Path,
    backups_dir: &Path,
    now: time::OffsetDateTime,
) -> Result<Option<String>, String> {
    create_backup_at(
        &data_dir.join(DATABASE_FILE_NAME),
        backups_dir,
        BackupKind::PreRestore,
        now,
    )
    .map(|info| Some(info.file_name))
}

// 旧版可能在写阶段标记前已移走 WAL。临时主库仍在时可以确认尚未替换，
// 先还原辅助文件再做快照；否则无法判断主库是否已替换，保留现场并阻止启动。
fn recover_legacy_asides(data_dir: &Path) -> Result<(), String> {
    let db_path = data_dir.join(DATABASE_FILE_NAME);
    let entries = [("-wal", "wal-aside"), ("-shm", "shm-aside")];
    if !entries.iter().any(|(_, name)| {
        data_dir
            .join(format!("{DATABASE_FILE_NAME}.{name}"))
            .exists()
    }) {
        return Ok(());
    }
    if !restore_partial(data_dir).is_file() {
        return Err(
            "发现旧版未完成的恢复，无法确认资料库替换状态，已停止启动并保留文件".to_owned(),
        );
    }
    for (suffix, name) in entries {
        let original = sidecar(&db_path, suffix).ok_or_else(|| "资料库路径无效".to_owned())?;
        let aside = data_dir.join(format!("{DATABASE_FILE_NAME}.{name}"));
        if aside.exists() {
            if original.exists() {
                return Err("旧版恢复辅助文件冲突，已停止启动并保留文件".to_owned());
            }
            fs::rename(aside, original)
                .map_err(|error| format!("还原旧版恢复辅助文件失败：{error}"))?;
        }
    }
    sync_dir(data_dir)
}

fn restore_partial(data_dir: &Path) -> PathBuf {
    data_dir.join(format!("{DATABASE_FILE_NAME}.restore-partial"))
}

fn file_hash(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|error| format!("读取恢复文件失败：{error}"))?;
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 65536];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("读取恢复文件失败：{error}"))?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// 确认控制文件及其目录落盘后，才能清除待恢复标记。
pub(crate) fn sync_authorization_file(path: &Path) -> Result<(), String> {
    sync_file(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| "额度控制文件路径无效".to_owned())?;
    sync_dir(parent)
}

fn ensure_writable(path: &Path) -> Result<(), String> {
    let mut perms = fs::metadata(path)
        .map_err(|error| format!("恢复临时文件权限读取失败：{error}"))?
        .permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        const OWNER_WRITE: u32 = 0o200;
        let mode = perms.mode();
        if mode & OWNER_WRITE != 0 {
            return Ok(());
        }
        perms.set_mode(mode | OWNER_WRITE);
    }
    #[cfg(not(unix))]
    {
        if !perms.readonly() {
            return Ok(());
        }
        perms.set_readonly(false);
    }
    fs::set_permissions(path, perms).map_err(|error| format!("恢复临时文件权限设置失败：{error}"))
}

fn sync_file(path: &Path) -> Result<(), String> {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .and_then(|file| file.sync_all())
        .map_err(|error| format!("保存恢复文件失败：{error}"))
}

#[cfg(not(windows))]
pub(crate) fn sync_dir(path: &Path) -> Result<(), String> {
    fs::File::open(path)
        .and_then(|file| file.sync_all())
        .map_err(|error| format!("保存恢复目录失败：{error}"))
}

// Windows 不能在普通目录句柄上调用 FlushFileBuffers；发布由同卷、写穿的原子移动完成。
#[cfg(windows)]
pub(crate) fn sync_dir(_path: &Path) -> Result<(), String> {
    Ok(())
}

// 仅供旧版本“已改名、未更新阶段”中断夹具使用。生产代码不改名已存在的主库。
#[cfg(test)]
fn replace_database_file(data_dir: &Path, partial: &Path) -> Result<(), String> {
    let db_path = data_dir.join(DATABASE_FILE_NAME);
    for (suffix, name) in [("-wal", "wal-aside"), ("-shm", "shm-aside")] {
        let source = sidecar(&db_path, suffix).ok_or_else(|| "资料库路径无效".to_owned())?;
        let aside = data_dir.join(format!("{DATABASE_FILE_NAME}.{name}"));
        if source.exists() {
            if aside.exists() {
                return Err("恢复辅助文件冲突，已停止启动".to_owned());
            }
            fs::rename(source, aside)
                .map_err(|error| format!("移开资料库辅助文件失败：{error}"))?;
        }
    }
    sync_dir(data_dir)?;
    fs::rename(partial, &db_path).map_err(|error| format!("替换资料库失败：{error}"))?;
    sync_dir(data_dir)?;
    Ok(())
}

fn cleanup_asides(data_dir: &Path) -> Result<(), String> {
    for name in ["wal-aside", "shm-aside"] {
        let path = data_dir.join(format!("{DATABASE_FILE_NAME}.{name}"));
        if path.exists() {
            fs::remove_file(path).map_err(|error| format!("清理恢复辅助文件失败：{error}"))?;
        }
    }
    sync_dir(data_dir)
}

fn created_at_for_named_file(file_name: &str, path: &Path) -> Option<String> {
    let (_kind, from_name) = classify_backup_name(file_name)?;
    if let Some(created) = from_name {
        return Some(format_rfc3339(created));
    }
    fs::metadata(path)
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(system_time_to_rfc3339)
}

fn backup_info(
    path: &Path,
    kind: BackupKind,
    file_name: &str,
    created: time::OffsetDateTime,
) -> Result<BackupInfo, String> {
    let bytes = fs::metadata(path)
        .map_err(|error| format!("备份文件读取失败：{error}"))?
        .len();
    let (repository_count, schema_version) = read_stats(path);
    Ok(BackupInfo {
        file_name: file_name.to_owned(),
        kind,
        created_at: format_rfc3339(created),
        bytes,
        repository_count,
        schema_version,
    })
}

fn sidecar(path: &Path, suffix: &str) -> Option<PathBuf> {
    let mut name = path.file_name()?.to_os_string();
    name.push(suffix);
    Some(path.with_file_name(name))
}

fn format_rfc3339(value: time::OffsetDateTime) -> String {
    let value = value.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        value.year(),
        u8::from(value.month()),
        value.day(),
        value.hour(),
        value.minute(),
        value.second()
    )
}

fn system_time_to_rfc3339(value: SystemTime) -> Option<String> {
    let duration = value.duration_since(UNIX_EPOCH).ok()?;
    let seconds = i64::try_from(duration.as_secs()).ok()?;
    let created = time::OffsetDateTime::from_unix_timestamp(seconds).ok()?;
    Some(format_rfc3339(created))
}

fn split_rfc3339_offset(text: &str) -> Option<(&str, i32)> {
    if let Some(body) = text.strip_suffix('Z') {
        return Some((body, 0));
    }
    let split_at = text.rfind(['+', '-'])?;
    if split_at < 11 {
        return None;
    }
    let body = &text[..split_at];
    let offset = &text[split_at..];
    let sign: i32 = if offset.starts_with('+') { 1 } else { -1 };
    let numbers = offset[1..].split(':').collect::<Vec<_>>();
    if numbers.len() != 2 {
        return None;
    }
    let hours: i32 = numbers[0].parse().ok()?;
    let minutes: i32 = numbers[1].parse().ok()?;
    Some((body, sign * (hours * 3600 + minutes * 60)))
}

fn recent_month_keys(now: time::OffsetDateTime, count: usize) -> Vec<(i32, u8)> {
    let mut year = now.year();
    let mut month = u8::from(now.month());
    let mut keys = Vec::with_capacity(count);
    for _ in 0..count {
        keys.push((year, month));
        if month == 1 {
            year -= 1;
            month = 12;
        } else {
            month -= 1;
        }
    }
    keys
}

fn backup_month(entry: &BackupInfo) -> Option<(i32, u8)> {
    let created = parse_rfc3339(&entry.created_at)?;
    Some((created.year(), u8::from(created.month())))
}

fn backup_time_asc(left: &BackupInfo, right: &BackupInfo) -> std::cmp::Ordering {
    parse_rfc3339(&left.created_at)
        .cmp(&parse_rfc3339(&right.created_at))
        .then_with(|| left.file_name.cmp(&right.file_name))
}

fn backup_time_desc(left: &BackupInfo, right: &BackupInfo) -> std::cmp::Ordering {
    backup_time_asc(right, left)
}

pub(crate) fn write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let dir = path.parent().ok_or_else(|| "控制文件路径无效".to_owned())?;
    let scratch = atomic_io::scratch(dir)?;
    let tmp = scratch.path().join("control.partial");
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| format!("编码失败：{error}"))?;
    let mut file =
        fs::File::create_new(&tmp).map_err(|error| format!("创建控制文件失败：{error}"))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("保存控制文件失败：{error}"))?;
    drop(file);
    atomic_io::replace(&tmp, path).map_err(|error| format!("发布控制文件失败：{error}"))?;
    sync_dir(dir)
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| format!("读取失败：{e}"))?;
    if !metadata.file_type().is_file() || metadata.len() > 64 * 1024 {
        return Err("恢复记录不是有效的本机小文件。".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(64 * 1024 + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("读取失败：{e}"))?;
    if bytes.len() > 64 * 1024 {
        return Err("恢复记录过大。".into());
    }
    serde_json::from_slice(&bytes).map_err(|error| format!("解析失败：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("系统时间应可用")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("fsl-backup-{label}-{nanos}"));
            fs::create_dir_all(&path).expect("应能创建临时目录");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct FailBeforePublish;

    impl FailBeforePublish {
        fn arm() -> Self {
            FAIL_BEFORE_PUBLISH.with(|flag| flag.set(true));
            Self
        }
    }

    impl Drop for FailBeforePublish {
        fn drop(&mut self) {
            FAIL_BEFORE_PUBLISH.with(|flag| flag.set(false));
        }
    }

    fn write_sample_db(path: &Path, version: &str, marker: &str, active_count: i64) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("应能创建库目录");
        }
        let connection = Connection::open(path).expect("应能创建测试库");
        connection
            .execute_batch(&format!(
                "
                CREATE TABLE schema_migrations(version TEXT, name TEXT);
                INSERT INTO schema_migrations(version, name) VALUES ('{version}', 'public_views');
                CREATE TABLE repositories(id TEXT, sync_status TEXT);
                CREATE TABLE marker(v TEXT);
                INSERT INTO marker(v) VALUES ('{marker}');
                "
            ))
            .expect("应能写入测试表");
        for index in 0..active_count {
            connection
                .execute(
                    "INSERT INTO repositories(id, sync_status) VALUES (?1, 'active')",
                    [format!("active-{index}")],
                )
                .expect("应能写入有效仓库");
        }
        connection
            .execute(
                "INSERT INTO repositories(id, sync_status) VALUES ('gone', 'removed')",
                [],
            )
            .expect("应能写入已移除仓库");
    }

    fn write_wal_db(path: &Path, marker: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("应能创建库目录");
        }
        let connection = Connection::open(path).expect("应能创建 WAL 测试库");
        connection
            .set_db_config(
                rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
                true,
            )
            .expect("应能关闭关闭时检查点");
        connection
            .execute_batch(&format!(
                "
                PRAGMA journal_mode = WAL;
                PRAGMA wal_autocheckpoint = 0;
                CREATE TABLE schema_migrations(version TEXT, name TEXT);
                INSERT INTO schema_migrations(version, name) VALUES ('029', 'public_views');
                CREATE TABLE marker(v TEXT);
                INSERT INTO marker(v) VALUES ('{marker}');
                "
            ))
            .expect("应能写入 WAL 测试库");
    }

    fn marker_of(path: &Path) -> String {
        let connection = Connection::open(path).expect("应能打开库");
        connection
            .query_row("SELECT v FROM marker", [], |row| row.get(0))
            .expect("应能读出标记")
    }

    fn assert_no_partial(dir: &Path) {
        let entries = fs::read_dir(dir).expect("应能读取目录");
        for entry in entries {
            let name = entry.expect("应能读取目录项").file_name();
            let name = name.to_string_lossy();
            assert!(!name.contains("partial"), "留下了半个文件：{name}");
        }
    }

    fn entry(file_name: &str, kind: BackupKind, created_at: &str) -> BackupInfo {
        BackupInfo {
            file_name: file_name.to_owned(),
            kind,
            created_at: created_at.to_owned(),
            bytes: 8,
            repository_count: Some(1),
            schema_version: Some("029".to_owned()),
        }
    }

    fn auto_at(day: &str, hour: u8) -> BackupInfo {
        let file_name = format!("auto-202610{day}-{hour:02}0000.sqlite3");
        entry(
            &file_name,
            BackupKind::Auto,
            &format!("2026-10-{day}T{hour:02}:00:00Z"),
        )
    }

    fn write_pending(data_dir: &Path, file_name: &str, app_max: u32) {
        let pending = PendingRestore {
            file_name: file_name.to_owned(),
            requested_at: "2026-10-03T00:00:00Z".to_owned(),
            app_max_schema_version: app_max,
            source_hash: None,
            phase: RestorePhase::Requested,
            pre_restore_file_name: None,
            backup_created_at: None,
            replacement_hash: None,
            install_id: None,
            report_error: None,
        };
        write_json(&data_dir.join(PENDING_RESTORE_FILE), &pending).expect("应能写入待恢复标记");
    }

    #[test]
    fn database_file_name_matches_storage() {
        assert_eq!(
            DATABASE_FILE_NAME,
            crate::storage::SQLITE_DATABASE_FILE_NAME
        );
    }

    #[test]
    fn create_backup_passes_integrity_check_and_leaves_no_partial() {
        let dir = TempDir::new("create-ok");
        let db_path = dir.0.join("source.sqlite3");
        let backups = dir.0.join("backups");
        write_sample_db(&db_path, "018", "kept", 2);

        let info = create_backup(&db_path, &backups, BackupKind::Manual).expect("应能创建备份");

        assert_eq!(info.kind, BackupKind::Manual);
        assert_eq!(info.repository_count, Some(2));
        assert_eq!(info.schema_version.as_deref(), Some("018"));
        assert!(info.bytes > 0);
        assert!(info.file_name.starts_with("manual-"));
        assert!(info.file_name.ends_with(".sqlite3"));
        assert!(info.created_at.ends_with('Z'));
        let backup_path = backups.join(&info.file_name);
        assert!(backup_path.is_file());
        integrity_is_ok(&backup_path).expect("新备份应通过完整性检查");
        assert_eq!(marker_of(&backup_path), "kept");
        assert_no_partial(&backups);
    }

    #[test]
    fn create_backup_failure_after_partial_leaves_no_partial() {
        let dir = TempDir::new("create-fail");
        let db_path = dir.0.join("source.sqlite3");
        let backups = dir.0.join("backups");
        write_sample_db(&db_path, "029", "kept", 1);
        let _guard = FailBeforePublish::arm();

        let error =
            create_backup(&db_path, &backups, BackupKind::Auto).expect_err("应在改名前失败");

        assert!(error.contains("写完临时文件后失败"), "{error}");
        assert_no_partial(&backups);
        let published = fs::read_dir(&backups)
            .expect("应能读取备份目录")
            .filter_map(|entry| entry.ok())
            .count();
        assert_eq!(published, 0);
    }

    #[test]
    fn win01_failed_result_publication_keeps_pending_marker() {
        let dir = TempDir::new("结果锁");
        let data = &dir.0;
        let backups = data.join("backups");
        fs::create_dir(&backups).unwrap();
        let name = "manual-20261003-120000.sqlite3";
        fs::write(backups.join(name), b"not sqlite").unwrap();
        write_pending(data, name, 43);
        fs::create_dir(data.join(RESTORE_RESULT_FILE)).unwrap();
        assert!(apply_pending_restore(data, &backups, || panic!("不能重置")).is_err());
        assert!(data.join(PENDING_RESTORE_FILE).exists());
        fs::remove_dir(data.join(RESTORE_RESULT_FILE)).unwrap();
        let report = apply_pending_restore(data, &backups, || panic!("不能重置"))
            .unwrap()
            .unwrap();
        assert!(!report.ok && !data.join(PENDING_RESTORE_FILE).exists());
    }

    #[test]
    fn result_retry_does_not_roll_back_new_writes_or_repeat_reset() {
        let dir = TempDir::new("结果重试");
        let data = &dir.0;
        let db = data.join(DATABASE_FILE_NAME);
        let backups = data.join("backups");
        let name = "中文 Manual.sqlite3";
        write_sample_db(&db, "029", "之前", 1);
        write_sample_db(&backups.join(name), "029", "恢复内容", 1);
        request_restore(data, &backups, name, 43).unwrap();
        fs::create_dir(data.join(RESTORE_RESULT_FILE)).unwrap();
        assert!(apply_pending_restore(data, &backups, || Ok(())).is_err());
        assert_eq!(marker_of(&db), "恢复内容");
        Connection::open(&db)
            .unwrap()
            .execute("UPDATE marker SET v='新增资料'", [])
            .unwrap();
        fs::remove_file(backups.join(name)).unwrap();
        fs::remove_dir(data.join(RESTORE_RESULT_FILE)).unwrap();
        let report = apply_pending_restore(data, &backups, || panic!("只应发布结果"))
            .unwrap()
            .unwrap();
        assert!(report.ok);
        assert_eq!(marker_of(&db), "新增资料");
        assert_eq!(
            marker_of(&backups.join(report.pre_restore_file_name.unwrap())),
            "之前"
        );
        assert_eq!(list_backups(&backups).len(), 1);
    }

    #[test]
    fn committed_install_recovers_without_staging_or_replacing_user_changes() {
        let dir = TempDir::new("切换提交后中断");
        let data = &dir.0;
        let db = data.join(DATABASE_FILE_NAME);
        let backups = data.join("backups");
        let name = "manual-20261003-120000.sqlite3";
        write_wal_db(&db, "原库");
        write_sample_db(&backups.join(name), "029", "新库", 1);
        request_restore(data, &backups, name, 43).unwrap();
        restore::FAIL_AFTER_INSTALL.with(|flag| flag.set(true));
        let mut revoked = 0;
        assert!(apply_pending_restore(data, &backups, || {
            revoked += 1;
            Ok(())
        })
        .is_err());
        assert_eq!(revoked, 1);
        assert_eq!(marker_of(&db), "新库");
        Connection::open(&db)
            .unwrap()
            .execute("UPDATE marker SET v='中断后提交'", [])
            .unwrap();
        fs::remove_file(backups.join(name)).unwrap();
        fs::remove_file(restore::ready_path(data)).unwrap();
        let report = apply_pending_restore(data, &backups, || Ok(()))
            .unwrap()
            .unwrap();
        assert!(report.ok);
        assert_eq!(marker_of(&db), "中断后提交");
        assert_eq!(
            marker_of(&backups.join(report.pre_restore_file_name.unwrap())),
            "原库"
        );
        assert_eq!(list_backups(&backups).len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn idle_connection_keeps_the_same_live_database_after_restore() {
        use std::os::unix::fs::MetadataExt;
        let dir = TempDir::new("旧连接");
        let data = &dir.0;
        let db = data.join(DATABASE_FILE_NAME);
        let backups = data.join("backups");
        let name = "manual-20261003-120000.sqlite3";
        write_sample_db(&db, "029", "原库", 1);
        write_sample_db(&backups.join(name), "029", "新库", 1);
        let inode = fs::metadata(&db).unwrap().ino();
        let idle = Connection::open(&db).unwrap();
        assert_eq!(
            idle.query_row("SELECT v FROM marker", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "原库"
        );
        request_restore(data, &backups, name, 43).unwrap();
        assert!(
            apply_pending_restore(data, &backups, || Ok(()))
                .unwrap()
                .unwrap()
                .ok
        );
        assert_eq!(fs::metadata(&db).unwrap().ino(), inode);
        assert_eq!(
            idle.query_row("SELECT v FROM marker", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "新库"
        );
        idle.execute("UPDATE marker SET v='旧连接提交'", [])
            .unwrap();
        assert_eq!(marker_of(&db), "旧连接提交");
    }

    #[test]
    fn failed_backup_leaves_another_writers_partial_and_sidecars_intact() {
        let dir = TempDir::new("部分文件归属");
        let db = dir.0.join("源.sqlite3");
        let backups = dir.0.join("backups");
        fs::create_dir(&backups).unwrap();
        write_sample_db(&db, "029", "源", 1);
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let name = backup_file_name(BackupKind::Manual, now, None);
        let partial = backups.join(format!("{name}.partial"));
        let wal = sidecar(&partial, "-wal").unwrap();
        fs::write(&partial, b"owned-partial").unwrap();
        fs::write(&wal, b"owned-wal").unwrap();
        let _guard = FailBeforePublish::arm();
        assert!(create_backup_at(&db, &backups, BackupKind::Manual, now).is_err());
        assert_eq!(fs::read(&partial).unwrap(), b"owned-partial");
        assert_eq!(fs::read(&wal).unwrap(), b"owned-wal");
        assert!(list_backups(&backups).is_empty());
    }

    #[test]
    fn win01_concurrent_backup_names_are_exclusive() {
        let dir = TempDir::new("并行备份");
        let backups = dir.0.join("backups");
        let db = dir.0.join("源.sqlite3");
        write_sample_db(&db, "029", "共享源", 1);
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let barrier = std::sync::Barrier::new(4);
        let names = std::thread::scope(|scope| {
            (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        create_backup_at(&db, &backups, BackupKind::Manual, now)
                    })
                })
                .collect::<Vec<_>>()
                .into_iter()
                .map(|h| h.join().unwrap().unwrap().file_name)
                .collect::<HashSet<_>>()
        });
        assert_eq!(names.len(), 4);
        for name in names {
            assert_eq!(marker_of(&backups.join(name)), "共享源");
        }
        assert_no_partial(&backups);
    }

    #[test]
    fn win01_missing_source_is_not_created_by_backup() {
        let dir = TempDir::new("中文 空库");
        let missing = dir.0.join("missing.sqlite3");
        let backups = dir.0.join("backups");
        assert!(create_backup(&missing, &backups, BackupKind::Manual).is_err());
        assert!(!missing.exists());
        assert!(list_backups(&backups).is_empty());
    }

    #[test]
    fn win01_refuses_windows_device_and_stream_names_before_io() {
        for name in [
            "NUL",
            "aux.db",
            "cOn",
            "COM1.sql",
            "LPT².txt",
            "CONIN$",
            "x:stream",
            "x.sqlite3 ",
            "x.sqlite3.",
            "a|b",
            "a\nb",
            "a?.sql",
        ] {
            assert!(reject_untrusted_file_name(name).is_err(), "{name:?}");
        }
        for name in ["中文 备份.sqlite3", "contact.sqlite3", "lpt10.sqlite3"] {
            assert!(reject_untrusted_file_name(name).is_ok());
        }
    }

    #[test]
    fn win01_busy_wal_restore_keeps_old_writes_and_retries() {
        let dir = TempDir::new("中文 锁");
        let data = &dir.0;
        let db = data.join(DATABASE_FILE_NAME);
        let backups = data.join("backups");
        let name = "manual-20261003-120000.sqlite3";
        write_wal_db(&db, "已提交");
        write_sample_db(&backups.join(name), "029", "恢复内容", 1);
        request_restore(data, &backups, name, 43).unwrap();
        let writer = Connection::open(&db).unwrap();
        writer
            .execute_batch("BEGIN IMMEDIATE; UPDATE marker SET v='占用时提交'")
            .unwrap();
        let attempt = apply_pending_restore(data, &backups, || Ok(()));
        assert!(attempt.is_err(), "有在途写事务不能替换资料库：{attempt:?}");
        assert!(data.join(PENDING_RESTORE_FILE).is_file());
        assert!(!data.join(RESTORE_RESULT_FILE).exists());
        writer.execute_batch("COMMIT").unwrap();
        drop(writer);
        assert_eq!(marker_of(&db), "占用时提交");
        let report = apply_pending_restore(data, &backups, || Ok(()))
            .unwrap()
            .unwrap();
        assert!(report.ok);
        assert_eq!(
            marker_of(&backups.join(report.pre_restore_file_name.unwrap())),
            "占用时提交"
        );
        assert_eq!(marker_of(&db), "恢复内容");
        assert!(
            apply_pending_restore(data, &backups, || panic!("不能重复替换"))
                .unwrap()
                .is_none()
        );
    }

    #[cfg(windows)]
    #[test]
    fn win01_windows_deny_delete_preserves_original_until_unlock() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = TempDir::new("共享锁");
        let data = &dir.0;
        let db = data.join(DATABASE_FILE_NAME);
        let backups = data.join("backups");
        let name = "manual-20261003-120000.sqlite3";
        write_wal_db(&db, "原库");
        write_sample_db(&backups.join(name), "029", "已恢复", 0);
        request_restore(data, &backups, name, 43).unwrap();
        // FILE_SHARE_READ | FILE_SHARE_WRITE，不授予 FILE_SHARE_DELETE。
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&db)
            .unwrap();
        assert!(apply_pending_restore(data, &backups, || panic!("不能提前重置")).is_err());
        assert!(data.join(PENDING_RESTORE_FILE).is_file());
        assert_eq!(marker_of(&db), "原库");
        drop(held);
        assert!(
            apply_pending_restore(data, &backups, || Ok(()))
                .unwrap()
                .unwrap()
                .ok
        );
        assert_eq!(marker_of(&db), "已恢复");
    }

    #[test]
    fn create_backup_invalid_source_leaves_no_partial() {
        let dir = TempDir::new("create-bad-source");
        let db_path = dir.0.join("not-a-database.sqlite3");
        let backups = dir.0.join("backups");
        fs::create_dir_all(&backups).expect("应能创建备份目录");
        fs::write(&db_path, b"this is not sqlite").expect("应能写入坏文件");

        let error = create_backup(&db_path, &backups, BackupKind::Manual).expect_err("坏库应失败");

        assert!(!error.is_empty());
        assert_no_partial(&backups);
        assert_eq!(fs::read_dir(&backups).expect("应能读取备份目录").count(), 0);
    }

    #[test]
    fn create_backup_same_second_does_not_overwrite() {
        let dir = TempDir::new("create-same-second");
        let db_path = dir.0.join("source.sqlite3");
        let backups = dir.0.join("backups");
        write_sample_db(&db_path, "029", "first", 1);
        let now = time::OffsetDateTime::from_unix_timestamp(1_759_500_000).expect("时间戳应有效");

        let first =
            create_backup_at(&db_path, &backups, BackupKind::Manual, now).expect("第一次应成功");
        let first_bytes = fs::read(backups.join(&first.file_name)).expect("应能读取第一份备份");
        let second =
            create_backup_at(&db_path, &backups, BackupKind::Manual, now).expect("第二次应成功");

        assert_eq!(
            first.file_name,
            backup_file_name(
                BackupKind::Manual,
                now.replace_nanosecond(0).unwrap_or(now),
                None
            )
        );
        assert_eq!(
            second.file_name,
            backup_file_name(
                BackupKind::Manual,
                now.replace_nanosecond(0).unwrap_or(now),
                Some(2)
            )
        );
        assert_ne!(first.file_name, second.file_name);
        assert_eq!(
            fs::read(backups.join(&first.file_name)).expect("第一份备份应还在"),
            first_bytes
        );
        assert!(backups.join(&second.file_name).is_file());
        assert_no_partial(&backups);
    }

    #[test]
    fn retention_plan_table() {
        let now = parse_rfc3339("2026-10-20T12:00:00Z").expect("基准时间应可解析");
        let october_fourteen: Vec<BackupInfo> = (0..14).map(|hour| auto_at("20", hour)).collect();
        let mut october_fifteen = october_fourteen.clone();
        october_fifteen.push(auto_at("20", 14));

        let mut across_months = Vec::new();
        for day in [
            "20", "19", "18", "17", "16", "15", "14", "13", "12", "11", "10", "09", "08", "07",
        ] {
            across_months.push(entry(
                &format!("auto-202610{day}-120000.sqlite3"),
                BackupKind::Auto,
                &format!("2026-10-{day}T12:00:00Z"),
            ));
        }
        across_months.push(entry(
            "auto-20260928-120000.sqlite3",
            BackupKind::Auto,
            "2026-09-28T12:00:00Z",
        ));
        across_months.push(entry(
            "auto-20260915-120000.sqlite3",
            BackupKind::Auto,
            "2026-09-15T12:00:00Z",
        ));
        across_months.push(entry(
            "auto-20260902-120000.sqlite3",
            BackupKind::Auto,
            "2026-09-02T12:00:00Z",
        ));
        across_months.push(entry(
            "auto-20260830-120000.sqlite3",
            BackupKind::Auto,
            "2026-08-30T12:00:00Z",
        ));
        across_months.push(entry(
            "auto-20260801-120000.sqlite3",
            BackupKind::Auto,
            "2026-08-01T12:00:00Z",
        ));
        across_months.push(entry(
            "auto-20260731-120000.sqlite3",
            BackupKind::Auto,
            "2026-07-31T12:00:00Z",
        ));
        across_months.push(entry(
            "manual-20200101-000000.sqlite3",
            BackupKind::Manual,
            "2020-01-01T00:00:00Z",
        ));
        across_months.push(entry(
            "pre-restore-20200101-000000.sqlite3",
            BackupKind::PreRestore,
            "2020-01-01T00:00:00Z",
        ));
        across_months.push(entry(
            "fox-stars-lab.sqlite3.pre-migration-1577836800000.sqlite3",
            BackupKind::PreMigrate,
            "2020-01-01T00:00:00Z",
        ));

        let mut protected_with_old_autos = vec![
            entry(
                "manual-20190101-000000.sqlite3",
                BackupKind::Manual,
                "2019-01-01T00:00:00Z",
            ),
            entry(
                "pre-restore-20190101-000000.sqlite3",
                BackupKind::PreRestore,
                "2019-01-01T00:00:00Z",
            ),
            entry(
                "pre-migrate-20190101-000000.sqlite3",
                BackupKind::PreMigrate,
                "2019-01-01T00:00:00Z",
            ),
        ];
        for day in 1..=16 {
            protected_with_old_autos.push(entry(
                &format!("auto-202001{day:02}-000000.sqlite3"),
                BackupKind::Auto,
                &format!("2020-01-{day:02}T00:00:00Z"),
            ));
        }

        let cases = [
            ("恰好 14 份", october_fourteen, Vec::<String>::new()),
            (
                "超过 14 份",
                october_fifteen,
                vec!["auto-20261020-000000.sqlite3".to_owned()],
            ),
            (
                "跨月每月留最新一份",
                across_months,
                vec![
                    "auto-20260731-120000.sqlite3".to_owned(),
                    "auto-20260801-120000.sqlite3".to_owned(),
                    "auto-20260902-120000.sqlite3".to_owned(),
                    "auto-20260915-120000.sqlite3".to_owned(),
                ],
            ),
            (
                "手动、恢复前、迁移前永不删除",
                protected_with_old_autos,
                vec![
                    "auto-20200101-000000.sqlite3".to_owned(),
                    "auto-20200102-000000.sqlite3".to_owned(),
                ],
            ),
            ("空列表", Vec::new(), Vec::new()),
        ];

        for (name, entries, expected) in cases {
            let mut actual = plan_retention(&entries, now);
            let mut expected = expected.clone();
            actual.sort();
            expected.sort();
            assert_eq!(actual, expected, "{name}");
            assert!(
                actual
                    .iter()
                    .all(|file_name| file_name.starts_with("auto-")),
                "{name} 删到了非自动备份：{actual:?}"
            );
        }
    }

    #[test]
    fn auto_backup_due_boundaries() {
        let now = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("时间戳应有效");
        let under = now
            .checked_sub(time::Duration::hours(19) + time::Duration::minutes(59))
            .expect("19 小时 59 分应能相减");
        let exact = now
            .checked_sub(time::Duration::hours(20))
            .expect("20 小时应能相减");

        assert!(!auto_backup_due(Some(under), now));
        assert!(auto_backup_due(Some(exact), now));
        assert!(auto_backup_due(None, now));
    }

    #[test]
    fn list_backups_sorts_kinds_and_skips_unknown() {
        let dir = TempDir::new("list");
        let backups = dir.0.join("backups");
        fs::create_dir_all(&backups).expect("应能创建备份目录");
        write_sample_db(
            &backups.join("auto-20261003-140000.sqlite3"),
            "029",
            "auto",
            2,
        );
        write_sample_db(
            &backups.join("auto-20261003-140000-2.sqlite3"),
            "029",
            "auto-2",
            1,
        );
        write_sample_db(
            &backups.join("manual-20261003-150000.sqlite3"),
            "029",
            "manual",
            1,
        );
        write_sample_db(
            &backups.join("pre-restore-20261002-090000.sqlite3"),
            "028",
            "pre",
            1,
        );
        write_sample_db(
            &backups.join("fox-stars-lab.sqlite3.pre-migration-1720000000000.sqlite3"),
            "018",
            "migration",
            1,
        );
        fs::write(
            backups.join("manual-1710000000000.sqlite3"),
            b"not a database",
        )
        .expect("应能写入旧式坏备份");
        fs::write(
            backups.join("auto-20261003-140000.sqlite3.partial"),
            b"half",
        )
        .expect("应能写入半成品");
        fs::write(backups.join("notes.txt"), b"ignore").expect("应能写入未知文件");
        fs::write(backups.join("backup.sqlite3"), b"unknown").expect("应能写入未知库文件");

        let listed = list_backups(&backups);
        let names: Vec<&str> = listed.iter().map(|item| item.file_name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "manual-20261003-150000.sqlite3",
                "auto-20261003-140000.sqlite3",
                "auto-20261003-140000-2.sqlite3",
                "pre-restore-20261002-090000.sqlite3",
                "fox-stars-lab.sqlite3.pre-migration-1720000000000.sqlite3",
                "manual-1710000000000.sqlite3",
            ]
        );
        assert_eq!(
            listed.iter().map(|item| item.kind).collect::<Vec<_>>(),
            vec![
                BackupKind::Manual,
                BackupKind::Auto,
                BackupKind::Auto,
                BackupKind::PreRestore,
                BackupKind::PreMigrate,
                BackupKind::Manual,
            ]
        );
        assert_eq!(listed[1].repository_count, Some(2));
        assert_eq!(listed[1].schema_version.as_deref(), Some("029"));
        assert_eq!(listed[1].created_at, "2026-10-03T14:00:00Z");
        assert_eq!(listed[5].repository_count, None);
        assert_eq!(listed[5].schema_version, None);
        let migration_at = parse_epoch_digits("1720000000000").expect("迁移时间戳应可解析");
        assert_eq!(listed[4].created_at, format_rfc3339(migration_at));
    }

    #[test]
    fn request_restore_rejects_path_traversal() {
        let dir = TempDir::new("reject-path");
        let data_dir = dir.0.join("data");
        let backups = data_dir.join("backups");
        fs::create_dir_all(&backups).expect("应能创建目录");
        let outside = dir.0.join("outside.txt");
        fs::write(&outside, b"sentinel").expect("应能写入外部文件");
        let names = ["../x", "a/b", "/tmp/x.sqlite3", r"..\x", "foo..bar.sqlite3"];

        for file_name in names {
            let error = request_restore(&data_dir, &backups, file_name, 29)
                .expect_err("带路径的名字应被拒绝");
            assert!(error.contains("不能带路径"), "{file_name}: {error}");
        }
        assert!(!data_dir.join(PENDING_RESTORE_FILE).exists());
        assert_eq!(fs::read(&outside).expect("外部文件应还在"), b"sentinel");
    }

    #[test]
    fn request_restore_rejects_corrupt_backup() {
        let dir = TempDir::new("reject-corrupt");
        let data_dir = dir.0.join("data");
        let backups = data_dir.join("backups");
        fs::create_dir_all(&backups).expect("应能创建目录");
        fs::write(backups.join("manual-20261003-120000.sqlite3"), b"broken")
            .expect("应能写入损坏备份");

        let error = request_restore(&data_dir, &backups, "manual-20261003-120000.sqlite3", 29)
            .expect_err("损坏备份应被拒绝");

        assert!(error.contains("损坏"), "{error}");
        assert!(!data_dir.join(PENDING_RESTORE_FILE).exists());
    }

    #[test]
    fn request_restore_rejects_newer_schema() {
        let dir = TempDir::new("reject-version");
        let data_dir = dir.0.join("data");
        let backups = data_dir.join("backups");
        let file_name = "manual-20261003-120000.sqlite3";
        write_sample_db(&backups.join(file_name), "030", "newer", 1);

        let error =
            request_restore(&data_dir, &backups, file_name, 29).expect_err("更高版本应被拒绝");

        assert!(error.contains("这份备份来自更新的版本"), "{error}");
        assert!(!data_dir.join(PENDING_RESTORE_FILE).exists());
    }

    #[test]
    fn request_restore_accepts_valid_backup_without_touching_database() {
        let dir = TempDir::new("accept-restore");
        let data_dir = dir.0.join("data");
        let backups = data_dir.join("backups");
        let db_path = data_dir.join(DATABASE_FILE_NAME);
        fs::create_dir_all(&data_dir).expect("应能创建数据目录");
        fs::write(&db_path, b"live-bytes").expect("应能写入活动库");
        let before = fs::read(&db_path).expect("应能读取活动库");
        let file_name = "manual-20261003-120000.sqlite3";
        write_sample_db(&backups.join(file_name), "029", "backup", 1);

        request_restore(&data_dir, &backups, file_name, 29).expect("正常备份应被接受");

        assert_eq!(fs::read(&db_path).expect("活动库应还在"), before);
        let pending: PendingRestore =
            read_json(&data_dir.join(PENDING_RESTORE_FILE)).expect("应写下待恢复标记");
        assert_eq!(pending.file_name, file_name);
        assert_eq!(pending.app_max_schema_version, 29);
        assert!(!data_dir.join(RESTORE_RESULT_FILE).exists());
    }

    #[test]
    fn apply_pending_restore_replaces_database_and_saves_pre_restore() {
        let dir = TempDir::new("apply-ok");
        let data_dir = dir.0.join("data");
        let backups = data_dir.join("backups");
        fs::create_dir_all(&backups).expect("应能创建备份目录");
        let db_path = data_dir.join(DATABASE_FILE_NAME);
        write_wal_db(&db_path, "before");
        let wal = sidecar(&db_path, "-wal").expect("应有 wal 路径");
        let shm = sidecar(&db_path, "-shm").expect("应有 shm 路径");
        assert!(wal.is_file(), "关闭连接后 wal 应仍在，恢复才需要把它删掉");
        assert!(shm.is_file(), "关闭连接后 shm 应仍在");
        let file_name = "manual-20261003-120000.sqlite3";
        write_sample_db(&backups.join(file_name), "029", "after", 0);
        write_pending(&data_dir, file_name, 29);

        let report = apply_pending_restore(&data_dir, &backups, || Ok(()))
            .expect("恢复应执行成功")
            .expect("有标记时应返回报告");

        assert!(report.ok, "{report:?}");
        assert_eq!(report.error, None);
        assert_eq!(report.file_name, file_name);
        assert_eq!(
            report.backup_created_at.as_deref(),
            Some("2026-10-03T12:00:00Z")
        );
        let pre_name = report.pre_restore_file_name.expect("应生成恢复前备份");
        assert!(pre_name.starts_with("pre-restore-"));
        assert_eq!(marker_of(&db_path), "after");
        assert_eq!(marker_of(&backups.join(&pre_name)), "before");
        assert!(!wal.exists());
        assert!(!shm.exists());
        assert!(!data_dir.join(PENDING_RESTORE_FILE).exists());
        let result =
            fs::read_to_string(data_dir.join(RESTORE_RESULT_FILE)).expect("应写下恢复结果");
        assert!(result.contains(file_name));
        assert_no_partial(&backups);
    }

    #[test]
    fn apply_pending_restore_corrupt_backup_keeps_database_bytes() {
        let dir = TempDir::new("apply-corrupt");
        let data_dir = dir.0.join("data");
        let backups = data_dir.join("backups");
        fs::create_dir_all(&backups).expect("应能创建备份目录");
        let db_path = data_dir.join(DATABASE_FILE_NAME);
        let original = b"live-database-bytes-v1".to_vec();
        fs::write(&db_path, &original).expect("应能写入活动库");
        let file_name = "manual-20261003-120000.sqlite3";
        fs::write(backups.join(file_name), b"broken-backup").expect("应能写入损坏备份");
        write_pending(&data_dir, file_name, 29);

        let report = apply_pending_restore(&data_dir, &backups, || Ok(()))
            .expect("应能记录错误")
            .expect("损坏备份也应返回报告");

        assert!(!report.ok);
        let error = report.error.expect("应有失败原因");
        assert!(error.contains("损坏"), "{error}");
        assert_eq!(fs::read(&db_path).expect("活动库应还在"), original);
        assert!(!data_dir.join(PENDING_RESTORE_FILE).exists());
        let result =
            fs::read_to_string(data_dir.join(RESTORE_RESULT_FILE)).expect("应写下失败原因");
        assert!(result.contains("损坏"), "{result}");
        let pre_restore_count = fs::read_dir(&backups)
            .expect("应能读取备份目录")
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("pre-restore-")
            })
            .count();
        assert_eq!(pre_restore_count, 0);
    }

    #[test]
    fn apply_pending_restore_without_marker_does_nothing() {
        let dir = TempDir::new("apply-none");
        let data_dir = dir.0.join("data");
        fs::create_dir_all(&data_dir).expect("应能创建数据目录");
        let db_path = data_dir.join(DATABASE_FILE_NAME);
        let original = b"untouched-database".to_vec();
        fs::write(&db_path, &original).expect("应能写入活动库");
        let backups = data_dir.join("backups");
        let before = fs::read_dir(&data_dir)
            .expect("应能读取数据目录")
            .map(|entry| entry.expect("应能读取目录项").file_name())
            .collect::<Vec<_>>();

        let report = apply_pending_restore(&data_dir, &backups, || Ok(())).expect("无标记时应成功");

        assert!(report.is_none());
        assert_eq!(fs::read(&db_path).expect("活动库应还在"), original);
        assert!(!backups.exists());
        assert!(!data_dir.join(RESTORE_RESULT_FILE).exists());
        assert!(!data_dir.join(PENDING_RESTORE_FILE).exists());
        let after = fs::read_dir(&data_dir)
            .expect("应能读取数据目录")
            .map(|entry| entry.expect("应能读取目录项").file_name())
            .collect::<Vec<_>>();
        assert_eq!(before, after);
    }
    #[test]
    fn reset_failure_blocks_and_retry_does_not_replace_again() {
        let dir = TempDir::new("reset-retry");
        let data = dir.0.join("data");
        let backups = data.join("backups");
        let db = data.join(DATABASE_FILE_NAME);
        let name = "manual-20261003-120000.sqlite3";
        write_sample_db(&db, "029", "before", 0);
        write_sample_db(&backups.join(name), "029", "after", 0);
        write_pending(&data, name, 29);
        let error = apply_pending_restore(&data, &backups, || Err("test failure".to_owned()))
            .expect_err("重置失败必须阻止启动");
        assert!(error.contains("重置失败"));
        let pending: PendingRestore =
            read_json(&data.join(PENDING_RESTORE_FILE)).expect("标记应保留");
        assert_eq!(pending.phase, RestorePhase::Switching);
        let snapshot = pending.pre_restore_file_name.expect("应保留恢复前快照");
        assert_eq!(marker_of(&backups.join(&snapshot)), "before");
        assert_eq!(marker_of(&db), "before");
        fs::remove_file(backups.join(name)).expect("模拟恢复来源消失");
        let report = apply_pending_restore(&data, &backups, || Ok(()))
            .expect("重试重置应成功")
            .expect("应返回报告");
        assert_eq!(
            marker_of(&backups.join(report.pre_restore_file_name.unwrap())),
            "before"
        );
        assert_eq!(marker_of(&backups.join(snapshot)), "before");
        assert_eq!(marker_of(&db), "after");
        assert!(!data.join(PENDING_RESTORE_FILE).exists());
    }

    #[test]
    fn restart_before_replace_rechecks_file_and_preserves_committed_wal() {
        let dir = TempDir::new("before-replace");
        let data = dir.0.join("data");
        let backups = data.join("backups");
        let db = data.join(DATABASE_FILE_NAME);
        let name = "manual-20261003-120000.sqlite3";
        write_wal_db(&db, "committed");
        write_sample_db(&backups.join(name), "029", "after", 0);
        write_pending(&data, name, 29);
        let snapshot = snapshot_current_database(&data, &backups, time::OffsetDateTime::now_utc())
            .unwrap()
            .unwrap();
        let partial = restore_partial(&data);
        fs::copy(backups.join(name), &partial).unwrap();
        let mut pending: PendingRestore = read_json(&data.join(PENDING_RESTORE_FILE)).unwrap();
        pending.phase = RestorePhase::Switching;
        pending.pre_restore_file_name = Some(snapshot.clone());
        pending.replacement_hash = Some(file_hash(&partial).unwrap());
        write_json(&data.join(PENDING_RESTORE_FILE), &pending).unwrap();
        fs::write(&partial, b"interrupted").unwrap();
        assert!(apply_pending_restore(&data, &backups, || panic!("校验失败不得继续")).is_err());
        assert_eq!(marker_of(&db), "committed");
        fs::copy(backups.join(name), &partial).unwrap();
        let report = apply_pending_restore(&data, &backups, || Ok(()))
            .unwrap()
            .unwrap();
        assert!(report.ok);
        assert_eq!(marker_of(&db), "after");
        assert_eq!(marker_of(&backups.join(snapshot)), "committed");
    }

    #[test]
    fn crash_after_database_rename_keeps_snapshot_and_only_resets() {
        let dir = TempDir::new("rename-window");
        let data = dir.0.join("data");
        let backups = data.join("backups");
        let db = data.join(DATABASE_FILE_NAME);
        let name = "manual-20261003-120000.sqlite3";
        write_sample_db(&db, "029", "before", 0);
        write_sample_db(&backups.join(name), "029", "after", 0);
        write_pending(&data, name, 29);
        let snapshot = snapshot_current_database(&data, &backups, time::OffsetDateTime::now_utc())
            .expect("快照应成功")
            .expect("应有快照");
        let partial = restore_partial(&data);
        fs::copy(backups.join(name), &partial).expect("应复制恢复文件");
        let mut pending: PendingRestore =
            read_json(&data.join(PENDING_RESTORE_FILE)).expect("应有标记");
        pending.phase = RestorePhase::Switching;
        pending.pre_restore_file_name = Some(snapshot.clone());
        pending.replacement_hash = Some(file_hash(&partial).expect("应算出校验值"));
        write_json(&data.join(PENDING_RESTORE_FILE), &pending).expect("应保存阶段");
        replace_database_file(&data, &partial).expect("模拟改名后中断");
        fs::remove_file(backups.join(name)).expect("模拟来源消失");
        let report = apply_pending_restore(&data, &backups, || Ok(()))
            .expect("应从改名窗口继续")
            .expect("应返回报告");
        assert_eq!(
            report.pre_restore_file_name.as_deref(),
            Some(snapshot.as_str())
        );
        assert_eq!(marker_of(&backups.join(snapshot)), "before");
        assert_eq!(marker_of(&db), "after");
        assert!(!data.join(PENDING_RESTORE_FILE).exists());
    }
    #[test]
    fn legacy_interruption_restores_wal_before_snapshot() {
        let dir = TempDir::new("legacy-wal");
        let data = dir.0.join("data");
        let backups = data.join("backups");
        let db = data.join(DATABASE_FILE_NAME);
        let name = "manual-20261003-120000.sqlite3";
        write_wal_db(&db, "before");
        write_sample_db(&backups.join(name), "029", "after", 0);
        fs::write(data.join(PENDING_RESTORE_FILE), format!(r#"{{"fileName":"{name}","requestedAt":"2026-10-03T00:00:00Z","appMaxSchemaVersion":29}}"#)).expect("应写旧版标记");
        fs::copy(backups.join(name), restore_partial(&data)).expect("应模拟旧版临时库");
        fs::rename(
            sidecar(&db, "-wal").expect("应有路径"),
            data.join(format!("{DATABASE_FILE_NAME}.wal-aside")),
        )
        .expect("应模拟旧版移走 WAL");
        let report = apply_pending_restore(&data, &backups, || Ok(()))
            .expect("应恢复")
            .expect("应有结果");
        let snapshot = report.pre_restore_file_name.expect("应有恢复前快照");
        assert_eq!(marker_of(&backups.join(snapshot)), "before");
        assert_eq!(marker_of(&db), "after");
    }

    #[test]
    fn ambiguous_legacy_interruption_stops_without_modifying_files() {
        let dir = TempDir::new("legacy-ambiguous");
        let data = dir.0.join("data");
        let backups = data.join("backups");
        let db = data.join(DATABASE_FILE_NAME);
        write_wal_db(&db, "before");
        write_pending(&data, "manual-20261003-120000.sqlite3", 29);
        let aside = data.join(format!("{DATABASE_FILE_NAME}.wal-aside"));
        fs::rename(sidecar(&db, "-wal").expect("应有路径"), &aside).expect("应模拟旧版移走 WAL");
        let error = apply_pending_restore(&data, &backups, || panic!("不应重置授权"))
            .expect_err("状态不明必须停止启动");
        assert!(error.contains("无法确认"));
        assert!(aside.is_file());
        assert!(data.join(PENDING_RESTORE_FILE).is_file());
        assert!(!backups.exists());
    }
    #[test]
    fn restored_valid_single_card_authorization_cannot_claim_at_zero_budget() {
        let dir = TempDir::new("restored-authorization");
        let data = dir.0.join("data");
        let backups = data.join("backups");
        let db = data.join(DATABASE_FILE_NAME);
        let name = "manual-20261003-120000.sqlite3";
        write_sample_db(&db, "029", "before", 0);
        fs::create_dir_all(&backups).expect("应能创建备份目录");
        let saved = backups.join(name);
        crate::db::migrations::migrate_database(&saved).expect("应创建真实结构的测试备份");
        let conn = Connection::open(&saved).expect("应打开测试备份");
        conn.execute(
            "INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test')",
            [],
        )
        .expect("应创建测试账户");
        conn.execute("INSERT INTO ai_jobs(id, account_id, job_type, target_type, target_id, status, spend_authorized_until) VALUES ('job-1', 'acct', 'repo_card', 'repository', 'repo-1', 'queued', '2999-01-01T00:00:00.000Z')", []).expect("应写入仍有效的授权");
        drop(conn);
        let control = crate::jobs::queue_control_path(&db);
        crate::jobs::set_daily_budget(&control, 100_000).expect("应设置测试额度");
        request_restore(&data, &backups, name, u32::MAX).expect("应能请求恢复");
        apply_pending_restore(&data, &backups, || {
            crate::jobs::reset_spending_authorization(&control)
        })
        .expect("应完成恢复")
        .expect("应返回恢复结果");
        let mut conn = crate::jobs::open_db(&db).expect("应打开恢复的测试库");
        let authorization: Option<String> = conn
            .query_row(
                "SELECT spend_authorized_until FROM ai_jobs WHERE id = 'job-1'",
                [],
                |row| row.get(0),
            )
            .expect("任务应存在");
        assert_eq!(authorization, None);
        assert_eq!(crate::jobs::read_control(&control).daily_budget_tokens, 0);
        let candidates = [crate::jobs::ClaimCandidate {
            job_type: "repo_card".to_owned(),
            spends_tokens: true,
        }];
        let gate = crate::jobs::BudgetGate {
            paused: false,
            daily_budget_tokens: 0,
            unlimited: false,
            full_scan_periods: vec![],
        };
        assert!(crate::jobs::claim_next(
            &mut conn,
            &crate::jobs::now_db_time(),
            &candidates,
            &gate
        )
        .expect("应能检查任务")
        .is_none());
    }

    #[test]
    fn failed_authorization_clear_keeps_restore_pending() {
        let dir = TempDir::new("clear-authorization-failure");
        let data = dir.0.join("data");
        let backups = data.join("backups");
        let db = data.join(DATABASE_FILE_NAME);
        let name = "manual-20261003-120000.sqlite3";
        write_sample_db(&db, "029", "before", 0);
        let saved = backups.join(name);
        write_sample_db(&saved, "029", "after", 0);
        let conn = Connection::open(&saved).expect("应打开测试备份");
        conn.execute_batch("CREATE TABLE ai_jobs(spend_authorized_until TEXT); INSERT INTO ai_jobs VALUES ('2999-01-01'); CREATE TRIGGER reject_clear BEFORE UPDATE ON ai_jobs BEGIN SELECT RAISE(ABORT, 'clear failed'); END;").expect("应创建失败场景");
        drop(conn);
        write_pending(&data, name, 29);
        let error = apply_pending_restore(&data, &backups, || panic!("清除失败不应继续重置"))
            .expect_err("清除失败必须阻止启动");
        assert!(error.contains("清除恢复资料中的单张额度授权失败"));
        let pending: PendingRestore =
            read_json(&data.join(PENDING_RESTORE_FILE)).expect("应保留标记");
        assert_eq!(pending.phase, RestorePhase::Requested);
        assert_eq!(marker_of(&db), "before");
    }

    #[test]
    fn sync_file_preserves_contents_and_rejects_missing_file() {
        let dir = TempDir::new("sync-file");
        let file = dir.0.join("sample.bin");
        fs::write(&file, b"hello-backup").expect("应能写入测试文件");
        sync_file(&file).expect("可写文件应完成同步");
        assert_eq!(
            fs::read(&file).expect("应能读取同步后的文件"),
            b"hello-backup"
        );

        let missing = dir.0.join("missing.bin");
        assert!(sync_file(&missing).is_err());
        assert!(!missing.exists());
    }

    #[test]
    fn apply_pending_restore_succeeds_for_readonly_backup_file() {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new("readonly-backup");
        let data = dir.0.join("data");
        let backups = data.join("backups");
        let db = data.join(DATABASE_FILE_NAME);
        let name = "manual-20261003-120000.sqlite3";
        write_sample_db(&db, "029", "before", 0);
        let saved = backups.join(name);
        write_sample_db(&saved, "029", "after", 0);

        let mut perms = fs::metadata(&saved)
            .expect("应能读取备份权限")
            .permissions();
        #[cfg(unix)]
        perms.set_mode(0o440);
        #[cfg(not(unix))]
        perms.set_readonly(true);
        fs::set_permissions(&saved, perms).expect("应能将备份设为只读");

        request_restore(&data, &backups, name, 29).expect("应能请求恢复");
        let report = apply_pending_restore(&data, &backups, || Ok(()))
            .expect("只读备份恢复不应失败")
            .expect("应返回恢复报告");
        assert!(report.ok);

        let conn = Connection::open(&db).expect("应能打开恢复后的数据库");
        let marker: String = conn
            .query_row("SELECT v FROM marker LIMIT 1", [], |row| row.get(0))
            .expect("应能读取恢复后的标记");
        assert_eq!(marker, "after");
        assert!(!data.join(PENDING_RESTORE_FILE).exists());

        #[cfg(unix)]
        {
            let restored = fs::metadata(&db).expect("应能读取恢复库权限");
            let backup = fs::metadata(&saved).expect("应能读取备份权限");
            assert_eq!(restored.permissions().mode() & 0o777, 0o640);
            assert_eq!(backup.permissions().mode() & 0o777, 0o440);
        }
        #[cfg(not(unix))]
        {
            let mut restore_perms = fs::metadata(&saved)
                .expect("应能读取备份权限")
                .permissions();
            restore_perms.set_readonly(false);
            let _ = fs::set_permissions(&saved, restore_perms);
        }
    }
}
