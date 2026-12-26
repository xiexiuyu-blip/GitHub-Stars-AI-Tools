//! 只缓存当前进程的原生后端，不缓存明文或“没有凭据”的查询结果。
use crate::dev_guard;
use keyring_core::{api::CredentialStore, Entry, Error};
use std::sync::{Arc, Mutex};

const UNCONFIGURED: &str = "unconfigured";

#[derive(Default)]
struct Runtime {
    service: Option<&'static str>,
    store: Option<Arc<CredentialStore>>,
}

static RUNTIME: Mutex<Runtime> = Mutex::new(Runtime {
    service: None,
    store: None,
});

#[cfg(test)]
static BLOCKED: Mutex<Option<String>> = Mutex::new(None);

pub(super) fn service_for_build(identifier: &str, debug: bool) -> &'static str {
    if (!debug && identifier == dev_guard::PRODUCTION_BUNDLE_ID)
        || dev_guard::is_dev_identifier(identifier)
    {
        dev_guard::credential_service_for(identifier)
    } else {
        UNCONFIGURED
    }
}

pub fn configure_credential_service(identifier: &str) {
    if let Ok(mut runtime) = RUNTIME.lock() {
        let next = service_for_build(identifier, cfg!(debug_assertions));
        // 同一进程的应用身份不可切换。重复配置同一身份是幂等操作，冲突则拒绝后续访问。
        runtime.service = Some(match runtime.service {
            Some(previous) if previous != next => UNCONFIGURED,
            _ => next,
        });
    }
}

pub fn credential_service() -> &'static str {
    RUNTIME
        .lock()
        .ok()
        .and_then(|r| r.service)
        .unwrap_or(UNCONFIGURED)
}

fn entry(service: &str, account: &str) -> Result<Entry, String> {
    let store = {
        let mut runtime = RUNTIME
            .lock()
            .map_err(|_| "安全凭据服务不可用".to_owned())?;
        #[cfg(test)]
        if let Some(reason) = BLOCKED.lock().unwrap().as_ref() {
            return Err(reason.clone());
        }
        if service == UNCONFIGURED || runtime.service != Some(service) {
            return Err("应用身份未确认，已拒绝访问系统凭据。".to_owned());
        }
        if runtime.store.is_none() {
            #[cfg(not(test))]
            let store = initialize_native_secure_store();
            // 自动测试中即使经过真正的 GitHub/AI 读写入口也不会打开系统凭据库。
            #[cfg(test)]
            let store = keyring_core::mock::Store::new().map(|s| s as Arc<CredentialStore>);
            // 初始化失败不登记后端，也不回落到文件或别的身份。下次可重试。
            runtime.store = Some(store.map_err(|e| store_error("初始化", e))?);
        }
        runtime
            .store
            .clone()
            .ok_or_else(|| "安全凭据服务不可用".to_owned())?
    };
    store
        .build(service, account, None)
        .map_err(|e| store_error("初始化", e))
}

pub(super) fn read_entry(result: keyring_core::Result<String>) -> Result<Option<String>, String> {
    match result {
        Ok(password) => Ok(Some(password)),
        Err(Error::NoEntry) => Ok(None),
        Err(error) => Err(store_error("读取", error)),
    }
}

pub(super) fn read_password_from_secure_store(
    service: &str,
    account: &str,
) -> Result<Option<String>, String> {
    read_entry(entry(service, account)?.get_password())
}

pub(super) fn save_password_to_secure_store(
    service: &str,
    account: &str,
    password: &str,
) -> Result<(), String> {
    entry(service, account)?
        .set_password(password)
        .map_err(|e| store_error("写入", e))
}

pub(super) fn delete_password_from_secure_store(
    service: &str,
    account: &str,
) -> Result<(), String> {
    match entry(service, account)?.delete_credential() {
        Ok(()) | Err(Error::NoEntry) => Ok(()),
        Err(e) => Err(store_error("清除", e)),
    }
}

// 只有独占验证进程能在已确认的 .verify 身份上安装原生后端。
#[cfg(test)]
pub(super) fn install_verify_native_store_for_test() -> Result<(), String> {
    if !super::credential_tests::may_open_native_store() {
        return Err("未获准使用原生凭据测试后端。".to_owned());
    }
    let mut runtime = RUNTIME.lock().unwrap();
    if runtime.service != Some("fox-stars-lab-verify")
        || runtime.store.is_some()
        || BLOCKED.lock().unwrap().is_some()
    {
        return Err("原生凭据测试的隔离身份或初始状态不符。".to_owned());
    }
    runtime.store = Some(initialize_native_secure_store().map_err(|e| store_error("初始化", e))?);
    Ok(())
}

fn initialize_native_secure_store() -> keyring_core::Result<Arc<CredentialStore>> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    return Ok(apple_native_keyring_store::keychain::Store::new()?);
    #[cfg(target_os = "windows")]
    return Ok(windows_native_keyring_store::Store::new()?);
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    return Ok(zbus_secret_service_keyring_store::Store::new()?);
    #[allow(unreachable_code)]
    Err(Error::NoDefaultStore)
}

fn store_error(action: &str, _error: Error) -> String {
    let hint = if cfg!(windows) {
        "请检查当前 Windows 用户的凭据管理器是否可用。"
    } else {
        "请在系统钥匙串提示中允许当前应用访问。"
    };
    format!("安全凭据{action}失败。{hint}若仍无法读取，请在「GitHub 账号与同步」重新连接 GitHub，或到「AI 设置」重新填写密钥。")
}

// 独立原生测试进程的拒绝桩必须优先于身份选择和后端初始化。
#[cfg(test)]
pub(crate) fn block_secure_store_for_test(message: &str) {
    let runtime = RUNTIME.lock().unwrap();
    let mut blocked = BLOCKED.lock().unwrap();
    assert!(runtime.store.is_none() && blocked.is_none());
    *blocked = Some(message.to_owned());
}
