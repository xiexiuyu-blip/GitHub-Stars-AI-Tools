//! 切换前保全的是已核对的原库；只在核实实际装入的主库后发布本次成功结果。
use super::*;

pub(super) fn reconcile_before_snapshot(c: &mut Connection) -> Result<(), String> {
    let version: Option<String> = c
        .query_row("SELECT max(version) FROM schema_migrations", [], |r| {
            r.get(0)
        })
        .map_err(|e| format!("无法核实原库迁移版本，已保留资料库：{e}"))?;
    if matches!(version.as_deref(), Some("044" | "045" | "046")) {
        // 已持 live 的 SQLite 独占锁。不按路径重新连接、不启动 worker、不重试网络。
        crate::spend_guard::ledger::recover_in_connection(c)?;
        let tx = c.transaction().map_err(|e| e.to_string())?;
        crate::spend_settlement::recover(&tx).map_err(|e| format!("核对原库整理回执失败：{e}"))?;
        tx.commit()
            .map_err(|e| format!("保存原库整理回执失败：{e}"))?;
    }
    Ok(())
}

pub(super) fn reported(data: &Path, pending: &PendingRestore) -> Result<bool, String> {
    // 目录不是既有回执。沿用原协议：结果目标被目录占用会在原子发布时失败并保留 Reporting。
    if fs::symlink_metadata(data.join(RESTORE_RESULT_FILE)).is_ok_and(|m| m.file_type().is_dir()) {
        return Ok(false);
    }
    super::super::pending_restart::already_reported(data, pending)
}

// 成功报告已落盘、安装视图已删而待办仍在时，只认同一次请求的完整成功结果。
// 一次读取同时核对身份与结果，不能拼接两次读取或把旧格式的无时间回执当成本次结果。
fn published_success(data: &Path, pending: &PendingRestore) -> Result<bool, String> {
    let path = data.join(RESTORE_RESULT_FILE);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Ok(m) if m.is_dir() => return Ok(false), // 发布受阻，由原发布流程保留待办重试
        Ok(m) if m.is_file() => (),
        _ => return Err("无法核实已发布的恢复结果，已保留待办。".into()),
    }
    let report: RestoreReport = read_json(&path)?;
    if report.requested_at.as_ref() != Some(&pending.requested_at)
        || report.file_name != pending.file_name
    {
        return Ok(false);
    }
    if pending.phase != RestorePhase::Reporting
        || !report.ok
        || report.error.is_some()
        || report.pre_restore_file_name != pending.pre_restore_file_name
        || report.backup_created_at != pending.backup_created_at
    {
        return Err("已有恢复结果与本次成功收尾不符，已保留原报告和待办。".into());
    }
    Ok(true)
}

// 旧改名协议记的是原文件的 SHA-256，不是重新导出的逻辑快照。open_locked 已收齐 WAL。
// 不按路径另开文件：Windows 独占句柄不共享读取，POSIX 关闭第二个描述符可能释放进程的记录锁。
fn locked_main_hash(c: &Connection) -> Result<String, String> {
    use rusqlite::ffi;
    let error = "无法读取已锁定的主库以核对旧恢复校验值。";
    let mut file: *mut ffi::sqlite3_file = std::ptr::null_mut();
    // SAFETY: FILE_POINTER 把 main 的借用 sqlite3_file* 写入指针槽；c 在整个读取中持有它。
    // 不缓存或关闭该指针。xRead 只写入本地切片指定的长度，偏移不超过 xFileSize 的结果。
    let mut digest = Sha256::new();
    unsafe {
        if ffi::sqlite3_file_control(
            c.handle(),
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_FILE_POINTER,
            std::ptr::addr_of_mut!(file).cast(),
        ) != ffi::SQLITE_OK
        {
            return Err(error.into());
        }
        let io = file
            .as_ref()
            .and_then(|f| f.pMethods.as_ref())
            .ok_or(error)?;
        let size = io.xFileSize.ok_or(error)?;
        let read = io.xRead.ok_or(error)?;
        let mut end = 0;
        if size(file, &mut end) != ffi::SQLITE_OK || end <= 0 {
            return Err(error.into());
        }
        let mut offset = 0;
        let mut chunk = [0u8; 65536];
        while offset < end {
            let n = (end - offset).min(chunk.len() as i64) as usize;
            if read(file, chunk.as_mut_ptr().cast(), n as i32, offset) != ffi::SQLITE_OK {
                return Err(error.into());
            }
            digest.update(&chunk[..n]);
            offset += n as i64;
        }
    }
    Ok(format!("{:x}", digest.finalize()))
}

pub(super) fn installation(
    data: &Path,
    c: &Connection,
    pending: &PendingRestore,
) -> Result<Option<String>, String> {
    let expected = pending
        .replacement_hash
        .as_deref()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("待恢复记录缺少本次安装凭据，不能确认成功。")?;
    let unverified = "实际资料库没有本次安装凭据，已保留恢复记录。";
    let view = match &pending.install_id {
        Some(id) => view_name(id)?,
        None if pending.source_hash.is_none()
            && !exists(&ready_path(data))?
            && !exists(&restore_partial(data))? =>
        {
            // 原子改名旧标记没有 installId。用请求身份与文件摘要给核验后的库命名，不复用其他批次的视图。
            let key = serde_json::to_vec(&(&pending.requested_at, &pending.file_name, expected))
                .map_err(|e| e.to_string())?;
            format!("__fsl_restore_legacy_{:x}", Sha256::digest(key))
        }
        None => return Err(unverified.into()),
    };

    let published = published_success(data, pending)?;
    if installed(c, &view)? {
        return Ok(Some(view));
    }
    if published {
        return Ok(None);
    }
    // 复制协议的摘要属于带安装视图的暂存文件。视图、绑定报告都不在时，不能把
    // 只有文件名的旧报告、或暂存文件消失推断为安装完成，更不能重装覆盖后写。
    if pending.install_id.is_some() || !locked_main_hash(c)?.eq_ignore_ascii_case(expected) {
        return Err(unverified.into());
    }
    // 行授权清理或发布失败后的用户写入都会改变整库哈希。核验通过就把凭据
    // 留在同一主库，直至成功报告落盘，不在重试时要求恢复旧字节。
    verify_image(c)?;
    let tx = c.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute(
        &format!("CREATE VIEW main.{view} AS SELECT 1 AS installed"),
        [],
    )
    .and_then(|_| tx.commit())
    .map_err(|e| format!("保存旧库安装凭据失败：{e}"))?;
    Ok(Some(view))
}

pub(super) fn verify_image(c: &Connection) -> Result<(), String> {
    let integrity: String = c
        .query_row("PRAGMA main.integrity_check", [], |r| r.get(0))
        .map_err(|e| format!("核验已恢复资料库完整性失败：{e}"))?;
    if integrity != "ok" {
        return Err("已恢复资料库未通过完整性核验。".into());
    }
    let invalid_fk: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("核验已恢复资料库外键失败：{e}"))?;
    if invalid_fk {
        return Err("已恢复资料库未通过外键核验。".into());
    }
    Ok(())
}
