use super::*;
use std::{cell::RefCell, future::ready};
mod followup_cases;
mod pagination;
mod win01;
const MAC: &str = "macos/aarch64";
fn select(bytes: &[u8], platform: &str) -> NoticeResult<Option<Pick>> {
    pages::parse(bytes, platform, 1).map(|(pick, _)| pick)
}

async fn fallback<F, T>(platform: &str, get: &F) -> NoticeResult<Option<Pick>>
where
    F: Fn(Query) -> T,
    T: Future<Output = NoticeResult<Reply>>,
{
    web::fallback(
        platform,
        &mut Requests::new(get),
        &mut followup::Reporter::default(),
    )
    .await
}

fn row(tag: &str, platform: &str) -> serde_json::Value {
    serde_json::json!({"tag_name":tag,"draft":false,"prerelease":false,"published_at":"2026-12-01T12:00:00Z","assets":[{"state":"uploaded","size":9,"name":filename(platform,tag)}]})
}
#[test]
fn choose_platform_and_revalidate_cache() {
    let win = "windows/x86_64";
    let mut bad = row("v4.0.0", MAC);
    bad["assets"][0]["size"] = 0.into();
    let mut draft = row("v5.0.0", MAC);
    draft["draft"] = true.into();
    let body = serde_json::to_vec(&[
        row("v3.1.0", win),
        row("2.2.1", MAC),
        bad,
        draft,
        row("v2.2.0", MAC),
        row("v8.0.0", MAC),
    ])
    .unwrap();
    assert_eq!(select(&body, win).unwrap().unwrap().tag, "v3.1.0");
    assert!(stable("vv2.2.0").is_none() && stable("2.2.0-fox.1").is_none());
    assert!(
        version("2.2.0") > version("2.2.0-fox.10")
            && version("2.2.0-fox.10") > version("2.2.0-fox.9")
    );
    let path = std::env::temp_dir().join(format!("notice-{}-cache.json", std::process::id()));
    std::fs::write(&path, b"broken").unwrap();
    tauri::async_runtime::block_on(async {
        let first = check(&path, MAC, |q| {
            assert_eq!(q.etag, None);
            ready(Ok(Reply {
                code: 200,
                body: body.clone(),
                etag: "\"one\"".into(),
                ..Default::default()
            }))
        })
        .await
        .unwrap();
        assert_eq!(first.as_ref().unwrap().tag, "2.2.1");
        assert!(load(&path, win).is_none());
        assert_eq!(
            check(&path, MAC, |q| {
                assert_eq!(q.etag.as_deref(), Some("\"one\""));
                ready(Ok(Reply {
                    code: 304,
                    ..Default::default()
                }))
            })
            .await
            .unwrap(),
            first
        );
        std::fs::remove_file(&path).unwrap();
        let calls = std::cell::Cell::new(0);
        assert_eq!(
            check(&path, MAC, |q| {
                assert!(q.etag.is_none());
                calls.set(calls.get() + 1);
                ready(Ok(Reply {
                    code: if calls.get() == 1 { 304 } else { 200 },
                    body: body.clone(),
                    ..Default::default()
                }))
            })
            .await
            .unwrap(),
            first
        );
        assert_eq!(calls.get(), 2);
    });
}
#[test]
fn changed_etag_replaces_pick_without_saving_private_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.json");
    for (previous, etag, tag) in [
        (None, "\"one\"", "v2.2.0"),
        (Some("\"one\""), "\"two\"", "v2.2.1"),
    ] {
        let mut release = row(tag, MAC);
        release["body"] = "/fixture/private-notes".into();
        release["author"] = serde_json::json!({"login": "fixture-author"});
        release["assets"][0]["browser_download_url"] = "https://example.invalid/private".into();
        let picked = tauri::async_runtime::block_on(check(&path, MAC, |q| {
            assert_eq!(q.url.as_str(), API);
            assert_eq!(q.etag.as_deref(), previous);
            ready(Ok(Reply {
                code: 200,
                body: serde_json::to_vec(&[&release]).unwrap(),
                etag: etag.into(),
                ..Default::default()
            }))
        }))
        .unwrap()
        .unwrap();
        assert_eq!(picked.tag, tag);
        let cached: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            cached,
            serde_json::json!({
                "source": API, "platform": MAC, "etag": etag,
                "pick": {"tag": tag, "date": "2026-12-01"}
            })
        );
    }
}

