use super::*;
use serde_json::{json, Value};

const WIN: &str = "windows/x86_64";

fn list(rows: &[Value], etag: &str) -> Reply {
    Reply {
        code: 200,
        etag: etag.into(),
        body: serde_json::to_vec(rows).unwrap(),
        ..Default::default()
    }
}

fn others(first: usize, count: usize) -> Vec<Value> {
    (first..first + count)
        .map(|i| row(&format!("v3.0.{i}"), MAC))
        .collect()
}

fn unchanged() -> Reply {
    Reply {
        code: 304,
        ..Default::default()
    }
}

// 按顺序断言每次请求及其条件头；多取、少取、跳到响应提供的地址都失败。
fn scan(path: &Path, steps: Vec<(usize, Option<&str>, Reply)>) -> NoticeResult<Option<Pick>> {
    let steps = RefCell::new(steps.into_iter());
    let remaining = std::cell::Cell::new(LIMIT);
    let result = tauri::async_runtime::block_on(check(path, WIN, |q| {
        let (page, etag, reply) = steps.borrow_mut().next().expect("不应再发请求");
        let expected = if page == 1 {
            API.into()
        } else {
            format!("{API}&page={page}")
        };
        assert_eq!(q.kind, Kind::List);
        assert_eq!(q.url.as_str(), expected);
        assert_eq!(q.etag.as_deref(), etag);
        assert_eq!(q.body_limit, remaining.get(), "传输层也必须受剩余字节限制");
        remaining.set(remaining.get().saturating_sub(reply.body.len()));
        ready(Ok(reply))
    }));
    assert!(steps.into_inner().next().is_none(), "遗漏了应检查的发布页");
    result
}

#[test]
fn ten_mac_releases_then_windows_rejects_draft_and_forged_links_in_same_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut first = list(&others(10, 5), "");
    first.location = "https://elsewhere.invalid/?page=2".into();
    let mut draft = row("v9.0.0", WIN);
    draft["draft"] = true.into();
    let mut wrong_release = row("v8.0.0", WIN);
    wrong_release["html_url"] = "https://github.com/another/repo/releases/tag/v8.0.0".into();
    let mut wrong_asset = row("v7.0.0", WIN);
    wrong_asset["assets"][0]["browser_download_url"] =
        "https://github.com.evil.invalid/setup.exe".into();
    let mut valid = row("v2.4.6", WIN);
    valid["html_url"] = format!("{ROOT}/tag/v2.4.6").into();
    valid["assets"][0]["browser_download_url"] =
        format!("{ROOT}/download/v2.4.6/Fox-Stars-Lab_2.4.6_x64-setup.exe").into();
    let mixed = [draft, wrong_release, wrong_asset, valid, row("v2.4.1", WIN)];
    assert_eq!(
        scan(&dir.path().join("c"), vec![(1, None, list(&mixed, ""))])
            .unwrap()
            .unwrap()
            .tag,
        "v2.4.6"
    );
    let tail = list(&mixed, "");
    let pick = scan(
        &dir.path().join("c"),
        vec![
            (1, None, first),
            (2, None, list(&others(0, 5), "")),
            (3, None, tail),
        ],
    )
    .unwrap()
    .unwrap();
    assert_eq!(pick.tag, "v2.4.6");
}

#[test]
fn first_page_304_refetches_older_assets_including_removal_and_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache");
    let etag = "\"first\"";
    for (i, expected) in [Some("v2.2.7"), None, Some("v2.2.8")]
        .into_iter()
        .enumerate()
    {
        let (condition, first) = if i == 0 {
            (None, list(&others(0, 5), etag))
        } else {
            (Some(etag), unchanged())
        };
        let rows = expected
            .map(|tag| row(tag, WIN))
            .into_iter()
            .collect::<Vec<_>>();
        let pick = scan(
            &path,
            vec![(1, condition, first), (2, None, list(&rows, "\"tail\""))],
        )
        .unwrap();
        assert_eq!(pick.as_ref().map(|p| p.tag.as_str()), expected);
        let disk = fs::read_to_string(&path).unwrap();
        assert!(!disk.contains("v2.2.") && !disk.contains("tail"));
    }
}

