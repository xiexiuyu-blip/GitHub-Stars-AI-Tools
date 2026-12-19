use super::*;
use serde_json::{json, Value};
use tauri::async_runtime::block_on;

const INSTALLED: &str = "2.2.0-fox.9";
const ARCH: &str = "aarch64";
// 仅作离线配置及路径样本；本机替身不会解析该域名。
pub(super) const FIXTURE_ORIGIN: &str = "https://raw.githubusercontent.com";
pub(super) const FIXTURE_URL: &str = "https://raw.githubusercontent.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/main/releases/friends-macos/notice.json";
pub(super) const FIXTURE: Publisher<'static> = Publisher {
    origin: Some(FIXTURE_ORIGIN),
    url: Some(FIXTURE_URL),
};
pub(super) fn fixture_key() -> String {
    source::key(&url::Url::parse(FIXTURE_URL).unwrap())
}

pub(super) fn manifest() -> Value {
    json!({
        "schemaVersion": 1, "product": "fox-stars-lab", "channel": "friends-macos",
        "version": "2.2.0-fox.10", "date": "2026-12-18", "summary": "改进离线查找。",
        "published": true, "packages": [{"platform":"macos","arch":"aarch64","available":true}]
    })
}

fn check(document: Value, installed: &str, arch: &str) -> Result<Value, &'static str> {
    let result = block_on(evaluate(
        Mode::Check,
        "macos",
        arch,
        installed,
        FIXTURE,
        |url| async move {
            assert_eq!(url.as_str(), FIXTURE_URL);
            Ok(document.to_string().into_bytes())
        },
    ))?;
    Ok(serde_json::to_value(result).unwrap())
}

#[test]
fn config_unsupported_and_unconfigured_never_read() {
    for mode in [Mode::Config, Mode::Check] {
        for (platform, arch, source, status) in [
            ("linux", "x86_64", FIXTURE, "unsupported"),
            ("windows", "aarch64", Publisher::default(), "unsupported"),
            ("macos", "unknown", FIXTURE, "unsupported"),
            ("macos", ARCH, Publisher::default(), "unconfigured"),
            (
                "macos",
                ARCH,
                Publisher {
                    origin: Some(""),
                    url: Some(""),
                },
                "unconfigured",
            ),
        ] {
            let result = block_on(evaluate(
                mode,
                platform,
                arch,
                INSTALLED,
                source,
                |_| async { panic!("不应解析域名或发请求") },
            ))
            .unwrap();
            assert_eq!(
                serde_json::to_value(result).unwrap(),
                json!({
                    "status":status,"currentVersion":INSTALLED,"architecture":arch,
                    "sourceKey":null,"release":null
                })
            );
        }
    }
    let config = block_on(evaluate(
        Mode::Config,
        "macos",
        ARCH,
        INSTALLED,
        FIXTURE,
        |_| async { panic!("配置模式不能联网") },
    ))
    .unwrap();
    assert_eq!(
        serde_json::to_value(config).unwrap(),
        json!({
            "status":"configured","currentVersion":INSTALLED,"architecture":ARCH,
            "sourceKey":fixture_key(),"release":null
        })
    );
}

