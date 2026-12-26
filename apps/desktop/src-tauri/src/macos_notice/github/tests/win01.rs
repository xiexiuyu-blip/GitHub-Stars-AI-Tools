use super::*;

const WIN: &str = "windows/x86_64";

#[test]
fn v230_dual_release_requires_exact_host_asset_and_stops_notifying_after_upgrade() {
    check_dual_release("2.2.2", "2.3.0");
}

#[test]
fn v231_dual_release_requires_exact_host_asset_and_stops_notifying_after_upgrade() {
    check_dual_release("2.3.0", env!("CARGO_PKG_VERSION"));
}

fn check_dual_release(previous: &str, current: &str) {
    let mac_dmg = format!("Fox-Stars-Lab_{current}_aarch64.dmg");
    let win_exe = format!("Fox-Stars-Lab_{current}_x64-setup.exe");
    let tag = format!("v{current}");
    let asset = |name: &str| {
        serde_json::json!({
            "name": name, "state": "uploaded", "size": 42,
            "browser_download_url": format!("{ROOT}/download/{tag}/{name}")
        })
    };
    let release = serde_json::json!({
        "tag_name": tag, "draft": false, "prerelease": false,
        "published_at": "2026-12-26T12:00:00Z", "html_url": format!("{ROOT}/tag/{tag}"),
        "assets": [asset(&mac_dmg), asset(&win_exe), asset("SHA256SUMS")]
    });
    let body = serde_json::to_vec(&[&release]).unwrap();
    tauri::async_runtime::block_on(async {
        for (os, arch, name, index) in [
            ("macos", "aarch64", mac_dmg.as_str(), 0usize),
            ("windows", "x86_64", win_exe.as_str(), 1),
        ] {
            let read = |target: Target| {
                assert_eq!(filename(target.key, &tag).as_deref(), Some(name));
                ready(select(&body, target.key))
            };
            let update = for_host(Mode::Check, os, arch, previous, read)
                .await
                .unwrap();
            assert!(matches!(update.status, Status::Available));
            let offered = update.release.unwrap();
            assert_eq!(offered.version, current);
            assert_eq!(offered.tag.as_deref(), Some(tag.as_str()));

            let same = for_host(Mode::Check, os, arch, current, read)
                .await
                .unwrap();
            assert!(matches!(same.status, Status::Current));
            assert!(same.release.is_none());

            // 本机只有 VERIFY 包或附件地址串平台时，不能借另一端的正式包报可更新。
            let key = format!("{os}/{arch}");
            let mut bad = release.clone();
            bad["assets"][index] = asset(&name.replace("Lab_", "Lab-VERIFY_"));
            assert!(select(&serde_json::to_vec(&[&bad]).unwrap(), &key)
                .unwrap()
                .is_none());
            bad["assets"][index] = release["assets"][index].clone();
            bad["assets"][index]["browser_download_url"] =
                release["assets"][1 - index]["browser_download_url"].clone();
            assert!(select(&serde_json::to_vec(&[bad]).unwrap(), &key)
                .unwrap()
                .is_none());
        }
    });
}

