//! 世代属于一次活动库，而不是 SQLite 路径、inode 或库内可随备份复制的请求 ID。
//! 凭证可跨线程传递。互斥量仅保护计数，不跨文件 IO 或联网；排不空直接拒绝切换。
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard},
};

const BUSY: &str = "资料库仍有任务在使用，本次未切换。请在任务结束后重试。";
const RETIRED: &str = "这次操作的资料库已清空或更换。请完全退出并重新打开应用。";
const UNKNOWN: &str = "无法确认本机资料库状态，已停止写入。";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Mode {
    #[default]
    Online,
    Switching,
    Cleared,
    Recovering,
}

#[derive(Default)]
struct Slot {
    epoch: u64,
    users: usize,
    github_epoch: u64,
    // 首次成功启动时固定；旧窗口即使仅保存了路径也不能绑定到新库。
    process_epoch: Option<u64>,
    mode: Mode,
    on_retire: Option<fn()>,
}

static REGISTRY: LazyLock<Mutex<HashMap<PathBuf, Slot>>> = LazyLock::new(Mutex::default);

fn registry() -> Result<MutexGuard<'static, HashMap<PathBuf, Slot>>, String> {
    REGISTRY.lock().map_err(|_| UNKNOWN.to_owned())
}

fn key(path: &Path) -> Result<PathBuf, String> {
    // path 的最后一段可以尚不存在；同一父目录的绝对路径和符号链接别名须共用闸门。
    let parent = path.parent().ok_or(UNKNOWN)?;
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    Ok(parent
        .canonicalize()
        .map_err(|_| UNKNOWN)?
        .join(path.file_name().ok_or(UNKNOWN)?))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DatabaseGeneration {
    path: PathBuf,
    epoch: u64,
}

impl DatabaseGeneration {
    pub(crate) fn capture(path: &Path) -> Result<Self, String> {
        let path = key(path)?;
        let mut registry = registry()?;
        let slot = registry.entry(path.clone()).or_default();
        match slot.mode {
            Mode::Online if slot.process_epoch.is_none_or(|e| e == slot.epoch) => Ok(Self {
                path,
                epoch: slot.epoch,
            }),
            Mode::Online => Err(RETIRED.into()),
            Mode::Switching => Err(BUSY.into()),
            Mode::Cleared | Mode::Recovering => Err(RETIRED.into()),
        }
    }

    pub(super) fn bind_process(path: &Path) -> Result<Self, String> {
        let path = key(path)?;
        let mut registry = registry()?;
        let slot = registry.entry(path.clone()).or_default();
        if slot.mode != Mode::Online || slot.process_epoch.is_some_and(|e| e != slot.epoch) {
            return Err(RETIRED.into());
        }
        slot.process_epoch = Some(slot.epoch);
        Ok(Self {
            path,
            epoch: slot.epoch,
        })
    }

    // 常驻维护线程在通知后重新核对世代；切库失败、旧库仍在线时继续等待。
    pub(crate) fn on_retire(&self, wake: fn()) -> Result<(), String> {
        let _usage = self.enter()?;
        let mut slots = registry()?;
        slots.get_mut(&self.path).ok_or(UNKNOWN)?.on_retire = Some(wake);
        Ok(())
    }

    // 连接代次与资料库绑定。即使同毫秒内同号重登，也不能复用上次授权。
    pub(crate) fn github_epoch(&self) -> Result<u64, String> {
        let _active = self.enter()?;
        let slots = registry()?;
        Ok(slots.get(&self.path).ok_or(UNKNOWN)?.github_epoch)
    }

    pub(super) fn advance_github_epoch(&self) -> Result<(), String> {
        let _active = self.enter()?;
        let mut slots = registry()?;
        let slot = slots.get_mut(&self.path).ok_or(UNKNOWN)?;
        slot.github_epoch = slot.github_epoch.checked_add(1).ok_or(UNKNOWN)?;
        Ok(())
    }

    pub(crate) fn enter(&self) -> Result<DatabaseUse, String> {
        let mut registry = registry()?;
        let slot = registry.get_mut(&self.path).ok_or(UNKNOWN)?;
        if slot.epoch != self.epoch || slot.mode != Mode::Online {
            return Err(RETIRED.into());
        }
        slot.users = slot.users.checked_add(1).ok_or(UNKNOWN)?;
        Ok(DatabaseUse(self.path.clone()))
    }
}

/// 活动凭证不会保留 SQLite 连接或 OS 互斥量。
#[must_use]
#[derive(Debug)]
pub(crate) struct DatabaseUse(PathBuf);

impl Drop for DatabaseUse {
    fn drop(&mut self) {
        if let Ok(mut registry) = registry() {
            if let Some(slot) = registry.get_mut(&self.0) {
                slot.users -= 1;
            }
        }
    }
}

/// 独占切换意图。默认失败回到此前世代；一旦触及发布点，中断只能走恢复流程。
#[derive(Debug)]
pub(crate) struct LibrarySwitch {
    path: PathBuf,
    after: Mode,
    retiring: bool,
}

impl LibrarySwitch {
    pub(crate) fn begin(path: &Path, resume: bool) -> Result<Self, String> {
        let path = key(path)?;
        let mut registry = registry()?;
        let slot = registry.entry(path.clone()).or_default();
        if slot.users > 0 || slot.mode == Mode::Switching {
            return Err(BUSY.into());
        }
        if slot.process_epoch.is_some_and(|e| e != slot.epoch)
            || slot.mode == Mode::Cleared
            || (slot.mode == Mode::Recovering && !resume)
        {
            return Err(RETIRED.into());
        }
        let after = slot.mode;
        slot.mode = Mode::Switching;
        Ok(Self {
            path,
            after,
            retiring: false,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn installing(&mut self) -> Result<(), String> {
        let mut registry = registry()?;
        let slot = registry.get_mut(&self.path).ok_or(UNKNOWN)?;
        slot.epoch = slot.epoch.checked_add(1).ok_or(UNKNOWN)?;
        self.retiring = true;
        self.after = Mode::Recovering;
        Ok(())
    }

    pub(crate) fn restored(&mut self) {
        self.after = Mode::Online;
    }

    pub(super) fn cleared(&mut self) {
        self.retiring = true;
        self.after = Mode::Cleared;
    }
}

impl Drop for LibrarySwitch {
    fn drop(&mut self) {
        if let Ok(mut registry) = registry() {
            if let Some(slot) = registry.get_mut(&self.path) {
                slot.mode = self.after;
                if self.retiring {
                    let notify = slot.on_retire.take();
                    drop(registry);
                    if let Some(wake) = notify {
                        wake();
                    }
                }
            }
        }
    }
}
