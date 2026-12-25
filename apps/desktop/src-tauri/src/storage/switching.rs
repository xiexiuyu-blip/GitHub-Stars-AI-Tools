//! 清空、启动恢复和专用重启的交接。切换前验证物理锁、日志、在途及设备授权。
//! 不逐个删除活动的 SQLite 文件；由 SQLite 收齐真实日志，最后只需一次主库 unlink。
use super::{sqlite_database_files, LibrarySwitch};
use crate::{backup, jobs::QueueControl};
use rusqlite::Connection;
use std::{fs, io::ErrorKind, path::Path};

fn regular_file(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() => Ok(true),
        Ok(_) => Err("资料库或辅助文件不是普通文件，已保留现场。".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("无法确认资料库或辅助文件状态：{e}")),
    }
}

/// 不让 SQLite 跟随坏的 WAL/SHM/journal 路径，也不在缺少主库时处理遗留日志。
pub(crate) fn check_files(path: &Path) -> Result<bool, String> {
    let main = regular_file(path)?;
    for sibling in sqlite_database_files(path).into_iter().skip(1) {
        if regular_file(&sibling)? && !main {
            return Err("主库缺失但仍有 SQLite 日志，已保留现场。".into());
        }
    }
    Ok(main)
}

fn locked_image(path: &Path) -> Result<Option<Connection>, String> {
    if !check_files(path)? {
        return Ok(None);
    }
    // 独占连接可能仍持有 SQLite 自己的已提交 journal。只有实际 unlink 才要求它已收尾。
    backup::lock_existing_database(path).map(Some)
}

fn ensure_idle(db: &Connection) -> Result<(), String> {
    let failure = |_| "无法确认在途费用，已保留资料库。".to_owned();
    // 正在运行的应用已完成迁移。拒绝把结构损坏、字段缺失当作无在途工作。
    let active: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM ai_jobs WHERE status='running')
            OR EXISTS(SELECT 1 FROM ai_spend_requests WHERE settled_at IS NULL AND status IN ('sent','reserved'))",
        [], |r| r.get(0)).map_err(failure)?;
    if active {
        return Err("还有请求正在结算，已保留资料库。结算后可重新查看额度或再试。".into());
    }
    Ok(())
}

// 已经记为未知的行并非活跃任务，可安全查看、核对或随保全快照换库；不能无备份销毁。
fn ensure_disposable(db: &Connection) -> Result<(), String> {
    let unknown: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM ai_spend_requests WHERE estimated<>0 OR settled_at IS NULL)
            OR EXISTS(SELECT 1 FROM ai_jobs WHERE reserved_tokens>0 OR prompt_version='accounting-unsettled')
            OR EXISTS(SELECT 1 FROM jobs WHERE type='summarize' AND (
                (idempotency_key GLOB 'spend-estimate:v1:*' AND json_extract(payload_json,'$.tokens') IS NOT 0) OR
                (status='pending' AND (idempotency_key GLOB 'spend-due:v1:*' OR
                    idempotency_key GLOB 'legacy-charge-due:v1:*'))))",
        [], |r| r.get(0)).map_err(|_| "无法确认待核对费用，已保留资料库。")?;
    if unknown {
        return Err("资料库有待核对用量，不能清空。可继续查看费用或备份现有资料。".into());
    }
    Ok(())
}

fn close(db: Connection) -> Result<(), String> {
    db.close()
        .map_err(|(_, e)| format!("释放本机资料库连接失败：{e}"))
}

/// 异常撤权的非破坏性收尾。永远不删除或替换文件，不借此重新建库。
pub(crate) fn reconcile_interrupted_revocation(path: &Path) -> Result<(), String> {
    let mut db = locked_image(path)?.ok_or("原资料库不存在，不能确认撤权")?;
    ensure_idle(&db)?;
    backup::clear_restored_job_authorizations(&mut db)?;
    close(db)
}

pub(super) fn clear_after_revocation(path: &Path) -> Result<(), String> {
    clear_with_record(path, super::local_clear::arm)
}

pub(super) fn clear_with_record(
    path: &Path,
    record: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let data = path.parent().ok_or("资料库目录无效")?;
    let _file_lock = backup::lock_library_switch(data)?;
    if regular_file(&data.join(backup::PENDING_RESTORE_FILE))? {
        return Err("已有待完成的恢复，本次没有清空资料库。".into());
    }
    // 非本进程世代/已退役的重复请求不是撤权尝试，不可触及新世代的控制文件。
    super::DatabaseGeneration::capture(path)?;
    let freeze = LibrarySwitch::begin(path, false);
    let (mut gate, db) = QueueControl::revoke_for_library(path, || {
        let gate = freeze?;
        let mut db = locked_image(path)?.ok_or("原资料库不在原处，已停止清空。")?;
        ensure_idle(&db)?;
        ensure_disposable(&db)?;
        backup::clear_restored_job_authorizations(&mut db)?;
        crate::vector_index::remove_retired_index(data)?;
        Ok((gate, db))
    })?;

    // 撤权文件、行授权和回读均已完成；到这里之前的失败绝不会先删主库。
    // 切库凭证与恢复互斥一直持有到主库真正删除。只有原库消失才允许按记录继续清凭据。
    if let Err(error) = record(path).and_then(|()| gate.unlink_locked(db)) {
        return QueueControl::revoke_for_library(path, || Err(error));
    }
    gate.cleared();
    Ok(())
}

/// R4 已独占 .restore.lock 并验证待办。这里不提交退出，也不在 guard 中持 SQLite/文件锁。
#[derive(Debug)]
#[must_use]
pub(crate) struct RestartHandoff {
    _freeze: LibrarySwitch,
    _approved_exit: fs::File,
}

pub(crate) fn prepare_for_restore_restart(path: &Path) -> Result<RestartHandoff, String> {
    let freeze = LibrarySwitch::begin(path, false)?;
    // 与清空不同，运行中请求、外部占用等前置失败不能改变专用重启前的授权。
    let mut db = locked_image(path)?;
    if let Some(db) = &db {
        ensure_idle(db)?;
    }
    QueueControl::revoke_for_library(path, || {
        if let Some(mut db) = db.take() {
            backup::clear_restored_job_authorizations(&mut db)?;
            close(db)?;
        }
        Ok(())
    })?;
    let approved = super::process_owner::approved_restart(path.parent().ok_or("资料库目录无效")?)?;
    Ok(RestartHandoff {
        _freeze: freeze,
        _approved_exit: approved,
    })
}
