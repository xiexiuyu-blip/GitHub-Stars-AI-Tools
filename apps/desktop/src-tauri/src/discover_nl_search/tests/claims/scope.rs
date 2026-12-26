use super::*;

// 同一断言分别独立放进简介和 README。期望只由夹具给出，与实际判定分开。
const CASES: [(&str, [(&str, &str); 6]); 3] = [
    (
        GUI,
        [
            ("This app has a GUI with no ads.", "satisfied"),
            ("- [ ] Add a GUI for the new engine", "unverified"),
            ("This app has a GUI.", "satisfied"),
            ("This app has no GUI.", "conflict"),
            (
                "Includes a graphical user interface without tracking.",
                "satisfied",
            ),
            ("* [ ] Verify the app provides a GUI", "unverified"),
        ],
    ),
    (
        OFFLINE,
        [
            ("This tool works offline without an account.", "satisfied"),
            ("- [ ] Make sure it works offline", "unverified"),
            ("This tool works offline.", "satisfied"),
            ("Offline mode is not supported.", "conflict"),
            ("Without registration it runs offline.", "satisfied"),
            ("+ [ ] Confirm offline mode is supported", "unverified"),
        ],
    ),
    (
        WINDOWS,
        [
            (
                "Runs on Windows without administrator privileges.",
                "satisfied",
            ),
            ("- [ ] Ensure it runs on Windows", "unverified"),
            ("Runs on Windows.", "satisfied"),
            ("Windows is not supported.", "conflict"),
            ("Works on Windows with no extra drivers.", "satisfied"),
            ("1. [ ] Verify it works on Windows", "unverified"),
        ],
    ),
];
fn sample(key: &str, id: u64, text: &str, doc: bool) -> (Conditions, Project) {
    if doc {
        fixture(key, id, "", text)
    } else {
        fixture(key, id, text, "")
    }
}

pub(crate) fn browser() -> Value {
    let mut groups = Vec::new();
    for (key, cases) in CASES {
        let mut items = Vec::new();
        let mut expected = Vec::new();
        for (text, want) in cases {
            for doc in [false, true] {
                let id = items.len() as u64 + 1;
                items.push(sample(key, id, text, doc).1);
                expected.push(json!({"text":text,"state":want,"readme":doc}));
            }
        }
        let plan = fixture(key, 1, "", "").0;
        groups.push(json!({"plan":plan,"items":items,"expected":expected}));
    }
    json!(groups)
}

#[test]
fn independent_b5_new_claims() {
    let mut mismatch = Vec::new();
    for (key, cases) in CASES {
        for (text, want) in cases {
            for doc in [false, true] {
                let row = sample(key, 7, text, doc).1;
                let r = &row.checks[0];
                println!(
                    "TEXT {key} readme={doc} expected={want} got={} {}",
                    r.state, r.line
                );
                let source = if doc { "项目说明" } else { "项目简介" };
                if r.state != want
                    || r.key != key
                    || !r.line.contains(&format!("{source}提及：「{text}」"))
                    || r.href != format!("{}{}", row.html_url, if doc { "#readme" } else { "" })
                    || r.checked_at != if doc { 200 } else { 100 }
                {
                    mismatch.push((key, doc, text, want, r.state.clone(), r.line.clone()));
                }
            }
        }
    }
    assert!(mismatch.is_empty(), "{mismatch:?}");
}