#[test]
fn fallback_matrix() {
    for (code, cdn, use_range) in [
        (403, "", false),
        (429, "objects.githubusercontent.com", true),
        (0, "release-assets.githubusercontent.com", false),
    ] {
        let calls = RefCell::new(vec![]);
        let path = std::env::temp_dir().join(format!("notice-{}-missing", std::process::id()));
        let pick = tauri::async_runtime::block_on(check(&path, MAC, |q| {
            calls.borrow_mut().push(q.kind);
            let mut r = Reply::default();
            match q.kind {
                Kind::List => {
                    assert_eq!(q.url.as_str(), API);
                    if code == 0 {
                        return ready(Err(ERROR));
                    }
                    r.code = code
                }
                Kind::Latest => {
                    r.code = 302;
                    r.location = format!("{ROOT}/tag/v2.2.0");
                }
                _ if !cdn.is_empty() && q.url.domain() == Some("github.com") => {
                    r.code = 302;
                    r.location = format!("https://{cdn}/assets/file");
                }
                Kind::Head if use_range => r.code = 405,
                _ => {
                    r.media = "application/octet-stream".into();
                    r.code = if use_range { 206 } else { 200 };
                    r.size = Some(9);
                    r.range = "bytes 0-0/9".into();
                    r.body = vec![1];
                }
            }
            ready(Ok(r))
        }))
        .unwrap()
        .unwrap();
        assert_eq!(pick.tag, "v2.2.0");
        assert_eq!(
            calls.borrow().iter().filter(|&&k| k == Kind::List).count(),
            1
        );
    }
}
#[test]
fn deny_bad_jumps_and_empty_assets() {
    for (loc, status, media) in [
        (
            "https://objects.githubusercontent.com.evil.invalid/a",
            302,
            "",
        ),
        ("https://objects.githubusercontent.com:444/a", 302, ""),
        ("https://u@objects.githubusercontent.com/a", 302, ""),
        ("http://objects.githubusercontent.com/a", 302, ""),
        ("", 200, "text/html"),
        ("", 200, "application/octet-stream"),
        ("", 206, "application/octet-stream"),
    ] {
        let bad = tauri::async_runtime::block_on(fallback(MAC, &|q| {
            let r = if q.kind == Kind::Latest {
                Reply {
                    code: 302,
                    location: format!("{ROOT}/tag/v2.2.1"),
                    ..Default::default()
                }
            } else {
                assert_eq!(q.url.domain(), Some("github.com"));
                Reply {
                    code: status,
                    location: loc.into(),
                    size: Some(if media == "text/html" { 77 } else { 0 }),
                    media: media.into(),
                    ..Default::default()
                }
            };
            ready(Ok(r))
        }));
        assert!(bad.is_err());
    }
}

#[test]
fn reject_wrong_release_and_invalid_range() {
    for case in [
        "other", "timeout", "html", "zero", "wrong", "short", "ignored",
    ] {
        assert!(tauri::async_runtime::block_on(fallback(MAC, &|q| {
            let mut r = Reply::default();
            match q.kind {
                Kind::Latest => {
                    r.code = 302;
                    r.location = if case == "other" {
                        "https://github.com/elsewhere/demo/releases/tag/v3.0.0".into()
                    } else {
                        format!("{ROOT}/tag/v3.0.0")
                    };
                }
                Kind::Head => {
                    assert_ne!(case, "other");
                    if case == "timeout" {
                        return ready(Err(ERROR));
                    }
                    r.code = 405;
                }
                Kind::Byte => {
                    r.code = if case == "ignored" { 200 } else { 206 };
                    r.media = if case == "html" {
                        "text/html"
                    } else {
                        "application/octet-stream"
                    }
                    .into();
                    r.range = match case {
                        "zero" => "bytes 0-0/0",
                        "wrong" => "bytes 1-2/7",
                        _ => "bytes 0-0/7",
                    }
                    .into();
                    if case != "short" {
                        r.body.push(7);
                    }
                }
                _ => panic!(),
            }
            ready(Ok(r))
        }))
        .is_err());
    }
}
