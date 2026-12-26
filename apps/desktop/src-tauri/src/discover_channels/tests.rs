use super::*;
use crate::{
    reading::network::{Failure, PublicApi, Resource},
    spend_guard::testing::Dir,
    web_fetch::HttpResponse,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
#[derive(Default)]
pub(crate) struct Feed(pub AtomicUsize);
impl Api for Feed {
    fn identity(&self) -> &str {
        "channel-test"
    }
    fn remaining(&self, _: Resource) -> Option<u32> {
        None
    }
    fn authenticated(&self) -> bool {
        false
    }
}
impl PublicApi for Feed {
    fn fetch(&self, path: &str, _: Option<&str>) -> Result<HttpResponse, Failure> {
        assert!(
            path.starts_with("/search/repositories?q=")
                && path.contains("is%3Apublic")
                && !path.contains("private")
        );
        self.0.fetch_add(1, Ordering::SeqCst);
        let items=(1..=22).map(|i|json!({"full_name":format!("example/media-{i}"),"private":i==21,"visibility":"public","id":i,"language":"Rust","description":if i==22{"paper"}else{"Audio software"}})).collect::<Vec<_>>();
        Ok(HttpResponse {
            status: 200,
            headers: vec![],
            body: json!({"items":items}).to_string(),
        })
    }
}
#[test]
fn offline_account_order_edit_clear_delete_and_reject_old_write() {
    let dir = Dir::new();
    let db = open_db(dir.path()).unwrap();
    let feed = Feed::default();
    let run = |r: Request| execute(dir.path(), r, generation(), Some(&feed));
    let mut req = Request {
        name: "音频".into(),
        op: "save".into(),
        source: "github".into(),
        rules: Some(Rules {
            keywords: vec!["media".into()],
            exclude_keywords: vec!["paper".into()],
            ..Default::default()
        }),
        confirmed: true,
        ..Default::default()
    };
    let first = run(req.clone()).unwrap();
    req.name = "第二组".into();
    let mut next = run(req.clone()).unwrap().channels.remove(1);
    assert_eq!(feed.0.load(Ordering::SeqCst), 0);
    let op = |s: &str, c: &Channel| Request {
        op: s.into(),
        id: Some(c.id.clone()),
        revision: Some(c.revision),
        ..req.clone()
    };
    next = run(op("up", &next)).unwrap().channels.remove(0);
    assert_eq!(next.name, "第二组");
    let refreshed = run(op("refresh", &next)).unwrap().channels.remove(0);
    assert_eq!(refreshed.items.len(), 20);
    assert!(run(op("clear", &next)).is_err());
    let read = || {
        execute(
            dir.path(),
            Request {
                op: "list".into(),
                ..Default::default()
            },
            generation(),
            None,
        )
        .unwrap()
        .channels
    };
    assert_eq!(read()[0].items.len(), 20);
    let mut rename = op("save", &refreshed);
    rename.name = "改名".into();
    let renamed = run(rename).unwrap().channels.remove(0);
    assert_eq!(renamed.items.len(), 20);
    let cleared = run(op("clear", &renamed)).unwrap().channels;
    assert_eq!(cleared.len(), 2);
    assert!(cleared[0].items.is_empty());
    let mut edit = op("save", &cleared[0]);
    edit.rules.as_mut().unwrap().target_os = "windows".into();
    let edited = run(edit).unwrap().channels.remove(0);
    assert_eq!(edited.rules.target_os, "windows");
    assert_eq!(
        run(op("delete", &edited)).unwrap().channels[0].id,
        first.channels[0].id
    );
    db.execute_batch("BEGIN;INSERT INTO github_accounts(id,login,token_ref,updated_at) VALUES('8','acct','fixture','2099-01-01');COMMIT;").unwrap();
    let account = Request {
        account_id: Some("8".into()),
        ..req.clone()
    };
    let saved = run(account.clone()).unwrap();
    assert_eq!(saved.channels.len(), 1);
    assert_ne!(read()[0].id, saved.channels[0].id);
    assert!(run(op("delete", &saved.channels[0])).is_err());
    db.execute_batch("BEGIN;UPDATE github_accounts SET connection_status='disconnected';COMMIT;")
        .unwrap();
    assert!(run(account).is_err());
    assert_eq!(read().len(), 1);
    assert_eq!(feed.0.load(Ordering::SeqCst), 1);
    assert_eq!(
        db.query_row("SELECT count(*) FROM ai_spend_requests", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        0
    )
}
pub fn mock_draft() -> Value {
    json!({"suggested_name":"本地音频","keywords":["media","audio"],"language":"rust","target_os":"","form_hint":"app","pushed_within_days":0,"exclude_keywords":["paper"],"unsupported_clauses":["准确率最高"]})
}
#[test]
fn reject_raw_queries_and_draft_injection_recalculate_relative_window() {
    let mut v = mock_draft();
    let draft = rules::parse(&v.to_string()).unwrap();
    assert_eq!(draft.notes, ["准确率最高"]);
    v["ignore"] = json!(true);
    assert!(rules::parse(&v.to_string()).is_err());
    let mut rule = draft.rules;
    rule.pushed_within_days = 30;
    let a = rule.query(1_790_000_000).unwrap();
    assert_ne!(a, rule.query(1_790_100_000).unwrap());
    assert!(a.contains("pushed:>=") && !a.contains("created:"));
    for bad in ["is:private", "x OR y", "created:2026", "-fork"] {
        rule.keywords = vec![bad.into()];
        assert!(rule.query(0).is_err())
    }
    assert!(serde_json::from_value::<Request>(json!({"op":"save","unknown":true})).is_err());
    assert!(Request {
        op: "publish".into(),
        confirmed: true,
        ..Default::default()
    }
    .validate()
    .is_err());
}
pub(crate) fn browser(path: &Path, args: Value) -> Result<Value, String> {
    let r: Request = serde_json::from_value(args["request"].clone()).map_err(|_| INVALID)?;
    r.validate()?;
    if r.op == "draft" {
        return Ok(json!({"draft":rules::parse(&mock_draft().to_string())?}));
    }
    if args["offline"] == true && matches!(r.op.as_str(), "preview" | "refresh") {
        return Err("网络不可用".into());
    }
    Ok(json!(execute(
        path,
        r,
        generation(),
        Some(&Feed::default())
    )?))
}

mod revocation;
