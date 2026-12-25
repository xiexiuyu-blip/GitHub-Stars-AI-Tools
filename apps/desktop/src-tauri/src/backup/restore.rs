//! 恢复标记只在对应数据持久化后前进。对已有主库始终通过同一个独占 SQLite 连接
//! 保存旧库并安装新内容：未占锁不动数据，也没有“关闭连接再改名”的窗口。
use super::*;
use std::io::ErrorKind;
mod completion;

#[cfg(test)]
thread_local! {
    pub(super) static FAIL_AFTER_INSTALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("检查恢复或备份文件失败：{e}")),
    }
}

// 单独的稳定锁文件：标记本身会被原子替换。退出时 OS 释放锁，不删除/重新创建锁的 inode。
pub(crate) fn lock(data: &Path) -> Result<fs::File, String> {
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(data.join(".restore.lock"))
        .map_err(|e| format!("打开恢复锁失败：{e}"))?;
    file.try_lock()
        .map_err(|e| format!("另一个恢复正在进行或无法锁定目录：{e}"))?;
    Ok(file)
}

pub(super) fn ready_path(data: &Path) -> PathBuf {
    data.join(format!("{DATABASE_FILE_NAME}.restore-ready"))
}

fn view_name(id: &str) -> Result<String, String> {
    // 此值也可能来自上次启动留下的 JSON；拼接 SQL 标识符前必须复核。
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("恢复标记中的安装编号无效".into());
    }
    Ok(format!("__fsl_restore_{id}"))
}

fn installed(conn: &Connection, view: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='view' AND name=?1)",
        [view],
        |r| r.get(0),
    )
    .map_err(|e| format!("检查恢复提交回执失败：{e}"))
}

#[cfg(windows)]
fn open_existing(path: &Path) -> Result<Connection, String> {
    use std::fmt::Write as _;
    // 随包的 SQLite win32 VFS 在 exclusive=1 时以 dwShareMode=0 打开主文件。
    // 不是先试开再关掉：该句柄覆盖快照、提交和授权清理，包括非 SQLite 的外部占用。
    let path = fs::canonicalize(path).map_err(|e| format!("定位当前资料库失败：{e}"))?;
    let name = path
        .to_str()
        .ok_or_else(|| "Windows 资料库路径无法编码为 SQLite 文件名".to_owned())?;
    let mut uri = String::from("file:");
    for byte in name.bytes() {
        // 编码本机路径本身（包括 UNC 开头、扩展前缀中的问号及百分号），不是 URI authority。
        write!(uri, "%{byte:02X}").map_err(|e| format!("编码资料库路径失败：{e}"))?;
    }
    uri.push_str("?exclusive=1");
    Connection::open_with_flags_and_vfs(
        uri,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_URI,
        "win32-longpath",
    )
    .map_err(|e| format!("无法独占打开当前资料库，请关闭占用后重试：{e}"))
}

#[cfg(not(windows))]
fn open_existing(path: &Path) -> Result<Connection, String> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| format!("打开当前资料库失败：{e}"))
}

pub(crate) fn open_locked(path: &Path) -> Result<Connection, String> {
    crate::storage::check_library_files(path)?;
    let conn = open_existing(path)?;
    let err = |e| format!("当前资料库无法独占或收齐日志，已停止恢复：{e}");
    conn.busy_timeout(std::time::Duration::ZERO).map_err(err)?;
    // 首次访问 WAL 时仍用共享索引；直接进入 EXCLUSIVE 会改用堆索引，留下旧的 -shm。
    conn.query_row("PRAGMA main.schema_version", [], |row| row.get::<_, i64>(0))
        .map_err(err)?;
    conn.execute_batch(
        "PRAGMA locking_mode=EXCLUSIVE; PRAGMA synchronous=EXTRA; PRAGMA journal_size_limit=0; BEGIN EXCLUSIVE; COMMIT;",
    )
    .map_err(err)?;
    let busy: i32 = conn
        .query_row("PRAGMA main.wal_checkpoint(TRUNCATE)", [], |r| r.get(0))
        .map_err(err)?;
    if busy != 0 {
        return Err("资料库 WAL 仍被占用，请关闭占用后重试".into());
    }
    snapshot::delete_journal(&conn)?;
    // 保留排他锁而不留下活动事务。backup_init 要求目标连接不在事务中。
    conn.execute_batch("BEGIN EXCLUSIVE; COMMIT;")
        .map_err(err)?;
    Ok(conn)
}