#[test]
fn ambiguous_legacy_miss_is_refetched_and_a_short_miss_can_then_use_304() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache");
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "source": API, "platform": WIN, "etag": "\"legacy\"", "pick": null
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        scan(&path, vec![(1, None, list(&others(0, 4), "\"short\""))]).unwrap(),
        None
    );
    assert_eq!(
        scan(&path, vec![(1, Some("\"short\""), unchanged())]).unwrap(),
        None
    );
    // 历史首屏正命中仍可复用，不因格式升级丢失；平台、来源和非法标签仍不受信。
    let old = json!({"source": API, "platform": WIN, "etag": "\"old\"",
                     "pick": {"tag": "v2.1.0", "date": "2026-12-01"}});
    fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(
        scan(&path, vec![(1, Some("\"old\""), unchanged())])
            .unwrap()
            .unwrap()
            .tag,
        "v2.1.0"
    );
    for (key, value) in [
        ("source", json!(ROOT)),
        ("platform", json!(MAC)),
        ("pick", json!({"tag": "../v2.1.0", "date": "2026-12-01"})),
    ] {
        let mut invalid = old.clone();
        invalid[key] = value;
        fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert_eq!(scan(&path, vec![(1, None, list(&[], ""))]).unwrap(), None);
    }
}

#[test]
fn short_page_is_terminal_but_full_page_at_scan_limit_is_inconclusive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache");
    let mut hit = others(0, 4);
    hit.push(row("v2.4.2", WIN));
    // 满页已有本机包时也只发一次。
    assert_eq!(
        scan(&path, vec![(1, None, list(&hit, ""))])
            .unwrap()
            .unwrap()
            .tag,
        "v2.4.2"
    );
    for (last, expected) in [
        (list(&[], ""), Ok(None)),
        (list(&hit, ""), Ok(Some("v2.4.2"))),
        (list(&others(15, 5), ""), Err(ERROR)),
    ] {
        let mut steps = (1..4)
            .map(|n| (n, None, list(&others(n * 5, 5), "")))
            .collect::<Vec<_>>();
        steps.push((4, None, last));
        let result = scan(&path, steps);
        assert_eq!(
            result
                .as_ref()
                .map(|p| p.as_ref().map(|p| p.tag.as_str()))
                .map_err(|e| *e),
            expected
        );
    }
}

#[test]
fn list_bytes_are_shared_by_all_pages_even_with_a_valid_last_candidate() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache");
    let mut first = list(&others(0, 5), "");
    first.body.resize(LIMIT, b' ');
    assert_eq!(scan(&path, vec![(1, None, first)]), Err(ERROR));
    for excess in [0, 1] {
        let last = list(&[row("v2.3.4", WIN)], "");
        let mut first = list(&others(0, 5), "");
        first.body.resize(LIMIT - last.body.len() + excess, b' ');
        let result = scan(&path, vec![(1, None, first), (2, None, last)]);
        if excess == 0 {
            assert_eq!(result.unwrap().unwrap().tag, "v2.3.4");
        } else {
            assert_eq!(result, Err(ERROR));
        }
    }
}

#[test]
fn continuation_failure_never_becomes_a_miss_or_overwrites_a_valid_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache");
    let old = "\"old\"";
    scan(&path, vec![(1, None, list(&[row("v2.0.0", WIN)], old))]).unwrap();
    let before = fs::read(&path).unwrap();
    for last in [
        unchanged(),
        Reply {
            code: 500,
            ..Default::default()
        },
        Reply {
            code: 200,
            body: b"not an array".to_vec(),
            ..Default::default()
        },
    ] {
        assert_eq!(
            scan(
                &path,
                vec![
                    (1, Some(old), list(&others(0, 5), "\"changed\"")),
                    (2, None, last)
                ]
            ),
            Err(ERROR)
        );
        assert_eq!(fs::read(&path).unwrap(), before);
    }
}