// 模拟两个平台独立发版，Latest 固定给另一平台。不能把 Latest 缺包当成本机无包。
#[test]
fn fallback_finds_platform_release_even_when_latest_has_no_matching_asset() {
    for (platform, tag, file) in [
        (WIN, "v2.10.0", "Fox-Stars-Lab_2.10.0_x64-setup.exe"),
        (MAC, "v2.10.0", "Fox-Stars-Lab_2.10.0_aarch64.dmg"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache.json");
        let picked = tauri::async_runtime::block_on(check(&path, platform, |q| {
            let url = q.url.as_str();
            let mut r = Reply::default();
            if url == API {
                r.code = 429;
            } else if url == format!("{ROOT}/latest") {
                r.code = 302;
                r.location = format!("{ROOT}/tag/v3.0.0");
            } else if url == ROOT || url.starts_with(&format!("{ROOT}?")) {
                r.code = 200;
                r.media = "text/html; charset=utf-8".into();
                r.body = listing(&[
                    ("v3.0.0", "Latest"),
                    ("v2.9.0", ""),
                    ("v2.10.0", ""),
                    ("v4.0.0", "Pre-release"),
                    ("v5.0.0", "Draft"),
                    ("v6.0.0-rc.1", ""),
                ]);
            } else if url == format!("{ROOT}/download/{tag}/{file}") {
                assert_eq!(q.kind, Kind::Head);
                r.code = 200;
                r.media = "application/octet-stream".into();
                r.size = Some(21);
            } else {
                assert!(
                    url.starts_with(&format!("{ROOT}/download/v3.0.0/")),
                    "{url}"
                );
                r.code = 404;
            }
            ready(Ok(r))
        }))
        .unwrap();
        assert_eq!(picked.as_ref().map(|p| p.tag.as_str()), Some(tag));
        assert!(!path.exists(), "网页回退结果不能覆盖 API 缓存");
    }
}

pub(super) fn listing(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut html = String::from("<html><body><main>");
    for (i, (tag, badge)) in entries.iter().enumerate() {
        html.push_str(&format!(
            r#"<section aria-labelledby="hd-{i}"><h2 id="hd-{i}">Release</h2><div><a href="{ROOT}/tag/{tag}">{tag}</a><span class="Label">{badge}</span></div><include-fragment loading="lazy" src="{ROOT}/expanded_assets/{tag}"></include-fragment></section>"#
        ));
    }
    html.push_str("</main></body></html>");
    html.into_bytes()
}

#[test]
fn unknown_hosts_are_rejected_before_proxy_or_dns_selection() {
    for kind in [
        Kind::List,
        Kind::Latest,
        Kind::Releases,
        Kind::Head,
        Kind::Byte,
    ] {
        for url in [
            "https://example.invalid/file",
            "https://github.com.example.invalid/file",
            "https://127.0.0.1/file",
            "https://[::1]/file",
        ] {
            assert!(query(url, kind).is_err(), "{kind:?} {url}");
        }
    }
}

#[test]
fn api_windows_requires_exact_uploaded_nonempty_stable_x64_asset() {
    let mut drafts = row("v8.0.0", WIN);
    drafts["draft"] = true.into();
    let mut preview = row("v7.0.0", WIN);
    preview["prerelease"] = true.into();
    for name in [
        "Fox-Stars-Lab_5.0.0_x64-setup-CANDIDATE.exe",
        "Fox-Stars-Lab_5.0.0_arm64-setup.exe",
        "Fox-Stars-Lab_4.0.0_x64-setup.exe",
        "Fox-Stars-Lab_5.0.0_x64-setup.exe.sig",
    ] {
        let mut candidate = row("v5.0.0", WIN);
        candidate["assets"][0]["name"] = name.into();
        let valid = row("v2.4.1", WIN);
        let body = serde_json::to_vec(&[&drafts, &preview, &candidate, &valid]).unwrap();
        assert_eq!(select(&body, WIN).unwrap().unwrap().tag, "v2.4.1");
    }
}

#[test]
fn native_entry_only_checks_supported_hosts_and_only_announces_newer_picks() {
    tauri::async_runtime::block_on(async {
        for (os, arch, supported) in [
            ("windows", "x86_64", true),
            ("macos", "aarch64", true),
            ("windows", "aarch64", false),
            ("macos", "x86_64", false),
            ("linux", "x86_64", false),
        ] {
            let config = for_host(Mode::Config, os, arch, "2.1.0", |_| async {
                panic!("配置模式不能访问缓存或联网")
            })
            .await
            .unwrap();
            assert_eq!(matches!(config.status, Status::Configured), supported);
            assert_eq!(
                config.source_key.as_deref(),
                supported.then_some("github-releases-v1")
            );
            for (current, expected) in [("2.9.0", true), ("2.10.0", false), ("3.0.0", false)] {
                let result = for_host(Mode::Check, os, arch, current, |target| {
                    assert!(supported);
                    assert_eq!(target.key, format!("{os}/{arch}"));
                    ready(Ok(Some(Pick {
                        tag: "v2.10.0".into(),
                        date: "2026-12-01".into(),
                    })))
                })
                .await
                .unwrap();
                assert_eq!(result.release.is_some(), supported && expected);
                assert_eq!(matches!(result.status, Status::Unsupported), !supported);
                assert_eq!(
                    matches!(result.status, Status::Current),
                    supported && !expected
                );
            }
        }
    })
}

#[test]
fn both_assets_and_independent_patches_keep_two_revalidatable_caches_after_outage() {
    let dir = tempfile::tempdir().unwrap();
    let mut both = row("v2.2.5", WIN);
    both["assets"]
        .as_array_mut()
        .unwrap()
        .push(row("v2.2.5", MAC)["assets"][0].clone());
    let dual = serde_json::to_vec(&[&both]).unwrap();
    for platform in [MAC, WIN] {
        assert_eq!(select(&dual, platform).unwrap().unwrap().tag, "v2.2.5");
    }
    let body = serde_json::to_vec(&[row("v2.2.3", WIN), both, row("v2.2.6", MAC)]).unwrap();
    tauri::async_runtime::block_on(async {
        for (platform, etag, tag) in [(WIN, "\"win\"", "v2.2.5"), (MAC, "\"mac\"", "v2.2.6")] {
            let path = dir.path().join(target(platform).unwrap().cache_file);
            let result = check(&path, platform, |q| {
                assert_eq!(q.url.as_str(), API);
                assert!(q.etag.is_none());
                ready(Ok(Reply {
                    code: 200,
                    body: body.clone(),
                    etag: etag.into(),
                    ..Default::default()
                }))
            })
            .await
            .unwrap()
            .unwrap();
            assert_eq!(result.tag, tag);
        }
        for (platform, etag, tag) in [(WIN, "\"win\"", "v2.2.5"), (MAC, "\"mac\"", "v2.2.6")] {
            let path = dir.path().join(target(platform).unwrap().cache_file);
            let before = std::fs::read(&path).unwrap();
            assert!(check(&path, platform, |q| {
                if q.kind == Kind::List {
                    assert_eq!(q.etag.as_deref(), Some(etag));
                } else {
                    assert_eq!(q.kind, Kind::Latest);
                    assert!(q.etag.is_none());
                }
                ready(Err(ERROR))
            })
            .await
            .is_err());
            assert_eq!(before, std::fs::read(&path).unwrap());
            let result = check(&path, platform, |q| {
                assert_eq!(q.url.as_str(), API);
                assert_eq!(q.etag.as_deref(), Some(etag));
                ready(Ok(Reply {
                    code: 304,
                    ..Default::default()
                }))
            })
            .await
            .unwrap()
            .unwrap();
            assert_eq!(result.tag, tag);
        }
    });
}

#[test]
fn only_complete_release_cards_supply_tags_not_notes_or_lookalike_links() {
    let sample = |tag: &str, status: &str| {
        let doc = String::from_utf8(listing(&[(tag, status)])).unwrap();
        let start = doc.find("<section").unwrap();
        doc[start..doc.find("</main>").unwrap()].to_owned()
    };
    let valid = sample("v2.3.4", "")
        .replace("https://github.com", "")
        .replace("<span class=\"Label\"></span>", "");
    let decoy = sample("v9.0.0", "");
    let preview = sample("v8.0.0", "Pre-release").replace("Pre-release", "Pre-<b>release</b>");
    let hidden_status = sample("v7.9.9", "").replace(
        "class=\"Label\"",
        "class=\"Label Label--attention\" aria-label=\"Pre-release\"",
    );
    let mismatched = sample("v7.0.0", "").replace("expanded_assets/v7", "expanded_assets/v6");
    let wrong_repo = sample("v5.0.0", "").replace("xiexiuyu-blip", "another-owner");
    let page = format!("<html><main><!--{decoy}--><script>{decoy}</script><div class='markdown-body'>{decoy}</div>{valid}{preview}{hidden_status}{mismatched}{wrong_repo}<a href='{ROOT}/tag/v4.0.0'>Release</a></main></html>");
    assert_eq!(web::candidates(page.as_bytes()).unwrap(), ["v2.3.4"]);
    for body in [
        format!("<main><a href='{ROOT}/tag/v9.0.0'>Release</a></main>"),
        format!("<main><div data-not-a-card='{decoy}'></div></main>"),
        format!("<main>{}", &decoy[..decoy.find("</section>").unwrap()]),
        format!("<main><section {} />", "示例".repeat(LIMIT / 3)),
    ] {
        assert!(web::candidates(body.as_bytes()).is_err());
    }
}

#[test]
fn independent_patch_can_be_newer_than_the_pinned_latest_even_under_rate_limit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("win.json");
    for pinned in ["v2.2.0", "v7.0.0-rc.1"] {
        let picked = tauri::async_runtime::block_on(check(&path, WIN, |q| {
            let mut r = Reply::default();
            match q.kind {
                Kind::List => r.code = 403,
                Kind::Latest => {
                    r.code = 302;
                    r.location = format!("{ROOT}/tag/{pinned}");
                }
                Kind::Releases => {
                    r.code = 200;
                    r.media = "text/html".into();
                    r.body = listing(&[("v2.2.1", ""), ("v2.2.0", "Latest")]);
                }
                Kind::Head => {
                    assert!(["2.2.0", "2.2.1"].iter().any(|v| q.url.as_str()
                        == format!("{ROOT}/download/v{v}/Fox-Stars-Lab_{v}_x64-setup.exe")));
                    r.code = 200;
                    r.media = "application/octet-stream".into();
                    r.size = Some(7);
                }
                Kind::Byte => panic!("已有非空附件证据"),
            }
            assert!(q.etag.is_none());
            ready(Ok(r))
        }))
        .unwrap()
        .unwrap();
        assert_eq!(picked.tag, "v2.2.1");
        assert!(!path.exists());
    }
}
