use super::*;
use crate::discover_nl_search::conditions::Conditions;
use serde_json::{json, Value};

const GUI: &str = "require_gui";
const OFFLINE: &str = "require_offline";
const WINDOWS: &str = "target_os:windows";
const GUIDE: &str = "Please see our user guide for details.";
const ONLINE: &str = "Offline mode is not supported. A permanent connection is required.";
const PLANNED: &str = "Windows support is planned for a future release.";

fn fixture(key: &str, id: u64, description: &str, readme: &str) -> (Conditions, Project) {
    let mut plan = Conditions {
        github_queries: vec!["media editor".into()],
        ..Default::default()
    };
    let h = &mut plan.hard_constraints;
    match key {
        GUI => h.require_gui = true,
        OFFLINE => h.require_offline = true,
        WINDOWS => h.target_os.push("windows".into()),
        "target_arch:arm64" => h.target_arch.push("arm64".into()),
        "target_os:macos" => h.target_os.push("macos".into()),
        _ => plan
            .exclude_terms
            .push(key.strip_prefix("exclude:").unwrap().into()),
    }
    let name = format!("example/proof-{id}");
    let mut item = Project {
        repo_id: id.to_string(),
        html_url: format!("https://github.com/{name}"),
        full_name: name,
        description: (!description.is_empty()).then(|| description.to_owned()),
        language: None,
        stars_count: 0,
        pushed_at: None,
        topics: vec![],
        license: None,
        fetched_at: 100,
        checks: vec![],
    };
    let source = (!readme.is_empty()).then(|| (readme.to_owned(), 200));
    evidence::check(&mut item, &plan, source.as_ref(), None);
    (plan, item)
}