#[test]
fn only_a_complete_same_origin_publisher_pair_is_accepted() {
    for mode in [Mode::Config, Mode::Check] {
        for (origin, endpoint) in [
            (None, Some(FIXTURE_URL)),
            (Some(FIXTURE_ORIGIN), None),
            (Some(""), Some(FIXTURE_URL)),
            (Some(FIXTURE_ORIGIN), Some("")),
            (Some("https://github.com"), Some(FIXTURE_URL)),
            (
                Some(FIXTURE_ORIGIN),
                Some("https://raw.githubusercontent.com.spoof.invalid/notice.json"),
            ),
            (
                Some("https://raw.githubusercontent.com/branch"),
                Some(FIXTURE_URL),
            ),
            (
                Some("https://raw.githubusercontent.com/?x=1"),
                Some(FIXTURE_URL),
            ),
            (Some(FIXTURE_ORIGIN), Some(FIXTURE_ORIGIN)),
            (
                Some(FIXTURE_ORIGIN),
                Some("https://raw.githubusercontent.com/path/"),
            ),
            (
                Some("https://127.0.0.1"),
                Some("https://127.0.0.1/notice.json"),
            ),
            (
                Some("https://host.local"),
                Some("https://host.local/notice.json"),
            ),
            (
                Some(FIXTURE_ORIGIN),
                Some("https://raw.githubusercontent.com:444/path.json"),
            ),
            (
                Some(FIXTURE_ORIGIN),
                Some("https://raw.githubusercontent.com/file.json#fragment"),
            ),
            (
                Some(FIXTURE_ORIGIN),
                Some("https://raw.githubusercontent.com/file.json?x=1"),
            ),
            (
                Some(FIXTURE_ORIGIN),
                Some("https://test@raw.githubusercontent.com/file.json"),
            ),
            (
                Some("https://@raw.githubusercontent.com"),
                Some(FIXTURE_URL),
            ),
            (
                Some(FIXTURE_ORIGIN),
                Some("http://raw.githubusercontent.com/file.json"),
            ),
            (Some("http://raw.githubusercontent.com"), Some(FIXTURE_URL)),
        ] {
            assert_eq!(
                block_on(evaluate(
                    mode,
                    "macos",
                    ARCH,
                    INSTALLED,
                    Publisher {
                        origin,
                        url: endpoint
                    },
                    |_| async { panic!("错误来源不应解析 DNS 或发请求") }
                ))
                .unwrap_err(),
                "更新来源配置无效，请联系发布者。"
            );
        }
    }
}

#[test]
fn publisher_path_change_invalidates_cached_notice_without_network() {
    fn identity(origin: &str, endpoint: &str) -> String {
        let notice = block_on(evaluate(
            Mode::Config,
            "macos",
            ARCH,
            INSTALLED,
            Publisher {
                origin: Some(origin),
                url: Some(endpoint),
            },
            |_| async { panic!("配置模式不能联网") },
        ))
        .unwrap();
        notice.source_key.unwrap()
    }
    let first = identity(FIXTURE_ORIGIN, FIXTURE_URL);
    assert!(!first.is_empty() && !first.contains("githubusercontent"));
    assert_eq!(
        first,
        identity("https://raw.githubusercontent.com:443/", FIXTURE_URL)
    );
    let next = FIXTURE_URL.replace("/main/releases/", "/main/trial/");
    assert_ne!(first, identity(FIXTURE_ORIGIN, &next));
    assert_ne!(
        first,
        identity(
            "https://github.com",
            &FIXTURE_URL.replace("raw.githubusercontent.com", "github.com")
        )
    );
}

#[test]
fn documented_example_parses_but_cannot_prompt_either_mac() {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../docs/release/friends-macos-notice.example.json"
    ));
    // 即使安装版低于示例，示例本身也绝不能产生提醒。
    let installed = "0.0.0-fox.0";
    let mut copy: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(copy["published"], false);
    copy["published"] = json!(true);
    for package in copy["packages"].as_array_mut().unwrap() {
        assert_eq!(package["available"], false);
        package["available"] = json!(true);
    }
    for arch in ["aarch64", "x86_64"] {
        assert!(manifest::eligible_release(bytes, installed, arch)
            .unwrap()
            .is_none());
        // 只改内存副本的两道发布闸门，排除产品、渠道或版本写错造成的假绿。
        assert!(
            manifest::eligible_release(&serde_json::to_vec(&copy).unwrap(), installed, arch)
                .unwrap()
                .is_some()
        );
    }
}

#[test]
fn numerical_fox_versions_and_private_packages() {
    let result = check(manifest(), INSTALLED, ARCH).unwrap();
    assert_eq!(
        result,
        json!({
            "status":"available","currentVersion":INSTALLED,"architecture":ARCH,"sourceKey":fixture_key(),
            "release":{"version":"2.2.0-fox.10","date":"2026-12-18","summary":"改进离线查找。"}
        })
    );
    for (candidate, installed, status) in [
        ("2.2.0-fox.9", INSTALLED, "current"),
        ("2.2.0-fox.8", INSTALLED, "current"),
        ("2.1.99-fox.99", INSTALLED, "current"),
        ("2.10.0-fox.1", INSTALLED, "available"),
        ("2.2.0", INSTALLED, "available"),
        ("2.2.0-fox.10", "2.2.0", "current"),
    ] {
        let mut doc = manifest();
        doc["version"] = json!(candidate);
        let result = check(doc, installed, ARCH).unwrap();
        assert_eq!(result["status"], status, "{candidate} against {installed}");
        assert_eq!(result["release"].is_null(), status == "current");
    }
}

