use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) const NO_PENDING: &str = "没有等待恢复的备份。";
const UNKNOWN: &str = "无法确认恢复状态，请先检查备份。";

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RestoreState {
    None,
    Pending,
    Unknown,
    Completed,
    Failed,
}

pub(super) fn source(backups: &Path, pending: &PendingRestore) -> Result<PathBuf, String> {
    let path = source_path(backups, &pending.file_name)?;
    let latest: u32 = crate::db::migrations::latest_migration()
        .version
        .parse()
        .map_err(|_| UNKNOWN.to_owned())?;
    validate_backup_file(&path, latest.min(pending.app_max_schema_version))?;
    if let Some(expected) = &pending.source_hash {
        if &file_hash(&path)? != expected {
            return Err("这份备份在安排恢复后已改变，请先检查备份。".into());
        }
    }
    Ok(path)
}

pub(super) fn source_path(backups: &Path, name: &str) -> Result<PathBuf, String> {
    let path = located_backup(backups, name)?;
    if !fs::symlink_metadata(backups).is_ok_and(|m| m.file_type().is_dir())
        || !fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file())
    {
        return Err("找不到这份备份".into());
    }
    Ok(path)
}

pub(super) fn validate_marker(pending: &PendingRestore) -> Result<(), String> {
    use time::format_description::well_known::Rfc3339;

    if time::OffsetDateTime::parse(&pending.requested_at, &Rfc3339).is_err()
        || reject_untrusted_file_name(&pending.file_name).is_err()
        || (pending.phase != RestorePhase::Reporting && pending.report_error.is_some())
        || (pending.phase == RestorePhase::Requested
            && (pending.install_id.is_some()
                || pending.replacement_hash.is_some()
                || pending.pre_restore_file_name.is_some()
                || pending.backup_created_at.is_some()))
    {
        return Err(UNKNOWN.into());
    }
    Ok(())
}

fn waiting(data: &Path) -> Result<Option<PendingRestore>, String> {
    let marker = data.join(PENDING_RESTORE_FILE);
    if !restore::exists(&marker)? {
        return Ok(None);
    }
    let pending: PendingRestore = read_json(&marker)?;
    validate_marker(&pending)?;
    if pending.phase != RestorePhase::Requested || already_reported(data, &pending)? {
        return Err(UNKNOWN.into());
    }
    source_path(&data.join("backups"), &pending.file_name)?;
    Ok(Some(pending))
}

pub(super) fn already_reported(data: &Path, pending: &PendingRestore) -> Result<bool, String> {
    Ok(stored_report(data)?.is_some_and(|r| {
        r.file_name == pending.file_name && r.requested_at.as_ref() == Some(&pending.requested_at)
    }))
}

fn stored_report(data: &Path) -> Result<Option<RestoreReport>, String> {
    let path = data.join(RESTORE_RESULT_FILE);
    if restore::exists(&path)? {
        read_json(&path).map(Some)
    } else {
        Ok(None)
    }
}

pub(super) fn status(data: &Path) -> (RestoreState, Option<RestoreReport>) {
    match waiting(data) {
        Ok(Some(_)) => (RestoreState::Pending, None),
        Ok(None) => match stored_report(data) {
            Ok(Some(report)) if !report.ok => (RestoreState::Failed, Some(report)),
            Ok(report) => (RestoreState::None, report),
            Err(_) => (RestoreState::Unknown, None),
        },
        Err(_) => (RestoreState::Unknown, None),
    }
}

impl BackupStatus {
    pub(crate) fn for_launch(mut self, applied: Option<&RestoreReport>) -> Self {
        if self.restore_state == RestoreState::None {
            if let Some(applied) = applied {
                self.restore_state = if self.last_restore.as_ref() != Some(applied) {
                    RestoreState::Unknown
                } else if applied.ok {
                    RestoreState::Completed
                } else {
                    RestoreState::Failed
                };
            }
        }
        self
    }
}

#[derive(Default)]
pub(crate) struct RestartGate(AtomicBool);

impl RestartGate {
    pub(crate) fn request(
        &self,
        label: &str,
        data: &Path,
        prepare: impl FnOnce() -> Result<(), String>,
        submit: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        if label != "main" {
            return Err("只有主窗口可以为待恢复备份申请重启。".into());
        }
        if self
            .0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err("正在准备重启，请勿重复操作。".into());
        }
        let result = (|| {
            let lock = restore::lock(data)?;
            let pending = waiting(data)?.ok_or_else(|| NO_PENDING.to_string())?;
            source(&data.join("backups"), &pending).map_err(|_| UNKNOWN.to_owned())?;
            prepare()?;
            drop(lock);
            submit()
        })();
        if result.is_err() {
            self.0.store(false, Ordering::Release);
        }
        result
    }
}

#[cfg(test)]
mod tests;
