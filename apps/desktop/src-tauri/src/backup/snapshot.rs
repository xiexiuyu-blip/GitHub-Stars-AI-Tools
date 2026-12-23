//! 从由 SQLite 管理的一致视图导出独立单文件；绝不逐个复制主库、WAL 和 SHM。
use super::*;
use rusqlite::backup::{Backup, StepResult};

pub(super) fn copy_pages(source: &Connection, destination: &mut Connection) -> Result<(), String> {
    let copy =
        Backup::new(source, destination).map_err(|e| format!("准备 SQLite 复制失败：{e}"))?;
    match copy.step(-1).map_err(|e| format!("SQLite 复制失败：{e}"))? {
        StepResult::Done => Ok(()),
        StepResult::Busy | StepResult::Locked => {
            Err("资料库正被占用，未完成复制，请稍后重试".into())
        }
        _ => Err("SQLite 未完成整库复制".into()),
    }
}

pub(super) fn delete_journal(conn: &Connection) -> Result<(), String> {
    let mode: String = conn
        .query_row("PRAGMA main.journal_mode=DELETE", [], |r| r.get(0))
        .map_err(|e| format!("收齐 SQLite 日志失败：{e}"))?;
    if !mode.eq_ignore_ascii_case("delete") {
        return Err(format!("尚未退出 SQLite 日志模式 {mode}"));
    }
    Ok(())
}

pub(super) fn image(source: &Connection, path: &Path) -> Result<(), String> {
    // 文件在私有目录内独占创建；SQLite 自己管理并关闭这一份副本的所有日志。
    fs::File::create_new(path).map_err(|e| format!("创建临时库失败：{e}"))?;
    {
        let mut dest = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|e| format!("打开临时库失败：{e}"))?;
        copy_pages(source, &mut dest)?;
    }
    // 来自 WAL 库的副本可能带着 WAL 头；按复制后的头重新打开，确保发布不需要辅助文件。
    let dest = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| format!("打开一致性副本失败：{e}"))?;
    delete_journal(&dest)?;
    dest.close()
        .map_err(|(_, e)| format!("关闭一致性副本失败：{e}"))
}

pub(super) fn publish(
    source: &Connection,
    backups_dir: &Path,
    kind: BackupKind,
    now: time::OffsetDateTime,
) -> Result<BackupInfo, String> {
    let now = now.replace_nanosecond(0).unwrap_or(now);
    fs::create_dir_all(backups_dir).map_err(|e| format!("备份目录创建失败：{e}"))?;
    let scratch = atomic_io::scratch(backups_dir)?;
    let partial = scratch.path().join("snapshot.partial");
    image(source, &partial)?;
    integrity_is_ok(&partial).map_err(|e| format!("备份完整性检查失败：{e}"))?;
    sync_file(&partial)?;
    #[cfg(test)]
    if FAIL_BEFORE_PUBLISH.with(|flag| flag.get()) {
        return Err("备份在写完临时文件后失败".into());
    }
    for index in 1..10_000 {
        let name = backup_file_name(kind, now, (index > 1).then_some(index));
        // 旧版本可能仍占用这个名字；自己的发布从来不使用该共享 partial。
        if restore::exists(&backups_dir.join(format!("{name}.partial")))? {
            continue;
        }
        let dst = backups_dir.join(&name);
        match atomic_io::publish_new(&partial, &dst) {
            Ok(()) => {
                sync_dir(backups_dir)?;
                return backup_info(&dst, kind, &name, now);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("发布备份失败：{e}")),
        }
    }
    Err("同一秒内备份太多，请稍后再试".to_owned())
}
