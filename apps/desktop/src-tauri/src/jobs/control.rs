//! 唯一设备控制锁。先控制锁、再 SQLite；闭包只用于短事务，不在锁内联网。
use super::{control_from_map, load_object, write_object, QueueControl, MAX_DAILY_BUDGET};
use serde_json::{Map, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

pub(crate) use crate::spend_guard::policy::GLOBAL as ALL_PAUSED;
use crate::spend_guard::policy::UNCERTAIN as UNKNOWN;

/// 仅在持久撤权失败时保留路径。即便文件系统完全不可写，本进程也不再花费。
static CONTROL: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static SWITCH: Mutex<()> = Mutex::new(());

fn lock() -> Result<MutexGuard<'static, Vec<PathBuf>>, String> {
    CONTROL.lock().map_err(|_| UNKNOWN.to_owned())
}

fn marker(path: &Path) -> PathBuf {
    path.with_extension("revoking")
}

fn ensure_ready(blocked: &[PathBuf], path: &Path) -> Result<(), String> {
    if blocked.iter().any(|p| p == path) {
        return Err(UNKNOWN.into());
    }
    match fs::symlink_metadata(marker(path)) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(UNKNOWN.into()),
    }
}

const MIN_ON_DEMAND: u64 = 20_000;

fn valid_budget(value: u64) -> bool {
    value == 0 || (MIN_ON_DEMAND..=MAX_DAILY_BUDGET).contains(&value)
}

// 首轮试验曾允许这一段。保留原数供设置页重新确认，不能据此授权新请求。
fn readable_budget(value: u64) -> bool {
    valid_budget(value) || (4_000..MIN_ON_DEMAND).contains(&value)
}

impl QueueControl {
    pub(crate) fn confirmed_on_demand_budget(&self) -> u64 {
        if valid_budget(self.on_demand_daily_budget_tokens) {
            self.on_demand_daily_budget_tokens
        } else {
            0
        }
    }
}

fn strict_control(map: &Map<String, Value>) -> Result<QueueControl, String> {
    for key in ["pauseAllPaidAi", "paused"] {
        if map.get(key).is_some_and(|v| !v.is_boolean()) {
            return Err(UNKNOWN.into());
        }
    }
    if map
        .get("onDemandDailyBudgetTokens")
        .is_some_and(|v| !v.as_u64().is_some_and(readable_budget))
        || map
            .get("dailyBudgetTokens")
            .is_some_and(|v| !v.as_u64().is_some_and(|n| n <= MAX_DAILY_BUDGET))
    {
        return Err(UNKNOWN.into());
    }
    let control = control_from_map(map);
    if map.get("fullScan").is_some_and(|v| !v.is_null())
        && !control.full_scan.as_ref().is_some_and(|s| {
            s.total >= 0
                && super::parse_db_time(&s.started_at).is_ok()
                && super::parse_db_time(&s.until).is_ok()
        })
    {
        return Err(UNKNOWN.into());
    }
    Ok(control)
}

/// 只读，返回含暂停状态的严格快照；具体用途自行判断哪一类暂停适用。
pub fn with_paid_control<T>(
    path: &Path,
    f: impl FnOnce(&QueueControl) -> Result<T, String>,
) -> Result<T, String> {
    let blocked = lock()?;
    ensure_ready(&blocked, path)?;
    let map = load_object(path).map_err(|_| UNKNOWN.to_owned())?;
    f(&strict_control(&map)?)
}

pub(super) fn with_control_file<T>(
    path: &Path,
    f: impl FnOnce(&mut Map<String, Value>) -> Result<T, String>,
) -> Result<T, String> {
    update_locked(path, f, write_object)
}

fn update_locked<T>(
    path: &Path,
    f: impl FnOnce(&mut Map<String, Value>) -> Result<T, String>,
    write: impl FnOnce(&Path, &Map<String, Value>) -> Result<(), String>,
) -> Result<T, String> {
    let mut blocked = lock()?;
    ensure_ready(&blocked, path)?;
    let mut map = load_object(path)?;
    let result = f(&mut map)?;
    strict_control(&map)?;
    if write(path, &map).is_err() {
        blocked.push(path.to_owned());
        // 即使介质连意图文件也写不入，本进程仍保留停付锁，不能报告设置成功。
        let _ = crate::backup::write_json(&marker(path), &true);
        return Err(UNKNOWN.into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_pause_write_fuses_the_old_readable_grant() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("control.json");
        set_on_demand_budget(&p, 50000).unwrap();
        let before = fs::read(&p).unwrap();
        assert_eq!(
            update_locked(
                &p,
                |m| {
                    m.insert("pauseAllPaidAi".into(), true.into());
                    Ok(())
                },
                |_, _| Err("test".into())
            )
            .unwrap_err(),
            UNKNOWN
        );
        assert_eq!(fs::read(&p).unwrap(), before);
        assert_eq!(with_paid_control(&p, |_| Ok(())).unwrap_err(), UNKNOWN);
        with_revoked_authorization(&p, || Ok(())).unwrap();
        assert_eq!(
            with_paid_control(&p, |c| Ok(c.on_demand_daily_budget_tokens)).unwrap(),
            0
        );
    }
}

pub fn set_on_demand_budget(path: &Path, tokens: u64) -> Result<(), String> {
    if !valid_budget(tokens) {
        return Err("按需 AI 额度必须为 0 或 20,000 到 2,000,000 之间的整数。".into());
    }
    with_control_file(path, |map| {
        map.insert("onDemandDailyBudgetTokens".into(), tokens.into());
        Ok(())
    })
}

pub fn set_all_paid_paused(path: &Path, paused: bool) -> Result<(), String> {
    with_control_file(path, |map| {
        map.insert("pauseAllPaidAi".into(), paused.into());
        Ok(())
    })
}

/// 任一步失败：不移除撤权意图，只有显式重试撤权才能解锁。保留其它设置及既有暂停。
pub(crate) fn with_revoked_authorization<T>(
    path: &Path,
    switch: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _serial = SWITCH.lock().map_err(|_| UNKNOWN.to_owned())?;
    let intent = marker(path);
    {
        let mut blocked = lock()?;
        if !blocked.iter().any(|p| p == path) {
            blocked.push(path.to_path_buf());
        }
        crate::backup::write_json(&intent, &true)?;
        let mut map = load_object(path)?;
        map.insert("onDemandDailyBudgetTokens".into(), 0u64.into());
        map.insert("dailyBudgetTokens".into(), 0u64.into());
        for key in ["fullScan", "lastFullScan", "recentFullScans"] {
            map.remove(key);
        }
        strict_control(&map)?;
        write_object(path, &map)?;
    }
    let result = switch()?;
    let mut blocked = lock()?;
    fs::remove_file(intent).map_err(|e| format!("结束设备撤权失败：{e}"))?;
    crate::backup::sync_authorization_file(path)?;
    blocked.retain(|p| p != path);
    Ok(result)
}

#[cfg(test)]
mod budget_rework_tests;
