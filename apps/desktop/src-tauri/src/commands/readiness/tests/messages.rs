use super::*;

/// （状态，结论，原因，建议处理）：一项检查在界面上会读到的全部文字。
fn item_text(item: &RuntimeReadinessCheckItem) -> (&str, &str, Option<&str>, Option<&str>) {
    (
        item.status.as_str(),
        item.message.as_str(),
        item.detail.as_deref(),
        item.action.as_deref(),
    )
}

/// 开发口吻和旧叫法：「运行诊断」的任何一项都不该再出现。
const READINESS_JARGON: [&str; 15] = [
    "Token",
    "Stars",
    "API",
    "README",
    "SQLite",
    "仓库",
    "真实请求",
    "真实查询",
    "真实写入",
    "自检",
    "引擎",
    "标签网络",
    "相似推荐",
    "GET /",
    "JSON",
];

fn assert_plain_words(item: &RuntimeReadinessCheckItem) {
    let (_, message, detail, action) = item_text(item);
    for text in [Some(message), detail, action].into_iter().flatten() {
        for word in READINESS_JARGON {
            assert!(!text.contains(word), "还在说「{word}」：{text}");
        }
    }
}

#[test]
fn readiness_storage_texts_are_plain() {
    let ready = readiness_storage_ready(497);
    assert_eq!(
        item_text(&ready),
        ("passed", "能正常读取，资料库里有 497 个收藏。", None, None)
    );
    let fix = "先到「设置 → 备份、恢复与导出」看看有没有可以恢复的备份。没有的话，到「设置 → 外观与关于」点「清空本机数据」后重新打开应用（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。还是不行，请检查应用的数据文件夹能不能读写。";
    let unreadable = readiness_storage_unreadable("disk I/O error".to_owned());
    assert_eq!(
        item_text(&unreadable),
        (
            "failed",
            "资料库文件读不出来。",
            Some("原因：disk I/O error"),
            Some(fix)
        )
    );
    let unopenable = readiness_storage_unopenable("迁移失败".to_owned());
    assert_eq!(
        item_text(&unopenable),
        (
            "failed",
            "打不开资料库文件。",
            Some("原因：迁移失败"),
            Some(fix)
        )
    );
    for item in [&ready, &unreadable, &unopenable] {
        assert_plain_words(item);
    }
}

#[test]
fn readiness_settings_texts_are_plain() {
    let ready = readiness_settings_ready(Path::new("/tmp/fox-settings"));
    assert_eq!(
        item_text(&ready),
        (
            "passed",
            "设置能正常保存。",
            Some("设置文件夹：/tmp/fox-settings"),
            None
        )
    );
    let no_path = readiness_settings_dir_unavailable(Some("找不到应用数据目录".to_owned()));
    assert_eq!(
        item_text(&no_path),
        (
            "failed",
            "找不到保存设置的文件夹。",
            Some("原因：找不到应用数据目录"),
            Some("请检查应用的数据文件夹有没有读写权限，再重新打开应用；还不行，到「设置 → 外观与关于」点「清空本机数据」后重新打开（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。")
        )
    );
    let no_parent = readiness_settings_dir_unavailable(None);
    assert_eq!(
        item_text(&no_parent),
        (
            "failed",
            "找不到保存设置的文件夹。",
            Some("原因：没能确定设置文件夹的位置。"),
            Some("请检查 Mac 上应用的数据文件夹能不能写入，然后重新打开应用。")
        )
    );
    let not_created = readiness_settings_dir_not_created("Permission denied".to_owned());
    assert_eq!(
        item_text(&not_created),
        (
            "failed",
            "没能建好保存设置的文件夹。",
            Some("原因：Permission denied"),
            Some("请检查应用的数据文件夹有没有读写权限；如果里面有损坏的文件夹，手动删掉它再重新打开应用。")
        )
    );
    let not_saved = readiness_settings_not_saved("Read-only file system".to_owned());
    assert_eq!(
        item_text(&not_saved),
        (
            "failed",
            "设置没能保存。",
            Some("原因：Read-only file system"),
            Some("请给应用的数据文件夹开放读写权限，然后再点一次「开始检查」。")
        )
    );
    let leftover = readiness_settings_leftover("Permission denied".to_owned());
    assert_eq!(
        item_text(&leftover),
        (
            "failed",
            "设置能保存，但检查用的临时文件没能删掉。",
            Some("原因：Permission denied"),
            Some("请检查设置文件夹的权限，删掉里面残留的临时文件后再点一次「开始检查」。")
        )
    );
    for item in [&no_path, &no_parent, &not_created, &not_saved, &leftover] {
        assert_plain_words(item);
    }
}