#[test]
fn rate_limited_continuation_can_use_verified_web_pick_but_not_cache_it() {
    let dir = tempfile::tempdir().unwrap();
    for code in [403, 429] {
        let path = dir.path().join("cache");
        let calls = RefCell::new(Vec::new());
        let pick = tauri::async_runtime::block_on(check(&path, WIN, |q| {
            assert!(q.etag.is_none());
            calls.borrow_mut().push(q.kind);
            let r = match q.kind {
                Kind::List if q.url.as_str() == API => list(&others(0, 5), "\"one\""),
                Kind::List => {
                    assert_eq!(q.url.as_str(), format!("{API}&page=2"));
                    Reply {
                        code,
                        ..Default::default()
                    }
                }
                Kind::Latest => Reply {
                    code: 302,
                    location: format!("{ROOT}/tag/v2.4.7"),
                    ..Default::default()
                },
                Kind::Head => {
                    assert_eq!(
                        q.url.as_str(),
                        format!("{ROOT}/download/v2.4.7/Fox-Stars-Lab_2.4.7_x64-setup.exe")
                    );
                    Reply {
                        code: 200,
                        media: "application/octet-stream".into(),
                        size: Some(1),
                        ..Default::default()
                    }
                }
                Kind::Releases => Reply {
                    code: 503,
                    ..Default::default()
                },
                Kind::Byte => panic!("不需要 Range 请求"),
            };
            ready(Ok(r))
        }))
        .unwrap()
        .unwrap();
        assert_eq!(pick.tag, "v2.4.7");
        assert_eq!(
            *calls.borrow(),
            [
                Kind::List,
                Kind::List,
                Kind::Latest,
                Kind::Head,
                Kind::Releases
            ]
        );
        assert!(!path.exists(), "不能把回退提交为 API 检查的结果");
    }
}

#[test]
fn fallback_limit_is_inconclusive_but_short_web_list_still_works() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache");
    let entries = [
        ("v3.0.1", "Latest"),
        ("v3.0.2", ""),
        ("v3.0.3", ""),
        ("v3.0.4", ""),
        ("v3.0.5", ""),
    ];
    for (continuation, count, expected) in [
        (false, 4, Ok(None)),
        (false, 5, Err(ERROR)),
        (true, 1, Err(ERROR)),
    ] {
        let result = tauri::async_runtime::block_on(check(&path, WIN, |q| {
            let r = match q.kind {
                Kind::List if continuation && q.url.as_str() == API => list(&others(0, 5), ""),
                Kind::List => Reply {
                    code: 429,
                    ..Default::default()
                },
                Kind::Latest => Reply {
                    code: 302,
                    location: format!("{ROOT}/tag/v3.0.1"),
                    ..Default::default()
                },
                Kind::Head => Reply {
                    code: 404,
                    ..Default::default()
                },
                Kind::Releases => Reply {
                    code: 200,
                    media: "text/html".into(),
                    body: super::win01::listing(&entries[..count]),
                    ..Default::default()
                },
                Kind::Byte => panic!("404 不需要 Range"),
            };
            ready(Ok(r))
        }));
        assert_eq!(result, expected);
        assert!(!path.exists());
    }
}

#[test]
fn continuation_and_web_fallback_share_the_same_transfer_allowance() {
    let dir = tempfile::tempdir().unwrap();
    let listing = super::win01::listing(&[("v3.0.0", "Latest"), ("v2.4.1", "")]);
    for excess in [0, 1] {
        let result = tauri::async_runtime::block_on(check(&dir.path().join("c"), WIN, |q| {
            let r = match q.kind {
                Kind::List if q.url.as_str() == API => {
                    let mut first = list(&others(0, 5), "");
                    first.body.resize(LIMIT - listing.len() + excess, b' ');
                    first
                }
                Kind::List => Reply {
                    code: 403,
                    ..Default::default()
                },
                Kind::Latest => Reply {
                    code: 302,
                    location: format!("{ROOT}/tag/v3.0.0"),
                    ..Default::default()
                },
                Kind::Head if q.url.path().contains("/v3.0.0/") => Reply {
                    code: 404,
                    ..Default::default()
                },
                Kind::Releases => {
                    assert_eq!(q.body_limit, listing.len() - excess);
                    Reply {
                        code: 200,
                        media: "text/html".into(),
                        body: listing.clone(),
                        ..Default::default()
                    }
                }
                Kind::Head => Reply {
                    code: 200,
                    size: Some(1),
                    media: "application/octet-stream".into(),
                    ..Default::default()
                },
                Kind::Byte => panic!("HEAD 已有正长度"),
            };
            ready(Ok(r))
        }));
        if excess == 0 {
            assert_eq!(result.unwrap().unwrap().tag, "v2.4.1");
        } else {
            assert_eq!(result, Err(ERROR));
        }
    }
}
