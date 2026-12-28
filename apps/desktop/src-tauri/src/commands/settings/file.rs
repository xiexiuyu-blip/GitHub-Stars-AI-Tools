//! 设置和本地接口复用私有文件写入。锁跨越读取、合并、同目录临时文件刷盘和替换。
use crate::local_api::control_file;
use serde_json::Value;
use std::path::Path;

const NOT_SAVED: &str = "设置未保存，仍使用之前的配置。";

fn merge(stored: &mut Value, patch: Value) {
    match (stored, patch) {
        (Value::Object(target), Value::Object(fields)) => {
            for (key, value) in fields {
                merge(target.entry(key).or_insert(Value::Null), value);
            }
        }
        (target, value) => *target = value,
    }
}

pub(super) fn load(path: &Path) -> Result<Option<Value>, String> {
    control_file::read_optional(path).map_err(|_| "应用设置读取失败，请检查文件和目录权限。".into())
}

pub(super) fn save(path: &Path, patch: Value) -> Result<(), String> {
    if !patch.is_object() {
        return Err(NOT_SAVED.into());
    }
    let _guard = control_file::lock(path).map_err(|_| NOT_SAVED)?;
    let previous = control_file::read(path).map_err(|_| NOT_SAVED)?;
    let mut settings = previous.clone();
    merge(&mut settings, patch);
    let mut settings = super::sanitize_app_settings_value(settings);
    super::super::credentials::pin_legacy_address(&mut settings, &previous);
    control_file::write(path, &settings).map_err(|_| NOT_SAVED)?;
    if previous.get("embedding") != settings.get("embedding") {
        super::super::embedding_maintenance::settings_changed();
    }
    Ok(())
}

pub(super) fn remove(path: &Path) -> Result<(), String> {
    let _guard = control_file::lock(path).map_err(|_| NOT_SAVED)?;
    match std::fs::remove_file(path) {
        Ok(()) => super::super::embedding_maintenance::settings_changed(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Err("应用设置清理失败，请检查目录写入权限。".into()),
    }
    Ok(())
}
