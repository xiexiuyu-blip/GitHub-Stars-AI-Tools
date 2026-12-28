//! 钥匙串仍用原账号。只有用户明确保存新密钥时才写入带端点的记录。
use super::{ai, StoredApiCredential};
use serde::Deserialize;
use serde_json::Value;
use std::{path::Path, sync::OnceLock};

const BOUND: &str = "fsl-ai-v1:";
const LEGACY: &str = "legacyAiEndpointFingerprint";
static ORIGINAL: OnceLock<Option<String>> = OnceLock::new();

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Address {
    provider: String,
    base_url: Option<String>,
}

pub(super) fn parse(raw: &str) -> Result<ai::AiRequestConfig, String> {
    let address: Address = if raw.trim().starts_with('{') {
        serde_json::from_str(raw).map_err(|_| "无法确认密钥使用的服务地址。")?
    } else {
        Address {
            provider: raw.trim().to_owned(),
            base_url: None,
        }
    };
    Ok(ai::AiRequestConfig {
        provider: address.provider,
        base_url: address.base_url,
        api_key: String::new(),
        model: String::new(),
    })
}

pub(crate) fn serialize(config: &ai::AiRequestConfig, key: &str) -> Result<String, String> {
    let scope = ai::credential_scope(config).ok_or("请先填写有效的服务地址。")?;
    if key.trim().is_empty() {
        return Err("请先填写密钥。".into());
    }
    let record = StoredApiCredential {
        scope,
        api_key: key.trim().to_owned(),
    };
    serde_json::to_string(&record)
        .map(|json| format!("{BOUND}{json}"))
        .map_err(|_| "密钥保存失败。".to_owned())
}

pub(crate) fn resolve(raw: &str, scope: &str, legacy: Option<&str>) -> Option<String> {
    if let Some(encoded) = raw.strip_prefix(BOUND) {
        return super::api_key_from_serialized(encoded, scope);
    }
    (Some(scope) == legacy && !raw.trim().is_empty()).then(|| raw.trim().to_owned())
}

fn original_scope(settings: &Value) -> Option<String> {
    if let Some(value) = settings.get(LEGACY) {
        return value.as_str().map(str::to_owned);
    }
    let config = super::super::ai_config::ai_request_config_from_settings_value(settings)?;
    ai::credential_scope(&config)
}

// 旧版记录不带地址。只从首次覆盖前的磁盘设置取一次，绝不接收界面回传的指纹。
// 只有确实缺文件才能记为空。暂时无法读取时保留未初始化状态，下一次再核实。
pub(in crate::commands) fn observe_settings(path: &Path) {
    if ORIGINAL.get().is_none() {
        if let Ok(settings) = crate::local_api::control_file::read_optional(path) {
            observe_snapshot(settings.as_ref());
        }
    }
}

pub(in crate::commands) fn observe_snapshot(settings: Option<&Value>) {
    ORIGINAL.get_or_init(|| settings.and_then(original_scope));
}

pub(super) fn legacy_scope() -> Option<&'static str> {
    ORIGINAL.get().and_then(|scope| scope.as_deref())
}

pub(in crate::commands) fn pin_legacy_address(settings: &mut Value, previous: &Value) {
    if let Some(map) = settings.as_object_mut() {
        map.insert(LEGACY.to_owned(), Value::from(original_scope(previous)));
    }
}

#[cfg(test)]
mod tests;