fn check_unlink_sidecars(db: &Path, allow_empty_journal: bool) -> Result<(), String> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let path = sidecar(db, suffix).ok_or("资料库路径无效")?;
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Ok(m) if allow_empty_journal && suffix == "-journal" && m.is_file() && m.len() == 0 => {
                ()
            }
            _ => return Err("SQLite 日志尚未收齐，已保留资料库。".into()),
        }
    }
    Ok(())
}

// 物理层与 open_existing/open_locked 配对。调用者必须持该库独占切换凭证，不能另传路径。
impl crate::storage::LibrarySwitch {
    pub(crate) fn unlink_locked(&self, db: Connection) -> Result<(), String> {
        // DELETE 模式在 EXCLUSIVE 连接中也会保留已提交的回滚日志。只让 SQLite
        // 回收自己已截为零的 journal；不碰 WAL、SHM 或不明文件。无写入的末端
        // EXCLUSIVE 事务持续到 unlink，切换日志策略期间也不释放读写排他。
        check_unlink_sidecars(self.path(), true)?;
        db.execute_batch(
            "BEGIN EXCLUSIVE; PRAGMA locking_mode=NORMAL; PRAGMA main.journal_mode=PERSIST;",
        )
        .map_err(|e| format!("保留排他锁并收尾 SQLite 日志失败：{e}"))?;
        snapshot::delete_journal(&db)?;
        // win32 VFS 的 exclusive=1 句柄不共享删除权；关闭失败不能尝试删除。
        #[cfg(windows)]
        db.close()
            .map_err(|(_, e)| format!("释放独占资料库失败：{e}"))?;
        check_unlink_sidecars(self.path(), false)?;
        fs::remove_file(self.path()).map_err(|e| format!("清空资料库失败，已保留原库：{e}"))?;
        // POSIX 可带着 SQLite 排他锁做 unlink，避免先关闭再删除的窗口。
        #[cfg(not(windows))]
        drop(db);
        Ok(())
    }
}

fn stage(data: &Path, source_path: &Path, pending: &mut PendingRestore) -> Result<(), String> {
    let scratch = atomic_io::scratch(data)?;
    let image = scratch.path().join("new.partial");
    let source = Connection::open_with_flags(source_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("打开恢复源库失败：{e}"))?;
    snapshot::image(&source, &image)?;
    drop(source);
    validate_backup_file(&image, pending.app_max_schema_version)?;

    // 在私有副本中放入本次独有的空视图。它随 SQLite 整库事务一起提交，因而即使
    // 主库提交后、JSON 前断电也能辨认已安装的库。不是迁移，不改业务表；启动前删除。
    let mut conn = Connection::open_with_flags(&image, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| format!("打开恢复副本失败：{e}"))?;
    clear_restored_job_authorizations(&mut conn)?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let id: String = tx
        .query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
        .map_err(|e| format!("生成恢复编号失败：{e}"))?;
    let view = view_name(&id)?;
    tx.execute(
        &format!("CREATE VIEW main.{view} AS SELECT 1 AS installed"),
        [],
    )
    .and_then(|_| tx.commit())
    .map_err(|e| format!("写入恢复回执失败：{e}"))?;
    conn.close()
        .map_err(|(_, e)| format!("关闭恢复副本失败：{e}"))?;

    let perms = fs::metadata(source_path)
        .map_err(|e| e.to_string())?
        .permissions();
    fs::set_permissions(&image, perms).map_err(|e| format!("设置恢复副本权限失败：{e}"))?;
    ensure_writable(&image)?;
    sync_file(&image)?;
    pending.replacement_hash = Some(file_hash(&image)?);
    atomic_io::replace(&image, &ready_path(data)).map_err(|e| format!("发布恢复副本失败：{e}"))?;
    sync_dir(data)?;
    pending.install_id = Some(id);
    pending.phase = RestorePhase::Switching;
    write_json(&data.join(PENDING_RESTORE_FILE), pending)
}

