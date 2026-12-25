//! 文件意图在撤权落盘和回读之前绝不解除。切换中断后只能补做撤权，不能续做删除。
use super::*;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Weak};

const LIBRARY_INTENT: &str = "library-revocation-v1";
type SwitchLock = Mutex<()>;
static SWITCHES: LazyLock<Mutex<HashMap<PathBuf, Weak<SwitchLock>>>> =
    LazyLock::new(Mutex::default);

fn switch_lock(path: &Path) -> Result<Arc<SwitchLock>, String> {
    let mut locks = SWITCHES.lock().map_err(|_| UNKNOWN.to_owned())?;
    if let Some(live) = locks.get(path).and_then(Weak::upgrade) {
        return Ok(live);
    }
    locks.retain(|_, old| old.strong_count() != 0);
    let live = Arc::new(Mutex::new(()));
    locks.insert(path.to_owned(), Arc::downgrade(&live));
    Ok(live)
}

pub(super) fn ready_lock(path: &Path) -> Result<MutexGuard<'static, Vec<PathBuf>>, String> {
    let blocked = lock()?;
    if ensure_ready(&blocked, path).is_ok() {
        return Ok(blocked);
    }
    drop(blocked);
    // 绝不能在另一个切换尚未完成时“补做完成”。在途请求可绕开控制文件向原库结算。
    let serial = switch_lock(path)?;
    let _serial = serial.try_lock().map_err(|_| UNKNOWN.to_owned())?;
    let mut blocked = lock()?;
    if ensure_ready(&blocked, path).is_err() {
        // 在同一把切换锁下辨认当前意图；普通设置写失败、缺失或损坏均不自行重置。
        let intent = marker(path);
        if !fs::symlink_metadata(&intent).is_ok_and(|m| m.file_type().is_file() && m.len() < 128)
            || !fs::read(&intent)
                .ok()
                .and_then(|b| serde_json::from_slice::<String>(&b).ok())
                .is_some_and(|s| s == LIBRARY_INTENT)
        {
            return Err(UNKNOWN.into());
        }
        let db = path.with_file_name(crate::storage::SQLITE_DATABASE_FILE_NAME);
        crate::storage::reconcile_interrupted_revocation(&db).map_err(|_| UNKNOWN.to_owned())?;
        persist_zero(path, true)?;
        finish(path, &mut blocked)?;
    }
    Ok(blocked)
}

fn persist_zero(path: &Path, pause_after_failure: bool) -> Result<(), String> {
    let mut map = load_object(path).map_err(|_| UNKNOWN.to_owned())?;
    strict_control(&map)?;
    map.insert("onDemandDailyBudgetTokens".into(), 0_u64.into());
    map.insert("dailyBudgetTokens".into(), 0_u64.into());
    if pause_after_failure {
        // 解除故障锁不等于用户重新授权，连零额可做的付费连接测试也保持停用。
        map.insert("pauseAllPaidAi".into(), true.into());
    }
    for key in ["fullScan", "lastFullScan", "recentFullScans"] {
        map.remove(key);
    }
    write_object(path, &map).map_err(|_| UNKNOWN.to_owned())?;
    crate::backup::sync_authorization_file(path)?;
    if load_object(path)? != map {
        return Err(UNKNOWN.into());
    }
    Ok(())
}

fn finish(path: &Path, blocked: &mut Vec<PathBuf>) -> Result<(), String> {
    fs::remove_file(marker(path)).map_err(|e| format!("结束设备撤权失败：{e}"))?;
    crate::backup::sync_authorization_file(path)?;
    blocked.retain(|p| p != path);
    Ok(())
}

fn revoke<T>(
    path: &Path,
    intent: Value,
    before_release: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let serial = switch_lock(path)?;
    let _serial = serial.lock().map_err(|_| UNKNOWN.to_owned())?;
    {
        let mut blocked = lock()?;
        if !blocked.iter().any(|p| p == path) {
            blocked.push(path.to_owned());
        }
        crate::backup::write_json(&marker(path), &intent)?;
        persist_zero(path, false)?;
    }
    let result = before_release()?;
    finish(path, &mut *lock()?)?;
    Ok(result)
}

pub(crate) fn with_revoked_authorization<T>(
    path: &Path,
    before_release: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    revoke(path, Value::Bool(true), before_release)
}

impl QueueControl {
    pub(crate) fn revoke_for_library<T>(
        db: &Path,
        before_release: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let path = super::super::queue_control_path(db);
        // 只为规范名称生成可由读设置完成的意图；不从可写 JSON 接受任意数据库路径。
        let intent = if db.file_name() == Some(crate::storage::SQLITE_DATABASE_FILE_NAME.as_ref()) {
            Value::String(LIBRARY_INTENT.into())
        } else {
            Value::Bool(true)
        };
        revoke(&path, intent, before_release)
    }
}