#[test]
fn readiness_github_texts_are_plain() {
    let ready = readiness_github_ready("fox");
    assert_eq!(
        item_text(&ready),
        ("passed", "GitHub 连接正常，当前账号 @fox。", None, None)
    );
    let rejected = readiness_github_rejected("GitHub 返回 401：Bad credentials".to_owned());
    assert_eq!(
        item_text(&rejected),
        (
            "failed",
            "GitHub 令牌不能用。",
            Some("原因：GitHub 返回 401：Bad credentials"),
            Some("到「设置 → GitHub 账号与同步」重新生成一个令牌，粘贴进去再连接。")
        )
    );
    let missing = readiness_github_missing("请先连接 GitHub 账号".to_owned());
    assert_eq!(
        item_text(&missing),
        (
            "failed",
            "还没有连接 GitHub 账号。",
            Some("原因：请先连接 GitHub 账号"),
            Some("到「设置 → GitHub 账号与同步」粘贴令牌，连接 GitHub 账号。")
        )
    );
    let read = readiness_stars_ready(100);
    assert_eq!(
        item_text(&read),
        (
            "passed",
            "能读到你在 GitHub 上的收藏，这次试读了 100 个。",
            None,
            None
        )
    );
    let unreadable = readiness_stars_failed("请求超时".to_owned());
    assert_eq!(
        item_text(&unreadable),
        (
            "failed",
            "读不到你在 GitHub 上的收藏。",
            Some("原因：请求超时"),
            Some("请检查网络（或代理）是否正常。如果是 GitHub 限制了请求次数，过几分钟再点「开始检查」。")
        )
    );
    let skipped_token = readiness_stars_skipped_token();
    assert_eq!(
        item_text(&skipped_token),
        (
            "skipped",
            "GitHub 令牌不能用，这一项没法检查。",
            None,
            Some("先到「设置 → GitHub 账号与同步」换一个能用的令牌，再点「开始检查」。")
        )
    );
    let skipped_account = readiness_stars_skipped_account();
    assert_eq!(
        item_text(&skipped_account),
        (
            "skipped",
            "还没有连接 GitHub 账号，这一项没法检查。",
            None,
            Some("先到「设置 → GitHub 账号与同步」连接账号，再点「开始检查」。")
        )
    );
    for item in [
        &ready,
        &rejected,
        &missing,
        &read,
        &unreadable,
        &skipped_token,
        &skipped_account,
    ] {
        assert_plain_words(item);
    }
}

#[test]
fn readiness_readme_texts_are_plain() {
    let skipped_storage = readiness_readme_skipped_storage();
    assert_eq!(
        item_text(&skipped_storage),
        (
            "skipped",
            "资料库文件有问题，这一项没法检查。",
            None,
            Some("先处理上面「资料库文件」的问题，再点「开始检查」。")
        )
    );
    let skipped_github = readiness_readme_skipped_github();
    assert_eq!(
        item_text(&skipped_github),
        (
            "skipped",
            "GitHub 还没有连接好，这一项没法检查。",
            None,
            Some("先到「设置 → GitHub 账号与同步」连接好账号，再点「开始检查」。")
        )
    );
    let unreadable = readiness_readme_library_unreadable("no such table".to_owned());
    assert_eq!(
        item_text(&unreadable),
        (
            "failed",
            "读不到资料库里的收藏。",
            Some("原因：no such table"),
            Some("点顶栏的「同步」重新同步一次；还不行，到「设置 → 外观与关于」点「清空本机数据」后重新连接 GitHub（会清空这台电脑上的资料，GitHub 上的收藏不受影响）。")
        )
    );
    let empty = readiness_readme_library_empty();
    assert_eq!(
        item_text(&empty),
        (
            "skipped",
            "资料库里还没有收藏，这一项没法检查。",
            None,
            Some("先点顶栏的「同步」，同步完再点「开始检查」。")
        )
    );
    let ready = readiness_readme_ready("fox/tool");
    assert_eq!(
        item_text(&ready),
        ("passed", "能下载项目说明，这次试了 fox/tool。", None, None)
    );
    let missing = readiness_readme_missing("fox/tool");
    assert_eq!(
        item_text(&missing),
        (
            "skipped",
            "试了 fox/tool，它没有项目说明，这一项没法确认。",
            None,
            Some("不影响使用；想再确认一次，可以先同步更多收藏，再点「开始检查」。")
        )
    );
    let failed = readiness_readme_failed("GitHub 返回 403".to_owned());
    assert_eq!(
        item_text(&failed),
        (
            "failed",
            "下载项目说明失败。",
            Some("原因：GitHub 返回 403"),
            Some("请检查网络、GitHub 令牌的权限，以及这个工具的项目说明能不能打开，然后再点「开始检查」。")
        )
    );
    for item in [
        &skipped_storage,
        &skipped_github,
        &unreadable,
        &empty,
        &ready,
        &missing,
        &failed,
    ] {
        assert_plain_words(item);
    }
}

#[test]
fn readiness_ai_texts_are_plain() {
    let off = readiness_ai_off();
    assert_eq!(
        item_text(&off),
        (
            "skipped",
            "AI 还没有设置，这一项没法检查。",
            None,
            Some("到「设置 → AI 接口与模型」选一个服务商，填好密钥和模型名，再点「测试连接」。")
        )
    );
    let ready = readiness_ai_ready("deepseek-chat");
    assert_eq!(
        item_text(&ready),
        (
            "passed",
            "AI 服务连接正常，用的模型是 deepseek-chat。",
            None,
            None
        )
    );
    let failed = readiness_ai_failed("请求超时".to_owned());
    assert_eq!(
        item_text(&failed),
        (
            "failed",
            "AI 服务没连上。",
            Some("原因：请求超时"),
            Some("请检查「设置 → AI 接口与模型」里的服务商、模型名和密钥有没有填对，账户里还有没有余额，网络（或代理）是否正常，然后再点「开始检查」。")
        )
    );
    let unreadable = readiness_ai_config_unreadable("还没有保存密钥".to_owned());
    assert_eq!(
        item_text(&unreadable),
        (
            "failed",
            "没能读到 AI 设置。",
            Some("原因：还没有保存密钥"),
            Some("到「设置 → AI 接口与模型」重新保存一次；如果用的是本机上的 AI 服务，请确认它的请求地址能打开。")
        )
    );
    for item in [&off, &ready, &failed, &unreadable] {
        assert_plain_words(item);
    }
}

#[test]
fn the_two_retired_checks_are_fixed_skipped_items_that_call_nothing() {
    let retired = readiness_retired();
    assert_eq!(
        item_text(&retired),
        (
            "skipped",
            "这一项已经不检查了。",
            Some("对应的功能在新界面里没有入口，检查它只会白白花 AI 的费用。"),
            None
        )
    );
    assert_plain_words(&retired);
}
