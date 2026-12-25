mod messages;

use super::*;

#[test]
fn runtime_check_items_use_stable_status_values() {
    // 卡 37：夹具里的句子换成现在「运行诊断」里用的大白话；断言一条没少
    let passed = runtime_check_passed("能正常读取，资料库里有 3 个收藏。".to_owned(), None);
    let failed = runtime_check_failed(
        "AI 服务没连上。".to_owned(),
        Some("原因：请求超时".to_owned()),
    );
    let skipped = runtime_check_skipped(
        "资料库里还没有收藏，这一项没法检查。".to_owned(),
        Some("先点顶栏的「同步」。".to_owned()),
    );
    let failed_with_action = runtime_check_failed_with_action(
        "GitHub 令牌不能用。".to_owned(),
        Some("原因：令牌无效或权限不足".to_owned()),
        "到「设置 → GitHub 账号与同步」重新生成一个令牌，粘贴进去再连接。",
    );
    let skipped_with_action = runtime_check_skipped_with_action(
        "AI 还没有设置，这一项没法检查。".to_owned(),
        Some("还没有选服务商。".to_owned()),
        "到「设置 → AI 接口与模型」选一个服务商，填好密钥和模型名，再点「测试连接」。",
    );

    assert_eq!(passed.status, "passed");
    assert_eq!(passed.message, "能正常读取，资料库里有 3 个收藏。");
    assert_eq!(passed.detail, None);
    assert_eq!(passed.action, None);
    assert_eq!(failed.status, "failed");
    assert_eq!(failed.detail.as_deref(), Some("原因：请求超时"));
    assert_eq!(failed.action, None);
    assert_eq!(skipped.status, "skipped");
    assert_eq!(skipped.detail.as_deref(), Some("先点顶栏的「同步」。"));
    assert_eq!(skipped.action, None);
    assert_eq!(failed_with_action.status, "failed");
    assert_eq!(
        failed_with_action.action.as_deref(),
        Some("到「设置 → GitHub 账号与同步」重新生成一个令牌，粘贴进去再连接。")
    );
    assert_eq!(skipped_with_action.status, "skipped");
    assert_eq!(
        skipped_with_action.action.as_deref(),
        Some("到「设置 → AI 接口与模型」选一个服务商，填好密钥和模型名，再点「测试连接」。")
    );
}

// ───────────── 卡 37：「运行诊断」每一项的大白话 ─────────────

#[test]
fn the_settings_folder_check_really_writes_and_cleans_up() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("系统时间应晚于纪元")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "fsl-readiness-settings-{}-{nanos}",
        std::process::id()
    ));
    // 文件夹还不存在：检查会把它建出来，写一个临时文件再删掉
    let ready = check_runtime_settings_dir(&dir);
    assert_eq!(ready.status, "passed", "{:?}", ready.detail);
    assert_eq!(ready.message, "设置能正常保存。");
    assert_eq!(
        ready.detail.as_deref(),
        Some(format!("设置文件夹：{}", dir.display()).as_str())
    );
    assert_eq!(
        fs::read_dir(&dir).expect("文件夹应已建好").count(),
        0,
        "检查用的临时文件不能留下"
    );
    // 设置文件夹的位置被一个普通文件占着：建不出来，说人话，不 panic
    let blocker = dir.join("被文件占着");
    fs::write(&blocker, b"x").expect("应能写入占位文件");
    let blocked = check_runtime_settings_dir(&blocker.join("设置"));
    assert_eq!(
        (blocked.status.as_str(), blocked.message.as_str()),
        ("failed", "没能建好保存设置的文件夹。")
    );
    assert!(
        blocked
            .detail
            .as_deref()
            .is_some_and(|detail| detail.starts_with("原因：")),
        "{:?}",
        blocked.detail
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_readiness_result_keeps_the_eight_keys_the_settings_page_reads() {
    // 设置页（settings.tsx）和 types.ts 还按这 8 个键取值；两个已经不检查的键必须还在，不然设置页会读到 undefined 而崩掉
    let result = RuntimeReadinessCheckResult {
        storage: readiness_storage_ready(1),
        settings: readiness_settings_ready(Path::new("/tmp")),
        github: readiness_github_ready("fox"),
        stars: readiness_stars_ready(1),
        readme: readiness_readme_ready("fox/tool"),
        ai: readiness_ai_ready("m"),
        tag_network: readiness_retired(),
        recommendation: readiness_retired(),
    };
    let value = serde_json::to_value(&result).expect("检查结果应能转成 JSON");
    let object = value.as_object().expect("检查结果是对象");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "ai",
            "github",
            "readme",
            "recommendation",
            "settings",
            "stars",
            "storage",
            "tagNetwork"
        ]
    );
    for (key, item) in object {
        let item = item.as_object().expect("每一项是对象");
        let mut fields: Vec<&str> = item.keys().map(String::as_str).collect();
        fields.sort_unstable();
        assert_eq!(fields, ["action", "detail", "message", "status"], "{key}");
    }
    assert_eq!(value["tagNetwork"]["status"], "skipped");
    assert_eq!(value["recommendation"]["status"], "skipped");
}

#[test]
fn the_readiness_check_calls_the_ai_exactly_once() {
    // 「运行诊断」只许有一次 AI 探测（连接测试）。读本文件的源码确认：检查函数里没有「相似推荐」「标签网络」那两次调用，
    // 文件里也没有它们的检查函数。需要拼出来的名字都用 concat! 切开，免得这条测试自己把自己写进被检查的文字里。
    let source = include_str!("../readiness.rs");
    let start = source
        .find(concat!("fn check_runtime_readiness_", "worker("))
        .expect("找得到检查函数");
    let rest = &source[start..];
    let end = rest[1..]
        .find("\nfn ")
        .map_or(rest.len(), |offset| offset + 1);
    let worker: String = rest[..end]
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        worker
            .matches(concat!("run_ai_connection_", "probe("))
            .count(),
        1,
        "只留 AI 连接这一次探测"
    );
    for forbidden in [
        concat!("generate_tag_", "network"),
        concat!("plan_github_", "recommendations"),
        concat!("search_", "repositories"),
        concat!("spend_guard::", "probe"),
        concat!("check_runtime_", "recommendation"),
        concat!("check_runtime_", "tag_network"),
    ] {
        assert!(!worker.contains(forbidden), "检查里不该再调用：{forbidden}");
    }
    for retired in [
        concat!("fn check_runtime_", "recommendation"),
        concat!("fn check_runtime_", "tag_network"),
    ] {
        assert!(!source.contains(retired), "不该再有这个检查函数：{retired}");
    }
}
