//! 一个活动宿主独占资料目录。所有命令只能沿用启动时激活的世代，不能由路径续租。
//! 不保存 PID/凭据，不删锁文件；正常退出或崩溃均由 OS 释放独占锁。
use super::DatabaseGeneration;
use std::{
    fs::{self, File, TryLockError},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, Instant},
};

const OWNER: &str = ".library-owner.lock";
const HANDOFF: &str = ".library-handoff.lock";
const BUSY: &str = "另一个应用实例仍持有本机资料库，本次未接管。请完全退出原实例后再试。";
const INACTIVE: &str = "本机资料库尚未通过启动检查，已拒绝打开。";

pub(super) struct ProcessLibrary {
    pub(super) database_path: PathBuf,
    _owner: File,
    generation: OnceLock<DatabaseGeneration>,
}

fn open_lock(path: &Path, create: bool) -> Result<File, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_file() => (),
        Err(e) if create && e.kind() == ErrorKind::NotFound => (),
        _ => return Err("本机资料库交接锁不可用。".into()),
    }
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(create)
        .truncate(false)
        .open(path)
        .map_err(|e| format!("打开本机资料库交接锁失败：{e}"))
}

pub(super) fn approved_restart(data: &Path) -> Result<File, String> {
    let f = open_lock(&data.join(HANDOFF), true)?;
    f.try_lock().map_err(|_| BUSY.to_owned())?;
    Ok(f)
}

fn restart_in_progress(data: &Path) -> bool {
    // 文件存在不代表批准：只有已完成撤权并正准备退出的宿主持有这把锁。
    open_lock(&data.join(HANDOFF), false)
        .is_ok_and(|f| matches!(f.try_lock(), Err(TryLockError::WouldBlock)))
}

impl ProcessLibrary {
    pub(super) fn claim(db: &Path) -> Result<Self, String> {
        let data = db.parent().ok_or(INACTIVE)?;
        let owner = open_lock(&data.join(OWNER), true)?;
        let start = Instant::now();
        loop {
            match owner.try_lock() {
                Ok(()) => break,
                // Tauri 创建新进程与老进程真正退出可能有短暂交叠。只在已批准交接时等，
                // 超时或交接取消即拒绝；绝不强占。这段等待没有持 SQLite / 恢复锁。
                Err(TryLockError::WouldBlock)
                    if start.elapsed() < Duration::from_secs(5) && restart_in_progress(data) =>
                {
                    std::thread::sleep(Duration::from_millis(20))
                }
                Err(TryLockError::WouldBlock) => {
                    // 旧进程可能恰好已在检查交接锁时退出；最后仍须真的取得 OS 锁。
                    owner.try_lock().map_err(|_| BUSY.to_owned())?;
                    break;
                }
                Err(TryLockError::Error(e)) => return Err(format!("独占本机资料库失败：{e}")),
            }
        }
        Ok(Self {
            database_path: db.to_owned(),
            _owner: owner,
            generation: OnceLock::new(),
        })
    }

    pub(super) fn activate(
        &self,
        bootstrap: impl FnOnce(&DatabaseGeneration) -> Result<(), String>,
    ) -> Result<(), String> {
        if let Some(initial) = self.generation.get() {
            return initial.enter().map(drop);
        }
        let pending = self
            .database_path
            .with_file_name(crate::backup::PENDING_RESTORE_FILE);
        match fs::symlink_metadata(pending) {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            _ => return Err(INACTIVE.into()),
        }
        let generation = DatabaseGeneration::bind_process(&self.database_path)?;
        let _use = generation.enter()?;
        bootstrap(&generation)?;
        self.generation
            .set(generation)
            .map_err(|_| INACTIVE.to_owned())
    }

    pub(super) fn generation(&self) -> Result<&DatabaseGeneration, String> {
        self.generation.get().ok_or_else(|| INACTIVE.to_owned())
    }
}

#[cfg(test)]
mod tests;
