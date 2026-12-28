use crate::{ai, auth};
mod ai_target;
use crate::commands::accounts::run_keychain_blocking;
use crate::storage::local_clear::{Step, PROCESS};
pub(super) use ai_target::{observe_settings, observe_snapshot, pin_legacy_address};
#[cfg(test)]
pub(crate) use ai_target::{resolve, serialize};
use serde::{Deserialize, Serialize};

async fn with_store<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    run_keychain_blocking(move || PROCESS.with_credentials(job)).await
}

pub(super) fn clear_slot(step: Step) -> Result<(), String> {
    let account = match step {
        Step::OpenAi => ai_api_key_account("openai")?,
        Step::Compatible => ai_api_key_account(OPENAI_COMPATIBLE)?,
        Step::Anthropic => ai_api_key_account("anthropic")?,
        Step::Embedding => embedding_keychain_account(),
        _ => return Err("无法确认要清除的密钥。".into()),
    };
    auth::delete_secure_password(auth::credential_service(), &account)
}

const DEFAULT_OPENAI_EMBEDDING_BASE_URL: &str = "https://api.openai.com/v1";

const OPENAI_COMPATIBLE: &str = "openai-compatible";
const AI_KEY_PROVIDERS: &[&str] = &["openai", OPENAI_COMPATIBLE, "anthropic"];

// 钥匙串账号由用途和提供方组成；Embedding 即使连官方端点也沿用原兼容槽位。
fn keychain_account(namespace: &str, provider: &str) -> String {
    format!("{namespace}:{provider}")
}

pub(crate) fn embedding_keychain_account() -> String {
    keychain_account("embedding-api-key", OPENAI_COMPATIBLE)
}

#[derive(Deserialize, Serialize)]
struct StoredApiCredential {
    scope: String,
    api_key: String,
}

#[tauri::command]
pub(crate) async fn has_ai_api_key(provider: String) -> Result<bool, String> {
    with_store(move || has_ai_api_key_blocking(&provider)).await
}

fn has_ai_api_key_blocking(provider: &str) -> Result<bool, String> {
    if provider.trim().eq_ignore_ascii_case("none") {
        return Ok(false);
    }
    Ok(read_ai_api_key_for_provider(&ai_target::parse(provider)?)?.is_some())
}

#[tauri::command]
pub(crate) async fn save_ai_api_key(provider: String, api_key: String) -> Result<(), String> {
    with_store(move || {
        let config = ai_target::parse(&provider)?;
        let account = ai_api_key_account(&config.provider)?;
        let record = ai_target::serialize(&config, &api_key)?;
        auth::save_secure_password(auth::credential_service(), &account, &record)
    })
    .await
}

#[tauri::command]
pub(crate) async fn has_embedding_api_key(
    provider: String,
    base_url: Option<String>,
) -> Result<bool, String> {
    with_store(move || Ok(read_embedding_api_key(&provider, base_url.as_deref())?.is_some())).await
}

#[tauri::command]
pub(crate) async fn save_embedding_api_key(
    provider: String,
    base_url: Option<String>,
    api_key: String,
) -> Result<(), String> {
    with_store(move || save_embedding_api_key_blocking(&provider, base_url.as_deref(), &api_key))
        .await
}

fn save_embedding_api_key_blocking(
    provider: &str,
    base_url: Option<&str>,
    api_key: &str,
) -> Result<(), String> {
    let normalized_api_key = api_key.trim();
    if normalized_api_key.is_empty() {
        return auth::delete_secure_password(
            auth::credential_service(),
            &embedding_keychain_account(),
        );
    }
    let credential = StoredApiCredential {
        scope: embedding_api_key_scope(provider, base_url)?,
        api_key: normalized_api_key.to_owned(),
    };
    let serialized = serde_json::to_string(&credential)
        .map_err(|error| format!("Embedding Key 安全记录序列化失败：{error}"))?;
    auth::save_secure_password(
        auth::credential_service(),
        &embedding_keychain_account(),
        &serialized,
    )
}

#[tauri::command]
pub(crate) async fn clear_embedding_api_key() -> Result<(), String> {
    with_store(|| {
        auth::delete_secure_password(auth::credential_service(), &embedding_keychain_account())
    })
    .await
}

pub(crate) fn read_embedding_api_key(
    provider: &str,
    base_url: Option<&str>,
) -> Result<Option<String>, String> {
    let expected_scope = embedding_api_key_scope(provider, base_url)?;
    let Some(serialized) =
        auth::read_secure_password(auth::credential_service(), &embedding_keychain_account())?
    else {
        return Ok(None);
    };
    Ok(api_key_from_serialized(&serialized, &expected_scope))
}

fn api_key_from_serialized(serialized: &str, expected_scope: &str) -> Option<String> {
    let credential = serde_json::from_str::<StoredApiCredential>(serialized).ok()?;
    (credential.scope == expected_scope && !credential.api_key.trim().is_empty())
        .then_some(credential.api_key)
}

fn embedding_api_key_scope(provider: &str, base_url: Option<&str>) -> Result<String, String> {
    let provider = provider.trim().to_ascii_lowercase();
    if !matches!(provider.as_str(), "openai" | "openai-compatible") {
        return Err("Embedding Key 只能保存到 OpenAI 或 OpenAI 兼容接口配置。".to_owned());
    }
    let base_url = base_url
        .map(str::trim)
        .unwrap_or_default()
        .trim_end_matches('/');
    let base_url = if provider == "openai" && base_url.is_empty() {
        DEFAULT_OPENAI_EMBEDDING_BASE_URL
    } else {
        base_url
    };
    Ok(format!("{provider}\n{base_url}"))
}

pub(crate) fn read_ai_api_key_for_provider(
    config: &ai::AiRequestConfig,
) -> Result<Option<String>, String> {
    let Some(scope) = ai::credential_scope(config) else {
        return Ok(None);
    };
    let account = ai_api_key_account(&config.provider)?;
    let record = auth::read_secure_password(auth::credential_service(), &account)?;
    Ok(record.and_then(|raw| ai_target::resolve(&raw, &scope, ai_target::legacy_scope())))
}

fn clear_all_ai_api_keys() -> Result<(), String> {
    for provider in AI_KEY_PROVIDERS {
        let account = ai_api_key_account(provider)?;
        auth::delete_secure_password(auth::credential_service(), &account)?;
    }
    Ok(())
}

pub(crate) fn ai_api_key_account(provider: &str) -> Result<String, String> {
    AI_KEY_PROVIDERS
        .iter()
        .find(|known| known.eq_ignore_ascii_case(provider.trim()))
        .map(|known| keychain_account("ai-api-key", known))
        .ok_or_else(|| "AI Key 只能保存到 OpenAI、OpenAI 兼容接口或 Anthropic 配置。".to_owned())
}

#[tauri::command]
pub(crate) async fn clear_ai_api_key(provider: Option<String>) -> Result<(), String> {
    with_store(move || {
        match provider
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            Some(provider) if !provider.eq_ignore_ascii_case("none") => {
                let config = ai_target::parse(provider)?;
                if read_ai_api_key_for_provider(&config)?.is_some() {
                    let account = ai_api_key_account(&config.provider)?;
                    auth::delete_secure_password(auth::credential_service(), &account)?;
                }
                Ok(())
            }
            Some(_) => Ok(()),
            None => clear_all_ai_api_keys(),
        }
    })
    .await
}

#[cfg(test)]
mod tests;
