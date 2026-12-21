// 编译开关由专项命令传给 rustc，不是 Cargo 默认 feature；只在本测试模块识别。
#![allow(unexpected_cfgs, reason = "托管 Runner 显式传入原生凭据测试 cfg")]

use super::*;
use std::process::Command;

const VERIFY_ID: &str = "com.foxwork.fox-stars-lab.verify";
const MEMORY_CASE: &str = "auth::credential_tests::win01_credential_memory_reopen_replace_delete";

#[cfg(all(windows, win01_native_credentials))]
mod windows;

fn run_case(case: &str, env: &[(&str, &str)]) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Ok(output) = Command::new(exe)
        .args(["--exact", case, "--color", "never"])
        .envs(env.iter().copied())
        .output()
    else {
        return false;
    };
    // 不转发子进程输出；零命中也不能算通过。
    output.status.success()
        && String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|line| line.starts_with("test result: ok. 1 passed; 0 failed;"))
}

#[cfg(any(
    all(windows, win01_native_credentials),
    all(target_os = "macos", macos_native_credentials)
))]
fn exact_case(case: &str) -> bool {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (first, second) = match args.as_slice() {
        [a, b] => (a, b),
        [a, b, color, never] if color == "--color" && never == "never" => (a, b),
        _ => return false,
    };
    (first == "--exact" && second == case) || (first == case && second == "--exact")
}

#[cfg(any(
    all(windows, win01_native_credentials),
    all(target_os = "macos", macos_native_credentials)
))]
fn hosted_verify_runner(os: &str) -> bool {
    let is = |key, value| std::env::var(key).as_deref() == Ok(value);
    is("GITHUB_ACTIONS", "true")
        && is("RUNNER_ENVIRONMENT", "github-hosted")
        && is("RUNNER_OS", os)
        && std::env::var("TAURI_CONFIG")
            .ok()
            .and_then(|config| serde_json::from_str::<serde_json::Value>(&config).ok())
            .is_some_and(|config| config["identifier"].as_str() == Some(VERIFY_ID))
}

// 原生入口默认在编译期关闭。即使专项二进制落在开发机，也不能选中 OS 后端。
pub(super) fn may_open_native_store() -> bool {
    #[cfg(all(windows, win01_native_credentials))]
    {
        windows::is_verified_child()
    }
    #[cfg(all(target_os = "macos", macos_native_credentials))]
    {
        hosted_verify_runner("macOS")
            && exact_case(
                "auth::tests::macos_secure_store_initializes_keychain_before_entry_creation",
            )
    }
    #[cfg(not(any(
        all(windows, win01_native_credentials),
        all(target_os = "macos", macos_native_credentials)
    )))]
    {
        false
    }
}

fn configure_verify() -> &'static str {
    let service = crate::dev_guard::credential_service_for(VERIFY_ID);
    assert_eq!(service, "fox-stars-lab-verify");
    configure_credential_service(VERIFY_ID);
    assert_eq!(credential_service(), service);
    service
}

// 每个变更全局身份/后端的用例独占子进程，默认路径必须用内存库。
#[test]
fn win01_credential_memory_reopen_replace_delete() {
    const CHILD: &str = "FSL_WIN01_MEMORY_TEST";
    if std::env::var_os(CHILD).is_none() {
        assert!(run_case(MEMORY_CASE, &[(CHILD, "1")]));
        return;
    }
    let service = configure_verify();
    assert!(!may_open_native_store());
    assert!(secure_store::install_verify_native_store_for_test().is_err());
    let accounts = [GITHUB_TOKEN_ACCOUNT, "ai-api-key:fixture-provider"];
    for (i, account) in accounts.iter().enumerate() {
        assert!(read_secure_password(service, account).unwrap().is_none());
        save_secure_password(service, account, &format!("fixture-old-{i}")).unwrap();
    }
    for (i, account) in accounts.iter().enumerate() {
        let old = format!("fixture-old-{i}");
        assert!(read_secure_password(service, account).unwrap().as_ref() == Some(&old));
        save_secure_password(service, account, &format!("fixture-new-{i}")).unwrap();
    }
    for (i, account) in accounts.iter().enumerate() {
        let new = format!("fixture-new-{i}");
        assert!(read_secure_password(service, account).unwrap().as_ref() == Some(&new));
        delete_secure_password(service, account).unwrap();
        delete_secure_password(service, account).unwrap();
        assert!(read_secure_password(service, account).unwrap().is_none());
    }
}