fn check_cases(cases: &[(&str, &str, &str)]) {
    let mut failures = vec![];
    for &(key, input, want) in cases {
        for doc in [false, true] {
            let (desc, md) = if doc { ("", input) } else { (input, "") };
            let row = fixture(key, 7, desc, md).1;
            let result = &row.checks[0];
            assert_eq!(result.key, key);
            if result.state != want {
                failures.push((input, doc, want, result.state.clone()));
                continue;
            }
            if want != "unverified" || input == PLANNED {
                assert_eq!(result.href.ends_with("#readme"), doc, "{input}");
                assert_eq!(result.checked_at, if doc { 200 } else { 100 });
                assert!(
                    result
                        .line
                        .contains(if doc { "项目说明" } else { "项目简介" }),
                    "{input}"
                );
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
#[test]
fn six_reference_claims_in_description_and_readme() {
    check_cases(&[
        (GUI, GUIDE, "unverified"),
        (OFFLINE, ONLINE, "conflict"),
        (WINDOWS, PLANNED, "unverified"),
        (GUI, "The desktop app has a GUI.", "satisfied"),
        (OFFLINE, "The program works offline.", "satisfied"),
        (WINDOWS, "Runs on Windows.", "satisfied"),
    ])
}
#[test]
fn boundaries_negation_and_context() {
    check_cases(&[
        (GUI, "A GUIde to our CLI.", "unverified"),
        (GUI, "A guide to a graphical user interface.", "unverified"),
        (GUI, "The app has a GUI but is not offline.", "satisfied"),
        (OFFLINE, "Cannot run without internet access.", "conflict"),
        (OFFLINE, "无离线运行功能。", "conflict"),
        (OFFLINE, "Works offline but no GUI.", "satisfied"),
        (WINDOWS, "支持 Windows 但不支持 Linux。", "satisfied"),
        (WINDOWS, "Runs on Windows but not Linux.", "satisfied"),
        (GUI, "GUI documentation", "unverified"),
        (GUI, "The app has a (gUi)!", "satisfied"),
        (GUI, "NO graphical user interface.", "conflict"),
        (GUI, "GUI is not available.", "conflict"),
        (GUI, "不提供图形界面。", "conflict"),
        (GUI, "未来计划加入图形界面", "unverified"),
        (GUI, "提供图形界面。", "satisfied"),
        (GUI, "A GUI would be nice.", "unverified"),
        (GUI, "Does the app have a GUI?", "unverified"),
        (GUI, "We do not have a GUI.", "conflict"),
        (GUI, "A desktop app is planned.", "unverified"),
        (OFFLINE, "Offline mode", "unverified"),
        (OFFLINE, "OFFLINE MODE: NOT SUPPORTED!", "conflict"),
        (OFFLINE, "This tool doesn't work offline.", "conflict"),
        (OFFLINE, "目前无法离线运行。", "conflict"),
        (OFFLINE, "需要持续联网。", "conflict"),
        (OFFLINE, "无需联网即可使用。", "satisfied"),
        (OFFLINE, "Offline mode is experimental.", "unverified"),
        (OFFLINE, "It might work offline.", "unverified"),
        (OFFLINE, "Can run offline.", "satisfied"),
        (OFFLINE, "暂不支持离线模式。", "conflict"),
        (WINDOWS, "Windows support", "unverified"),
        (WINDOWS, "New windows appear.", "unverified"),
        (WINDOWS, "Runs on WindowsServer.", "unverified"),
        (WINDOWS, "Release notes for Windows", "unverified"),
        (WINDOWS, "Will run on Windows soon.", "unverified"),
        (WINDOWS, "Support for Windows is planned.", "unverified"),
        (WINDOWS, "Windows is NOT supported.", "conflict"),
        (WINDOWS, "Windows 暂不支持。", "conflict"),
        (WINDOWS, "暂时不支持 Windows。", "conflict"),
        (WINDOWS, "计划支持 Windows。", "unverified"),
        (WINDOWS, "支持 Windows。", "satisfied"),
        (WINDOWS, "Runs on WINDOWS!", "satisfied"),
        (WINDOWS, "Runs on Linux, not Windows.", "conflict"),
        ("target_os:macos", "Supports macOS.", "satisfied"),
        ("target_arch:arm64", "Runs on AArch64.", "satisfied"),
        (
            "target_arch:arm64",
            "arm64 support is coming soon.",
            "unverified",
        ),
        ("exclude:api-only", GUIDE, "unverified"),
        ("exclude:cli-only", "GUI is planned.", "unverified"),
        ("exclude:cloud-paid-only", "May work offline.", "unverified"),
    ]);
}
#[test]
fn contradictory_or_tentative_claims_do_not_pass() {
    for (key, positive, negative) in [
        (GUI, "The app includes a GUI.", "No GUI."),
        (WINDOWS, "Runs on Windows.", "Windows is not supported."),
        (
            OFFLINE,
            "The app works offline.",
            "A permanent connection is required.",
        ),
    ] {
        for (a, b) in [
            (positive, negative),
            (negative, positive),
            ("", &*format!("{positive} {negative}")),
        ] {
            let row = fixture(key, 1, a, b).1;
            assert_eq!(row.checks[0].state, "unverified", "{a} / {b}");
            assert!(row.checks[0].line.contains("不一致"));
        }
    }
    assert_eq!(
        fixture(WINDOWS, 1, "", "Runs on Windows. Linux is not supported.")
            .1
            .checks[0]
            .state,
        "satisfied"
    );
}
pub(crate) fn browser() -> Value {
    let mut cases = Vec::new();
    for (key, a, b, c) in [
        (GUI, "The desktop app has a GUI.", GUIDE, "没有图形界面。"),
        (
            OFFLINE,
            "The program works offline.",
            "Offline mode",
            ONLINE,
        ),
        (WINDOWS, "Runs on Windows.", PLANNED, "不支持 Windows。"),
    ] {
        let (plan, positive) = fixture(key, 1, a, "");
        let uncertain = fixture(key, 2, "", b).1;
        let denied = fixture(key, 3, "", c).1;
        cases.push(json!({"plan":plan,"items":[denied,uncertain,positive]}));
    }
    json!(cases)
}

#[test]
fn ignore_document_examples_and_keep_provenance() {
    let line = fixture(GUI, 1, "", GUIDE).1.checks.remove(0);
    assert_eq!(line.checked_at, 200);
    assert!(line.href.ends_with("#readme"));
    let doc = "~~~text\nThe program works offline.\n~~~";
    assert_eq!(fixture(OFFLINE, 1, "", doc).1.checks[0].state, "unverified");
    let long = "文".repeat(50000);
    assert_eq!(
        fixture(WINDOWS, 1, "", &format!("{long} Runs on Windows."))
            .1
            .checks[0]
            .state,
        "unverified"
    );
}

pub(crate) mod scope;

#[test]
fn exclusions_require_evidence_of_the_excluded_property() {
    check_cases(&[
        (
            "exclude:telemetry",
            "A 100% telemetry-free alternative to Electron.",
            "unverified",
        ),
        (
            "exclude:electron",
            "A 100% telemetry-free alternative to Electron.",
            "unverified",
        ),
        (
            "exclude:docker",
            "It uses Podman instead of Docker.",
            "unverified",
        ),
        (
            "exclude:docker",
            "Unlike Docker this runs locally.",
            "unverified",
        ),
        ("exclude:docker", "This tool replaces Docker.", "unverified"),
        ("exclude:docker", "无需 Docker。", "unverified"),
        ("exclude:docker", "无须 Docker 即可运行。", "unverified"),
        ("exclude:docker", "不用 Docker。", "unverified"),
        ("exclude:docker", "免 Docker 安装。", "unverified"),
        ("exclude:telemetry", "零 telemetry。", "unverified"),
        (
            "exclude:tutorial",
            "See our quick-start tutorial.",
            "unverified",
        ),
        (
            "exclude:paper",
            "This tool is based on the paper.",
            "unverified",
        ),
        (
            "exclude:awesome-list",
            "See the awesome-list for more examples.",
            "unverified",
        ),
        (
            "exclude:telemetry",
            "Telemetry is enabled by default.",
            "conflict",
        ),
        (
            "exclude:electron",
            "This editor requires Electron.",
            "conflict",
        ),
        (
            "exclude:docker",
            "Uses Docker instead of Podman.",
            "conflict",
        ),
        ("exclude:docker", "必须安装 Docker。", "conflict"),
        ("exclude:paper", "This is a research paper.", "conflict"),
        (
            "exclude:tutorial",
            "A step-by-step tutorial for beginners.",
            "conflict",
        ),
        (
            "exclude:awesome-list",
            "An awesome-list of media editors.",
            "conflict",
        ),
    ])
}
