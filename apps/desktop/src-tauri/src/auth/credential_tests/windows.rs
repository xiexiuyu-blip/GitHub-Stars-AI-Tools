//! 仅由显式编译的托管 Windows 验证用例挂载。普通测试不注册此用例。
use super::*;

const CASE: &str = "auth::credential_tests::windows::win01_credential_native_reopen_replace_delete";
const PHASE: &str = "FSL_WIN01_CREDENTIAL_PHASE";
const NONCE: &str = "FSL_WIN01_CREDENTIAL_NONCE";
const KINDS: [&str; 2] = ["github-pat", "ai-api-key"];

fn hosted() -> bool {
    hosted_verify_runner("Windows") && std::env::var("RUNNER_ARCH").as_deref() == Ok("X64")
}

pub(super) fn is_verified_child() -> bool {
    hosted()
        && exact_case(CASE)
        && std::env::var(NONCE).is_ok_and(|n| {
            n.len() == 32
                && n.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        && matches!(
            std::env::var(PHASE).as_deref(),
            Ok("write" | "replace" | "delete" | "absent" | "cleanup")
        )
}

fn run_phase(phase: &str, nonce: &str) {
    assert!(is_verified_child(), "拒绝在非隔离子进程使用系统凭据");
    let service = configure_verify();
    secure_store::install_verify_native_store_for_test().expect("无法安装隔离 Windows 凭据后端");
    let accounts = KINDS.map(|kind| format!("win01-{nonce}-{kind}"));
    let before = KINDS.map(|kind| format!("fixture-before-{kind}-{nonce}"));
    let after = KINDS.map(|kind| format!("fixture-after-{kind}-{nonce}"));
    if phase == "write" {
        // 整组确认不存在才写；不枚举、不接管既有条目。
        for account in &accounts {
            assert!(
                read_secure_password(service, account).unwrap().is_none(),
                "隔离条目已存在"
            );
        }
    }
    for (i, account) in accounts.iter().enumerate() {
        let read = || read_secure_password(service, account).unwrap();
        match phase {
            "write" => save_secure_password(service, account, &before[i]).unwrap(),
            "replace" => {
                assert!(read().as_ref() == Some(&before[i]), "重开后未读回原值");
                save_secure_password(service, account, &after[i]).unwrap();
            }
            "delete" => {
                assert!(read().as_ref() == Some(&after[i]), "重开后未读回替换值");
                delete_secure_password(service, account).unwrap();
                delete_secure_password(service, account).unwrap();
            }
            "absent" => assert!(read().is_none(), "重开后不应读到已删除条目"),
            "cleanup" => {
                if let Some(value) = read() {
                    // 部分失败只删除本次确实写过的合成值，不动意外存在的条目。
                    assert!(
                        value == before[i] || value == after[i],
                        "拒绝清理非本次夹具"
                    );
                    delete_secure_password(service, account).unwrap();
                    assert!(read().is_none());
                }
            }
            _ => unreachable!(),
        }
    }
    if phase == "replace" {
        // 已缓存原生后端也不能跨身份使用；下一独立进程仍须读到刚替换的值。
        configure_credential_service(crate::dev_guard::DEV_BUNDLE_ID);
        assert!(read_secure_password(service, &accounts[0]).is_err());
        assert!(delete_secure_password(service, &accounts[1]).is_err());
    }
}

#[test]
fn win01_credential_native_reopen_replace_delete() {
    assert!(
        hosted(),
        "原生凭据专项只接受托管 Windows x64 Runner 的 .verify 配置"
    );
    if std::env::var_os(PHASE).is_some() || std::env::var_os(NONCE).is_some() {
        assert!(is_verified_child());
        run_phase(
            &std::env::var(PHASE).unwrap(),
            &std::env::var(NONCE).unwrap(),
        );
        return;
    }
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).unwrap();
    let nonce: String = random.iter().map(|b| format!("{b:02x}")).collect();
    // 仅通过子进程环境传递阶段和条目标识；合成值不经参数、文件或日志。
    let child = |phase| run_case(CASE, &[(PHASE, phase), (NONCE, &nonce)]);
    for phase in ["write", "replace", "delete", "absent"] {
        if !child(phase) {
            assert!(
                child("cleanup"),
                "原生凭据 {phase} 阶段失败，隔离条目清理未确认"
            );
            panic!("原生凭据 {phase} 阶段失败，已清理本次夹具");
        }
    }
}
