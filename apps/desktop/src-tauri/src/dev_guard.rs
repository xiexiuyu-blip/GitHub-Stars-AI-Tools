use std::path::Path;

pub const PRODUCTION_BUNDLE_ID: &str = "com.foxwork.fox-stars-lab";
pub const DEV_BUNDLE_ID: &str = "com.foxwork.fox-stars-lab.dev";
pub const PRODUCTION_CREDENTIAL_SERVICE: &str = "fox-stars-lab";
pub const DEV_CREDENTIAL_SERVICE: &str = "fox-stars-lab-dev";

pub fn is_dev_identifier(identifier: &str) -> bool {
    matches!(
        identifier,
        DEV_BUNDLE_ID | "com.foxwork.fox-stars-lab.verify" | "com.foxwork.fsl.sync-acl.dev"
    )
}

pub fn credential_service_for(identifier: &str) -> &'static str {
    match identifier {
        PRODUCTION_BUNDLE_ID => PRODUCTION_CREDENTIAL_SERVICE,
        DEV_BUNDLE_ID => DEV_CREDENTIAL_SERVICE,
        "com.foxwork.fox-stars-lab.verify" => "fox-stars-lab-verify",
        "com.foxwork.fsl.sync-acl.dev" => "fox-stars-lab-sync-acl",
        _ => "unconfigured",
    }
}

/// 只匹配完整的原生目录组件。保守地保护大小写别名；上级目录的名字不是应用身份。
pub fn is_production_data_dir(data_dir: &Path) -> bool {
    data_dir.components().any(|part| {
        let std::path::Component::Normal(name) = part else {
            return false;
        };
        let Some(name) = name.to_str() else {
            return false;
        };
        #[cfg(windows)]
        let name = name.trim_end_matches([' ', '.']);
        name.eq_ignore_ascii_case(PRODUCTION_BUNDLE_ID)
    })
}

pub fn must_refuse_production_data_dir(
    debug_build: bool,
    identifier: &str,
    data_dir: &Path,
) -> bool {
    (debug_build || identifier != PRODUCTION_BUNDLE_ID) && is_production_data_dir(data_dir)
}

pub fn refuse_if_production_data_dir(
    debug_build: bool,
    identifier: &str,
    data_dir: &Path,
) -> Result<(), String> {
    if must_refuse_production_data_dir(debug_build, identifier, data_dir) {
        Err(production_data_dir_refusal_message().to_owned())
    } else {
        Ok(())
    }
}

pub fn production_data_dir_refusal_message() -> &'static str {
    "已拒绝打开正式数据目录（com.foxwork.fox-stars-lab）。开发请使用 Fox Stars Lab Dev（com.foxwork.fox-stars-lab.dev），不要启动正式版身份。"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn production_dir() -> PathBuf {
        PathBuf::from("/Users/fixture-user/Library/Application Support/com.foxwork.fox-stars-lab")
    }

    fn dev_dir() -> PathBuf {
        PathBuf::from(
            "/Users/fixture-user/Library/Application Support/com.foxwork.fox-stars-lab.dev",
        )
    }

    #[test]
    fn debug_build_refuses_production_data_dir() {
        assert!(must_refuse_production_data_dir(
            true,
            PRODUCTION_BUNDLE_ID,
            &production_dir()
        ));
    }

    #[test]
    fn dev_identifier_refuses_production_data_dir_even_in_release() {
        assert!(must_refuse_production_data_dir(
            false,
            DEV_BUNDLE_ID,
            &production_dir()
        ));
    }

    #[test]
    fn dev_data_dir_is_allowed() {
        assert!(!must_refuse_production_data_dir(
            true,
            DEV_BUNDLE_ID,
            &dev_dir()
        ));
        assert!(!is_production_data_dir(&dev_dir()));
    }

    #[test]
    fn release_production_identity_is_not_blocked_by_this_guard() {
        assert!(!must_refuse_production_data_dir(
            false,
            PRODUCTION_BUNDLE_ID,
            &production_dir()
        ));
    }

    #[test]
    fn win01_only_production_release_may_use_the_production_tree() {
        let tree = Path::new("中文 用户.dev").join(PRODUCTION_BUNDLE_ID);
        for dir in [
            tree.clone(),
            tree.join("资料 备份"),
            tree.with_file_name(PRODUCTION_BUNDLE_ID.to_ascii_uppercase()),
        ] {
            for id in [
                DEV_BUNDLE_ID,
                "com.foxwork.fox-stars-lab.verify",
                "fixture.unknown",
            ] {
                assert!(
                    must_refuse_production_data_dir(false, id, &dir),
                    "{id}: {dir:?}"
                );
            }
            assert!(must_refuse_production_data_dir(
                true,
                PRODUCTION_BUNDLE_ID,
                &dir
            ));
            assert!(!must_refuse_production_data_dir(
                false,
                PRODUCTION_BUNDLE_ID,
                &dir
            ));
        }
        for id in [
            DEV_BUNDLE_ID,
            "com.foxwork.fox-stars-lab.verify",
            "com.foxwork.fox-stars-lab-copy",
        ] {
            assert!(!is_production_data_dir(&tree.with_file_name(id)));
        }
        let services = [
            PRODUCTION_BUNDLE_ID,
            DEV_BUNDLE_ID,
            "com.foxwork.fox-stars-lab.verify",
        ]
        .map(credential_service_for);
        assert_eq!(
            services,
            ["fox-stars-lab", "fox-stars-lab-dev", "fox-stars-lab-verify"]
        );
    }

    #[test]
    fn dev_identifier_uses_dev_keychain_service() {
        assert!(!is_dev_identifier("other.app.dev"));
        assert_eq!(credential_service_for("other.app.dev"), "unconfigured");
        assert_eq!(
            credential_service_for(DEV_BUNDLE_ID),
            DEV_CREDENTIAL_SERVICE
        );
        assert_eq!(
            credential_service_for(PRODUCTION_BUNDLE_ID),
            PRODUCTION_CREDENTIAL_SERVICE
        );
    }
}