#[test]
fn qualifiers_bind_only_to_the_modified_feature() {
    check_cases(&[
        (GUI, "This is not CLI-only and includes a GUI.", "satisfied"),
        (GUI, "This is not CLI-only.", "unverified"),
        (GUI, "It does not include a working GUI.", "conflict"),
        (
            OFFLINE,
            "Works offline and no internet connection is required.",
            "satisfied",
        ),
        (OFFLINE, "No internet is required.", "satisfied"),
        (
            OFFLINE,
            "An internet connection is not required.",
            "satisfied",
        ),
        (OFFLINE, "An internet connection is required.", "conflict"),
        (
            OFFLINE,
            "An account is not required to work offline.",
            "unverified",
        ),
        (OFFLINE, "Works offline and is not cloud-only.", "satisfied"),
        (
            OFFLINE,
            "No account is required but an internet connection is required.",
            "conflict",
        ),
        (GUI, "Works offline without a GUI.", "conflict"),
        (OFFLINE, "Works offline without a GUI.", "satisfied"),
        (
            OFFLINE,
            "This app has a GUI with no offline support.",
            "conflict",
        ),
        (
            GUI,
            "This app has a GUI with no offline support.",
            "satisfied",
        ),
        (
            GUI,
            "It has a GUI and does not support Windows.",
            "satisfied",
        ),
        (
            WINDOWS,
            "It has a GUI and does not support Windows.",
            "conflict",
        ),
        (
            WINDOWS,
            "This app runs on Windows and Linux is not supported.",
            "satisfied",
        ),
        (
            WINDOWS,
            "No support for Windows without a plugin.",
            "conflict",
        ),
        (
            WINDOWS,
            "It cannot run on Windows without extra drivers.",
            "conflict",
        ),
        (
            GUI,
            "This tool does not currently provide a graphical user interface.",
            "conflict",
        ),
        (
            GUI,
            "No telemetry is collected by this desktop app.",
            "unverified",
        ),
        (GUI, "GUI support is currently unavailable.", "conflict"),
        (OFFLINE, "Offline mode is no longer supported.", "conflict"),
        (
            OFFLINE,
            "It doesn't work offline without a paid license.",
            "conflict",
        ),
        (
            OFFLINE,
            "Works without internet and does not collect usage data.",
            "satisfied",
        ),
        (GUI, "不含广告的客户端提供图形界面。", "satisfied"),
        (OFFLINE, "无需登录也能离线使用。", "satisfied"),
        (
            WINDOWS,
            "不需要管理员权限即可在 Windows 上运行。",
            "satisfied",
        ),
        (WINDOWS, "支持 Windows 且不支持其他系统。", "satisfied"),
        (GUI, "没有图形界面也能离线运行。", "conflict"),
        (OFFLINE, "没有图形界面也能离线运行。", "satisfied"),
        (WINDOWS, "暂时无法在 Windows 上运行。", "conflict"),
        (OFFLINE, "离线模式尚未实现。", "conflict"),
        (
            "target_arch:arm64",
            "Runs on AArch64 without emulation.",
            "satisfied",
        ),
        (
            "target_arch:arm64",
            "There is no support for AArch64.",
            "conflict",
        ),
        (
            "target_os:macos",
            "Runs on Mac OS X without an installer.",
            "satisfied",
        ),
        (
            "exclude:cli-only",
            "Has a GUI without telemetry.",
            "satisfied",
        ),
        (
            "exclude:cloud-paid-only",
            "Works offline with no account.",
            "satisfied",
        ),
    ])
}

#[test]
fn pending_tasks_are_not_current_claims() {
    check_cases(&[
        (WINDOWS, "  > - [ ] Supports Windows.", "unverified"),
        (
            OFFLINE,
            "2) [ ] Check: works offline, runs offline.",
            "unverified",
        ),
        (OFFLINE, "-\t[ ] 支持离线运行。", "unverified"),
        (GUI, "[ ] 提供图形界面", "unverified"),
        (GUI, "* [ ] Ensure GUI is not available.", "unverified"),
        (
            GUI,
            "- [ ] Final check:\n  This app has a GUI.",
            "unverified",
        ),
        (
            OFFLINE,
            "- [ ] It works offline.\n- [x] It runs offline.",
            "satisfied",
        ),
        (GUI, "- [ ] It has a GUI.\n- No GUI.", "conflict"),
        (GUI, "- [x] The app has a GUI.", "satisfied"),
        (WINDOWS, "- [X] Windows support is planned.", "unverified"),
        (
            OFFLINE,
            "- [ ] Works offline.\n\nOffline mode is not supported.",
            "conflict",
        ),
        (
            GUI,
            "- [ ] Ensure GUI is not available.\n\nHas a GUI.",
            "satisfied",
        ),
    ]);
    let row = fixture(GUI, 1, "- [ ] It has a GUI.", "This app has a GUI.").1;
    assert_eq!(row.checks[0].state, "satisfied");
    assert!(row.checks[0].href.ends_with("#readme"));
    assert_eq!(row.checks[0].checked_at, 200);
}
