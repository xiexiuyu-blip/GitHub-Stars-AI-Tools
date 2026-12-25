//! 进程独占资料目录。清库前只登记意图，原库仍在时绝不续删。
//! 库退役后才逐项清理系统凭据和设置。磁盘只记录下一步，不保存任何凭据。
use super::{check_library_files, LibrarySwitch};
use crate::backup;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::Path,
    sync::{RwLock, TryLockError},
};

const FILE: &str = ".local-clear-v1.json";
const BUSY: &str = "正在处理本机数据或保存密钥，请稍后再试。";
const UNKNOWN: &str = "无法确认本机清空进度，已停止操作。请完全退出后重新打开。";

// 已发布的凭据命令没有 AppHandle。它们和唯一进程持有者使用同一个短时切换闸门。
pub(crate) static PROCESS: Coordinator = Coordinator::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Step {
    OpenAi,
    Compatible,
    Anthropic,
    Embedding,
    Settings,
    Github,
    Finish,
}

use Step::*;
const STEPS: &[(Step, &str)] = &[
    (OpenAi, "OpenAI 密钥"),
    (Compatible, "OpenAI 兼容服务密钥"),
    (Anthropic, "Anthropic 密钥"),
    (Embedding, "检索服务密钥"),
    (Settings, "本机设置"),
    (Github, "GitHub 令牌"),
    (Finish, "清空进度记录"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Ready,
    Running,
    Pending(Step),
    Complete,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub(crate) enum Status {
    Ready,
    Running,
    Pending {
        completed: Vec<&'static str>,
        remaining: Vec<&'static str>,
    },
    Complete,
    Unknown,
}

pub(crate) struct Coordinator(RwLock<Phase>);

fn save(db: &Path, step: Step) -> Result<(), String> {
    backup::write_json(&db.with_file_name(FILE), &step)
        .map_err(|_| "无法保存清空进度，请检查本机文件夹的写入权限。".to_owned())
}

pub(super) fn arm(db: &Path) -> Result<(), String> {
    save(db, OpenAi)
}

fn can_continue(db: &Path) -> Result<(), String> {
    if check_library_files(db)?
        || db
            .with_file_name(backup::PENDING_RESTORE_FILE)
            .try_exists()
            .map_err(|_| UNKNOWN)?
    {
        return Err(UNKNOWN.into());
    }
    Ok(())
}

impl Coordinator {
    const fn new() -> Self {
        Self(RwLock::new(Phase::Ready))
    }

    pub(crate) fn status(&self) -> Status {
        let phase = match self.0.try_read() {
            Ok(phase) => *phase,
            Err(TryLockError::WouldBlock) => return Status::Running,
            Err(TryLockError::Poisoned(_)) => return Status::Unknown,
        };
        match phase {
            Phase::Ready => Status::Ready,
            Phase::Running => Status::Running,
            Phase::Complete => Status::Complete,
            Phase::Pending(step) => {
                let Some(at) = STEPS.iter().position(|s| s.0 == step) else {
                    return Status::Unknown;
                };
                let (done, left) = STEPS.split_at(at);
                Status::Pending {
                    completed: done.iter().map(|s| s.1).collect(),
                    remaining: left.iter().map(|s| s.1).collect(),
                }
            }
        }
    }

    pub(crate) fn with_credentials<T>(
        &self,
        f: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let phase = self.0.try_read().map_err(|_| BUSY)?;
        if *phase != Phase::Ready {
            return Err("已停止使用原资料库，请完成清空后完全退出并重新打开应用。".into());
        }
        f()
    }

    /// claim_process 后、恢复及建库前调用。上次已清库但中途退出时只显示剩余步骤，等待用户重试。
    pub(crate) fn resume(&self, db: &Path) -> Result<bool, String> {
        let marker = db.with_file_name(FILE);
        match fs::symlink_metadata(&marker) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Ok(m) if m.file_type().is_file() && m.len() < 128 => (),
            _ => return Err(UNKNOWN.into()),
        }
        let _lock = backup::lock_library_switch(db.parent().ok_or(UNKNOWN)?)?;
        let next: Step = backup::read_json(&marker).map_err(|_| UNKNOWN)?;
        if check_library_files(db)? && next == OpenAi {
            // 发布意图后、unlink 前退出。放弃清空，保留已完成的撤权。
            fs::remove_file(marker).map_err(|_| UNKNOWN)?;
            return Ok(false);
        }
        can_continue(db)?;
        let mut gate = LibrarySwitch::begin(db, false)?;
        gate.cleared();
        *self.0.write().map_err(|_| UNKNOWN)? = Phase::Pending(next);
        Ok(true)
    }

    pub(crate) fn begin(
        &self,
        clear_database: impl FnOnce() -> Result<(), String>,
    ) -> Result<Step, String> {
        let mut phase = self.0.try_write().map_err(|_| BUSY)?;
        let next = match *phase {
            Phase::Ready => {
                clear_database()?;
                OpenAi
            }
            Phase::Pending(next) => next,
            Phase::Running => return Err(BUSY.into()),
            Phase::Complete => return Err("本机数据已清空，请完全退出后重新打开应用。".into()),
        };
        *phase = Phase::Running;
        Ok(next)
    }

    // 在后台处理系统授权弹窗，不持有 SQLite 连接、切库锁或进度锁。
    pub(crate) fn finish(
        &self,
        db: &Path,
        mut next: Step,
        mut clear: impl FnMut(Step) -> Result<(), String>,
    ) {
        let result = (|| -> Result<(), String> {
            let start = STEPS.iter().position(|s| s.0 == next).ok_or(UNKNOWN)?;
            for &(step, _) in &STEPS[start..] {
                next = step;
                can_continue(db)?;
                save(db, step)?;
                if step == Finish {
                    fs::remove_file(db.with_file_name(FILE)).map_err(|_| UNKNOWN)?;
                    backup::sync_dir(db.parent().ok_or(UNKNOWN)?)?;
                } else {
                    clear(step)?;
                }
            }
            Ok(())
        })();
        if let Ok(mut phase) = self.0.write() {
            *phase = if result.is_ok() {
                Phase::Complete
            } else {
                Phase::Pending(next)
            };
        }
    }
}

#[cfg(test)]
mod tests;