#[test]
fn win01_credential_denial_stub_precedes_identity_and_backend() {
    const CASE: &str =
        "auth::credential_tests::win01_credential_denial_stub_precedes_identity_and_backend";
    const CHILD: &str = "FSL_WIN01_DENIAL_TEST";
    if std::env::var_os(CHILD).is_none() {
        assert!(run_case(CASE, &[(CHILD, "1")]));
        return;
    }
    let reason = "测试拒绝访问凭据库";
    block_secure_store_for_test(reason);
    assert_eq!(
        read_secure_password(credential_service(), GITHUB_TOKEN_ACCOUNT).unwrap_err(),
        reason
    );
    let service = configure_verify();
    assert_eq!(
        save_secure_password(service, GITHUB_TOKEN_ACCOUNT, "fixture-only").unwrap_err(),
        reason
    );
    assert_eq!(
        delete_secure_password(service, GITHUB_TOKEN_ACCOUNT).unwrap_err(),
        reason
    );
}

// 在独立进程检查启动前/误配身份；不读写钥匙串，也不污染并行单测的全局身份。
#[test]
fn win01_identity_fails_closed_before_setup_and_on_conflict() {
    const CHILD: &str = "FSL_CREDENTIAL_IDENTITY_TEST";
    if std::env::var_os(CHILD).is_none() {
        assert!(run_case(
            "auth::credential_tests::win01_identity_fails_closed_before_setup_and_on_conflict",
            &[(CHILD, "1")]
        ));
        return;
    }
    let disabled = credential_service();
    assert_ne!(disabled, crate::dev_guard::PRODUCTION_CREDENTIAL_SERVICE);
    assert_ne!(disabled, crate::dev_guard::DEV_CREDENTIAL_SERVICE);
    let verify_id = "com.foxwork.fox-stars-lab.verify";
    let verify = crate::dev_guard::credential_service_for(verify_id);
    assert_ne!(disabled, verify);
    configure_credential_service(verify_id);
    configure_credential_service(verify_id);
    assert_eq!(credential_service(), verify);
    // 单测入口只注入内存 store；跨身份拒绝在构造条目前发生。
    let provider = "openai-compatible";
    let embedding_account = format!("embedding-api-key:{provider}");
    for account in [
        GITHUB_TOKEN_ACCOUNT,
        "ai-api-key:openai",
        embedding_account.as_str(),
    ] {
        assert!(
            read_secure_password(crate::dev_guard::PRODUCTION_CREDENTIAL_SERVICE, account).is_err()
        );
        save_secure_password(verify, account, "fixture value").unwrap();
        assert!(read_secure_password(verify, account).unwrap().as_deref() == Some("fixture value"));
        delete_secure_password(verify, account).unwrap();
        delete_secure_password(verify, account).unwrap();
        assert!(read_secure_password(verify, account).unwrap().is_none());
    }
    configure_credential_service(crate::dev_guard::DEV_BUNDLE_ID);
    assert_eq!(credential_service(), disabled);
    configure_credential_service(verify_id);
    assert_eq!(credential_service(), disabled);
    assert!(read_secure_password(verify, GITHUB_TOKEN_ACCOUNT).is_err());
}

#[test]
fn win01_only_matching_release_may_select_production_credentials() {
    use crate::dev_guard::{
        DEV_BUNDLE_ID, DEV_CREDENTIAL_SERVICE, PRODUCTION_BUNDLE_ID, PRODUCTION_CREDENTIAL_SERVICE,
    };
    let verify_id = "com.foxwork.fox-stars-lab.verify";
    let verify = crate::dev_guard::credential_service_for(verify_id);
    assert_ne!(verify, DEV_CREDENTIAL_SERVICE);
    assert_ne!(verify, PRODUCTION_CREDENTIAL_SERVICE);
    for debug in [false, true] {
        assert_eq!(
            secure_store::service_for_build(DEV_BUNDLE_ID, debug),
            DEV_CREDENTIAL_SERVICE
        );
        assert_eq!(secure_store::service_for_build(verify_id, debug), verify);
        assert_ne!(
            secure_store::service_for_build("fixture.unknown", debug),
            PRODUCTION_CREDENTIAL_SERVICE
        );
    }
    assert_ne!(
        secure_store::service_for_build(PRODUCTION_BUNDLE_ID, true),
        PRODUCTION_CREDENTIAL_SERVICE
    );
    assert_eq!(
        secure_store::service_for_build(PRODUCTION_BUNDLE_ID, false),
        PRODUCTION_CREDENTIAL_SERVICE
    );
}