fn check_hash(path: &Path, pending: &PendingRestore) -> Result<(), String> {
    let expected = pending
        .replacement_hash
        .as_deref()
        .ok_or("恢复标记缺少校验值")?;
    if file_hash(path)? != expected {
        return Err("恢复文件校验失败，无法确认资料库状态，已停止启动".into());
    }
    Ok(())
}

fn switch(
    data: &Path,
    backups: &Path,
    pending: &mut PendingRestore,
    gate: &mut crate::storage::LibrarySwitch,
    revoke: impl FnOnce() -> Result<(), String>,
) -> Result<Connection, String> {
    let db = data.join(DATABASE_FILE_NAME);
    let ready = ready_path(data);
    let view = view_name(pending.install_id.as_deref().ok_or("缺少恢复编号")?)?;
    let live = if exists(&db)? {
        let mut live = open_locked(&db)?;
        let already_installed = installed(&live, &view)?;
        if !already_installed {
            check_hash(&ready, pending)?;
            validate_backup_file(&ready, pending.app_max_schema_version)?;
            let source = Connection::open_with_flags(&ready, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| format!("打开恢复副本失败：{e}"))?;
            if !installed(&source, &view)? {
                return Err("恢复副本中没有本次回执".into());
            }
            completion::reconcile_before_snapshot(&mut live)?;
            let pre = snapshot::publish(
                &live,
                backups,
                BackupKind::PreRestore,
                time::OffsetDateTime::now_utc(),
            )?;
            pending.pre_restore_file_name = Some(pre.file_name);
            write_json(&data.join(PENDING_RESTORE_FILE), pending)?;
            // 直到 copy_pages 提交都未释放 live 的排他锁。失败由 SQLite 回滚，不移动任何活动文件。
            revoke()?;
            gate.installing()?;
            snapshot::copy_pages(&source, &mut live)?;
        } else {
            gate.installing()?;
            revoke()?;
        }
        #[cfg(unix)]
        if exists(&ready)? {
            let perms = fs::metadata(&ready)
                .map_err(|e| e.to_string())?
                .permissions();
            fs::set_permissions(&db, perms).map_err(|e| format!("设置恢复库权限失败：{e}"))?;
        }
        live
    } else {
        if pending.pre_restore_file_name.is_some() {
            return Err("已保存快照的原库意外缺失，已停止恢复".into());
        }
        for suffix in ["-wal", "-shm", "-journal"] {
            if exists(&sidecar(&db, suffix).ok_or("资料库路径无效")?)? {
                return Err("主库缺失但仍有 SQLite 日志，已保留现场".into());
            }
        }
        check_hash(&ready, pending)?;
        validate_backup_file(&ready, pending.app_max_schema_version)?;
        // 原来没有主库，不先创建空库。若目标在此刻出现，原子发布必须失败，绝不覆盖它。
        revoke()?;
        gate.installing()?;
        atomic_io::publish_new(&ready, &db).map_err(|e| format!("发布新资料库失败：{e}"))?;
        sync_dir(data)?;
        open_locked(&db)?
    };
    if !installed(&live, &view)? {
        return Err("未能确认资料库已安装，已保留待恢复状态".into());
    }
    #[cfg(test)]
    if FAIL_AFTER_INSTALL.with(|flag| flag.replace(false)) {
        return Err("模拟 SQLite 已提交、阶段标记尚未发布".into());
    }
    pending.phase = RestorePhase::ResetPending;
    write_json(&data.join(PENDING_RESTORE_FILE), pending)?;
    Ok(live)
}

