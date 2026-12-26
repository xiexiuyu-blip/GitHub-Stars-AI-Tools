use super::*;
use crate::reading::{
    cache, scheduler,
    source::{self, SourceRef},
};

struct Docs(&'static str);
impl PublicApi for Docs {
    fn fetch(&self, path: &str, etag: Option<&str>) -> Result<HttpResponse, Failure> {
        let readme = path.contains("/readme?");
        let mut res = source::tests::Fake {
            name: "example/media-7".into(),
            private: self.0 == "private",
            text: "Public instructions".into(),
        }
        .fetch(path, etag)?;
        if readme {
            if self.0 == "404" {
                res.status = 404;
            }
        } else {
            let mut info: Value = serde_json::from_str(&res.body).unwrap();
            match self.0 {
                "500" => res.status = 500,
                "empty" => info["description"] = Value::Null,
                "changed" => info["id"] = json!(77),
                "malformed" => info["visibility"] = Value::Null,
                _ => {}
            }
            res.body = info.to_string();
        }
        Ok(res)
    }
}
fn create(p: &Path, account: Option<&str>, name: &str) -> (Request, Channel) {
    let req = Request {
        op: "save".into(),
        source: "github".into(),
        name: name.into(),
        account_id: account.map(String::from),
        rules: Some(Rules {
            keywords: vec!["media".into()],
            exclude_keywords: vec!["paper".into()],
            ..Default::default()
        }),
        confirmed: true,
        ..Default::default()
    };
    let run = |r| {
        execute(p, r, generation(), Some(&Feed::default()))
            .unwrap()
            .channels
            .pop()
            .unwrap()
    };
    let ch = run(req.clone());
    let mut refresh = Request {
        op: "refresh".into(),
        id: Some(ch.id),
        revision: Some(ch.revision),
        ..req
    };
    let fresh = run(refresh.clone());
    assert_eq!(fresh.items.len(), 20);
    refresh.revision = Some(fresh.revision);
    (refresh, fresh)
}
fn reference() -> SourceRef {
    SourceRef {
        full_name: "example/media-7".into(),
        repo_id: Some("7".into()),
        description_only: false,
        cached_only: false,
        active_only: false,
    }
}
fn connect(p: &Path, id: &str) {
    open_db(p).unwrap().execute_batch(&format!("BEGIN;
      UPDATE github_accounts SET connection_status='disconnected',updated_at='2025-01-01';
      INSERT INTO github_accounts(id,login,token_ref,updated_at,connection_status) VALUES('{id}','test-{id}','fixture','2099-01-01','connected')
      ON CONFLICT(id) DO UPDATE SET connection_status='connected',updated_at=excluded.updated_at;COMMIT;")).unwrap();
}
fn scenario(mode: &'static str) {
    let dir = Dir::new();
    let p = dir.path();
    let (refresh, a) = create(p, None, "音频");
    let (_, b) = create(p, None, "第二组");
    connect(p, "81");
    let (_, c) = create(p, Some("81"), "账号一");
    connect(p, "82");
    let (_, d) = create(p, Some("82"), "账号二");
    let revoked = matches!(mode, "private" | "changed");
    // 同一项目既可能只有名称，也可能以重命名前的稳定 ID 留在另一组。
    let db = open_db(p).unwrap();
    db.execute_batch("BEGIN;
      UPDATE discover_channel_snapshots SET items_json=json_set(items_json,'$[6].repoId','','$[6].fullName','EXAMPLE/media-7','$[6].htmlUrl','https://github.com/EXAMPLE/media-7') WHERE channel_id=(SELECT id FROM discover_channels WHERE name='第二组');
      UPDATE discover_channel_snapshots SET items_json=json_set(items_json,'$[6].fullName','old/media-7','$[6].htmlUrl','https://github.com/old/media-7') WHERE channel_id=(SELECT id FROM discover_channels WHERE name='账号一');
      INSERT INTO discover_feed_items(feed_key,rank,full_name,html_url,fetched_at) VALUES('feed',1,'example/media-7','https://github.com/example/media-7','2026-01-01');
      COMMIT;").unwrap();
    let r = reference();
    let saved = cache::load(p, &r, Some(&Docs("ok")), generation()).unwrap();
    let seg = &saved.layout.segments[0];
    cache::save(p, &saved, &seg.hash, r#"["公开说明"]"#).unwrap();
    let description = SourceRef {
        description_only: true,
        ..r.clone()
    };
    let short = cache::load(p, &description, Some(&Docs("ok")), generation()).unwrap();
    drop(db);
    let failed = cache::load(
        p,
        if mode == "empty" { &description } else { &r },
        Some(&Docs(mode)),
        generation(),
    );
    assert!(failed.is_err());
    let list = |id: Option<&str>| {
        if let Some(owner) = id {
            connect(p, owner);
        }
        execute(
            p,
            Request {
                op: "list".into(),
                account_id: id.map(String::from),
                ..Default::default()
            },
            generation(),
            None,
        )
        .unwrap()
        .channels
    };
    let local = list(None);
    let actual: Vec<_> = local
        .into_iter()
        .chain(list(Some("81")))
        .chain(list(Some("82")))
        .collect();
    assert_eq!(actual.len(), 4);
    for (index, (before, after)) in [a, b, c, d].iter().zip(&actual).enumerate() {
        assert_eq!(
            (
                &after.id,
                &after.name,
                after.position,
                &after.rules,
                after.captured_at,
                after.page
            ),
            (
                &before.id,
                &before.name,
                before.position,
                &before.rules,
                before.captured_at,
                before.page
            )
        );
        let unaffected = |ch: &Channel| {
            ch.items
                .iter()
                .filter(|x| !x.full_name.ends_with("/media-7"))
                .map(|x| json!(x))
                .collect::<Vec<_>>()
        };
        assert!(
            unaffected(after) == unaffected(before),
            "{mode} {index} unaffected {}/19",
            unaffected(after).len()
        );
        assert_eq!(after.items.len(), if revoked { 19 } else { 20 });
        if !revoked {
            assert!(after.items[6].full_name.ends_with("/media-7"))
        }
    }
    let db = open_db(p).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM discover_feed_items", [], |r| r
            .get::<_, usize>(0))
            .unwrap(),
        usize::from(!revoked)
    );
    assert_eq!(
        db.query_row("SELECT count(*) FROM ai_spend_requests", [], |r| r
            .get::<_, usize>(0))
            .unwrap(),
        0
    );
    let kept = !revoked && mode != "404";
    let offline = |r: &SourceRef| {
        cache::load(
            p,
            &SourceRef {
                cached_only: true,
                ..r.clone()
            },
            None,
            generation(),
        )
    };
    assert_eq!(offline(&r).is_ok(), kept);
    assert_eq!(offline(&description).is_ok(), !revoked && mode != "empty");
    if kept {
        assert_eq!(
            cache::get(&db, &saved.source, &seg.hash)
                .unwrap()
                .as_deref(),
            Some(r#"["公开说明"]"#)
        );
    } else {
        assert_eq!(
            db.query_row("SELECT count(*) FROM reading_translations", [], |r| r
                .get::<_, usize>(0))
                .unwrap(),
            0
        );
    }
    if revoked {
        assert!(source::require(p, &short.document_id, &short.source.revision).is_err());
        assert!(execute(p, refresh, generation(), Some(&Feed::default())).is_err());
        connect(p, "82");
        let new = cache::load(p, &r, Some(&Docs("ok")), generation()).unwrap();
        assert_eq!(new.source.revision, saved.source.revision);
        assert!(source::require(p, &saved.document_id, &saved.source.revision).is_err());
        assert!(cache::save(p, &saved, &seg.hash, "[]").is_err());
    } else if kept {
        connect(p, "82");
        let model = scheduler::tests::Stub::default();
        let request=serde_json::from_value(json!({"items":[{"documentId":saved.document_id,"revision":saved.source.revision,"segmentId":seg.id}],"lang":"zh","confirmed":true,"refresh":true,"confirmRefresh":true,"requestId":"review-failure"})).unwrap();
        let response = scheduler::read(
            p,
            request,
            &Docs(if mode == "empty" { "500" } else { mode }),
            &model,
        )
        .unwrap();
        assert_eq!(json!(response)[0]["state"], "failed");
        assert_eq!(model.calls.load(Ordering::SeqCst), 0);
    }
}
#[test]
fn server_error() {
    scenario("500")
}
#[test]
fn missing_readme() {
    scenario("404")
}
#[test]
fn empty_description() {
    scenario("empty")
}
#[test]
fn private() {
    scenario("private")
}
#[test]
fn changed_identity() {
    scenario("changed")
}
#[test]
fn unverified() {
    scenario("malformed")
}

struct Late<'a>(&'a Path);
impl Api for Late<'_> {
    fn identity(&self) -> &str {
        "late-refresh"
    }
    fn authenticated(&self) -> bool {
        false
    }
    fn remaining(&self, _: Resource) -> Option<u32> {
        None
    }
}
impl PublicApi for Late<'_> {
    fn fetch(&self, path: &str, etag: Option<&str>) -> Result<HttpResponse, Failure> {
        let response = Feed::default().fetch(path, etag)?;
        assert!(cache::load(self.0, &reference(), Some(&Docs("private")), generation()).is_err());
        Ok(response)
    }
}
#[test]
fn late_preview_and_refresh_cannot_republish() {
    let d = Dir::new();
    let p = d.path();
    let (refresh, _) = create(p, None, "公开项目");
    let preview = Request {
        op: "preview".into(),
        ..refresh.clone()
    };
    assert!(execute(p, preview, generation(), Some(&Late(p))).is_err());
    let mut second = refresh.clone();
    second.revision = Some(refresh.revision.unwrap() + 1);
    assert!(execute(p, second, generation(), Some(&Late(p))).is_err());
    let read = execute(
        p,
        Request {
            op: "list".into(),
            ..Default::default()
        },
        generation(),
        None,
    )
    .unwrap();
    assert_eq!(read.channels[0].items.len(), 19);
    assert!(read.channels[0].items.iter().all(|r| r.repo_id != "7"));
}
#[test]
fn invalid_reference_cannot_clear_another_name() {
    let d = Dir::new();
    let p = d.path();
    let saved = cache::load(p, &reference(), Some(&Docs("ok")), generation()).unwrap();
    let fake = SourceRef {
        full_name: "other/name".into(),
        ..reference()
    };
    assert!(cache::load(p, &fake, Some(&Docs("private")), generation()).is_err());
    assert!(source::require(p, &saved.document_id, &saved.source.revision).is_ok());
}
mod concurrent;
