//! 跨进程仍只有一个恢复者。同一进程可以同时处理不同项目，网络期间不持有互斥锁。
use std::{
    collections::{HashMap, HashSet},
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

struct Library {
    _file: File,
    // None 表示自动恢复循环，Some 表示该项目的一次处理（自动或手动）。
    owners: HashSet<Option<String>>,
}
static ACTIVE: LazyLock<Mutex<HashMap<PathBuf, Library>>> = LazyLock::new(Mutex::default);

pub(super) struct Lease {
    path: PathBuf,
    owner: Option<String>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut all = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(db) = all.get_mut(&self.path) {
            db.owners.remove(&self.owner);
            if db.owners.is_empty() {
                all.remove(&self.path);
            }
        }
    }
}

pub(super) fn acquire(path: &Path, id: Option<&str>) -> Result<Option<Lease>, String> {
    let mut all = ACTIVE.lock().map_err(|_| "无法核对正在处理的收藏")?;
    let owner = id.map(str::to_owned);
    let db = match all.entry(path.to_owned()) {
        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
        std::collections::hash_map::Entry::Vacant(e) => {
            let Some(file) = lock_followups(path)? else {
                return Ok(None);
            };
            e.insert(Library {
                _file: file,
                owners: HashSet::new(),
            })
        }
    };
    Ok(db.owners.insert(owner.clone()).then(|| Lease {
        path: path.to_owned(),
        owner,
    }))
}

fn lock_followups(path: &std::path::Path) -> Result<Option<std::fs::File>, String> {
    // 进程被终止时系统立即释放锁。文件本身无状态，不能在还有使用者时删除。
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_added_extension("follow.lock"))
        .map_err(|e| format!("无法打开收藏恢复锁：{e}"))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(e) => Err(format!("无法取得收藏恢复锁：{e}")),
    }
}