pub(super) fn apply(
    data: &Path,
    backups: &Path,
    reset: impl FnOnce() -> Result<(), String>,
) -> Result<Option<RestoreReport>, String> {
    let marker = data.join(PENDING_RESTORE_FILE);
    if !exists(&marker)? {
        return Ok(None);
    }
    let _lock = lock(data)?;
    if !exists(&marker)? {
        return Ok(None);
    }
    let mut pending: PendingRestore =
        read_json(&marker).map_err(|e| format!("待恢复标记读不出来，已停止启动：{e}"))?;
    super::pending_restart::validate_marker(&pending)?;
    if pending.phase != RestorePhase::Reporting && completion::reported(data, &pending)? {
        return Err("本次恢复已有最终结果，已拒绝重放旧待办。".into());
    }
    let db = data.join(DATABASE_FILE_NAME);
    let mut gate = crate::storage::LibrarySwitch::begin(&db, true)?;

    if matches!(
        pending.phase,
        RestorePhase::Requested | RestorePhase::Prepared
    ) {
        recover_legacy_asides(data)?;
        let source = super::pending_restart::source(backups, &pending);
        match source {
            Ok(path) => {
                pending.backup_created_at = created_at_for_named_file(&pending.file_name, &path);
                stage(data, &path, &mut pending)?;
            }
            Err(error) if pending.phase == RestorePhase::Requested => {
                pending.report_error = Some(error);
                pending.phase = RestorePhase::Reporting;
                write_json(&marker, &pending)?;
            }
            Err(error) => return Err(error),
        }
    }

    if pending.phase == RestorePhase::Switching && pending.install_id.is_none() {
        // 旧版只可能原子改名。临时库仍在表示尚未替换；不在则必须匹配旧版记录的整文件哈希。
        let legacy = restore_partial(data);
        if exists(&legacy)? {
            check_hash(&legacy, &pending)?;
            recover_legacy_asides(data)?;
            validate_backup_file(&legacy, pending.app_max_schema_version)?;
            stage(data, &legacy, &mut pending)?;
        } else {
            check_hash(&db, &pending)?;
            cleanup_asides(data)?;
            pending.phase = RestorePhase::ResetPending;
            write_json(&marker, &pending)?;
        }
    }

    let mut reset = Some(reset);
    let mut revoke = || match reset.take() {
        Some(reset) => reset().map_err(|e| format!("恢复额度授权重置失败，已停止启动：{e}")),
        None => Ok(()),
    };
    let mut live = if pending.phase == RestorePhase::Switching {
        Some(switch(data, backups, &mut pending, &mut gate, &mut revoke)?)
    } else {
        None
    };
    if pending.phase == RestorePhase::ResetPending {
        let mut installed_db = match live.take() {
            Some(conn) => conn,
            None => {
                gate.installing()?;
                open_locked(&db)?
            }
        };
        completion::installation(data, &installed_db, &pending)?;
        clear_restored_job_authorizations(&mut installed_db)?;
        if pending.install_id.is_some() {
            for tmp in [ready_path(data), restore_partial(data)] {
                match fs::remove_file(tmp) {
                    Ok(()) => (),
                    Err(e) if e.kind() == ErrorKind::NotFound => (),
                    Err(e) => return Err(format!("清理恢复副本失败：{e}")),
                }
            }
        }
        revoke()?;
        pending.phase = RestorePhase::Reporting;
        write_json(&marker, &pending)?;
        live = Some(installed_db);
    }

    let verified = if pending.report_error.is_none() {
        let installed_db = match live {
            Some(c) => c,
            None => open_locked(&db)?,
        };
        let view = completion::installation(data, &installed_db, &pending)?;
        completion::verify_image(&installed_db)?;
        Some((installed_db, view))
    } else {
        None
    };
    let report = RestoreReport {
        requested_at: Some(pending.requested_at),
        ok: pending.report_error.is_none(),
        file_name: pending.file_name,
        backup_created_at: pending.backup_created_at,
        pre_restore_file_name: pending.pre_restore_file_name,
        error: pending.report_error,
    };
    write_json(&data.join(RESTORE_RESULT_FILE), &report)?;
    // 先持久发布成功报告再删私有安装视图。中断后两者至少有一个可证明这次安装。
    if let Some((db, Some(view))) = verified {
        db.execute_batch(&format!("BEGIN; DROP VIEW main.{view}; COMMIT;"))
            .map_err(|e| format!("清理恢复回执失败：{e}"))?;
    }
    fs::remove_file(&marker).map_err(|e| format!("清除恢复标记失败：{e}"))?;
    sync_dir(data)?;
    if report.ok {
        gate.restored();
    }
    Ok(Some(report))
}