#[test]
fn current_means_no_eligible_release_for_this_architecture() {
    for (field, value) in [
        ("product", json!("another-project")),
        ("channel", json!("nightly")),
        ("published", json!(false)),
        ("packages", json!([])),
        (
            "packages",
            json!([{"platform":"macos","arch":"aarch64","available":false}]),
        ),
        (
            "packages",
            json!([{"platform":"macos","arch":"x86_64","available":true}]),
        ),
    ] {
        let mut doc = manifest();
        doc[field] = value;
        let result = check(doc, INSTALLED, ARCH).unwrap();
        assert_eq!(result["status"], "current", "{field}");
        assert!(result["release"].is_null());
    }
    let mut doc = manifest();
    doc["packages"] = json!([{"platform":"macos","arch":"aarch64","available":false},
                            {"platform":"macos","arch":"x86_64","available":true}]);
    assert_eq!(
        check(doc, INSTALLED, "x86_64").unwrap()["status"],
        "available"
    );
}

#[test]
fn malformed_data_is_not_mislabeled_current_or_echoed() {
    let mut cases = vec![
        ("schemaVersion", json!(2)),
        ("published", json!("true")),
        ("packages", json!(null)),
        ("version", json!("2.2")),
        ("version", json!("v2.2.0-fox.10")),
        ("version", json!("02.2.0-fox.10")),
        ("version", json!("2.2.0-fox.010")),
        ("version", json!("2.2.0-beta.10")),
        ("version", json!("2.2.0-fox.10+test")),
        ("version", json!("2.2.0-fox.18446744073709551616")),
        ("date", json!("2026-02-29")),
        ("date", json!("2026-13-01")),
        ("date", json!("2026-2-01")),
        ("date", json!("二〇二六-12-18")),
        ("summary", json!("<b>中文</b>")),
        ("summary", json!("   ")),
        ("summary", json!("English only")),
        ("summary", json!("说明\u{202e}倒序")),
        ("packages", json!([{"platform":"macos","arch":"aarch64"}])),
    ];
    cases.push(("summary", json!("中".repeat(281))));
    for (field, value) in cases {
        let mut doc = manifest();
        doc[field] = value;
        assert_eq!(
            check(doc, INSTALLED, ARCH).unwrap_err(),
            "版本清单格式有误。",
            "{field}"
        );
    }
    let mut doc = manifest();
    doc.as_object_mut().unwrap().remove("product");
    assert_eq!(
        check(doc, INSTALLED, ARCH).unwrap_err(),
        "版本清单格式有误。"
    );
    assert!(check(manifest(), "unknown", ARCH).is_err());
    let mut leap = manifest();
    leap["date"] = json!("2028-02-29");
    leap["summary"] = json!("中".repeat(280));
    assert_eq!(check(leap, INSTALLED, ARCH).unwrap()["status"], "available");
}

#[test]
fn schema_v1_requires_named_release_and_package_fields() {
    let mut positional_package = manifest();
    positional_package["packages"] = json!([["macos", "aarch64", true]]);
    let positional_manifest = json!([
        1,
        "fox-stars-lab",
        "friends-macos",
        "2.2.0-fox.10",
        "2026-12-18",
        "改进离线查找。",
        true,
        manifest()["packages"]
    ]);
    for doc in [positional_package, positional_manifest] {
        assert_eq!(check(doc, INSTALLED, ARCH).unwrap_err(), INVALID_MANIFEST);
    }
}

#[test]
fn ipc_accepts_only_mode_not_a_url_or_raw_bytes() {
    use tauri::ipc::InvokeBody;
    for value in [
        json!({}),
        json!({"mode":123}),
        json!(["check"]),
        json!({"mode":"other"}),
        json!({"mode":"check","url":"not-a-source"}),
    ] {
        assert_eq!(
            parse_mode(&InvokeBody::Json(value)).unwrap_err(),
            "更新检查参数无效。"
        );
    }
    assert!(parse_mode(&InvokeBody::Raw(vec![0])).is_err());
    assert_eq!(
        parse_mode(&InvokeBody::Json(json!({"mode":"config"}))).unwrap(),
        Mode::Config
    );
    assert_eq!(
        parse_mode(&InvokeBody::Json(json!({"mode":"check"}))).unwrap(),
        Mode::Check
    );
}
