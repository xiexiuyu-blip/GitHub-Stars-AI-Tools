use super::*;
use crate::discover::ownership::{marks, Key};
use serde_json::{json, Value};

fn request(name: &str, id: Option<&str>) -> Draft {
    let url = format!("https://github.com/{name}");
    let t = candidates::target(capture::source_url_link(&url).unwrap());
    serde_json::from_value(json!({
        "requestId":format!("discover-{}",t.id), "title":name, "channel":"发现",
        "body":url, "selected":[t.id], "githubRepositoryId":id
    }))
    .unwrap()
}

fn mark(c: &Connection, name: &str, id: &str) -> Value {
    let key = Key {
        full_name: name.into(),
        repo_id: Some(id.into()),
    };
    json!(marks(c, vec![key]).unwrap().remove(0))
}

#[test]
fn d231_discovery_rename_preserves_archived_source_and_origin_until_explicit_restore() {
    let lab = lab();
    let p = lab.0.join("test.db");
    let old = request("fox/original", Some("42"));
    let first = store::save_with_state(&p, &old).unwrap();
    assert!(!first.archived && !first.duplicate);
    let mut edit = request("fox/original", None);
    edit.request_id = "edit-note".into();
    edit.source_id = Some(first.id.clone());
    edit.selected.clear();
    edit.revision = 1;
    edit.note = "自己记下的用途".into();
    store::save(&p, &edit).unwrap();
    store::archive(&p, &first.id, true).unwrap();
    let new = request("new-owner/renamed", Some("42"));
    let retry = store::save_with_state(&p, &new).unwrap();
    println!(
        "discovery first={} retry={} duplicate={} archived={}",
        first.id, retry.id, retry.duplicate, retry.archived
    );
    assert_eq!(first.id, retry.id);
    assert!(retry.archived && retry.duplicate);
    assert!(store::list(&p, "", false, 0).unwrap().is_empty());
    let c = v2_ops::open_db(&p).unwrap();
    let archived = mark(&c, "new-owner/renamed", "42");
    assert_eq!(archived["local"], false);
    assert!(archived["localId"].is_null());
    store::archive(&p, &first.id, false).unwrap();
    let found = store::save_with_state(&p, &new).unwrap();
    assert_eq!(found.id, first.id);
    assert!(found.duplicate && !found.archived);
    let row = store::one(&p, &first.id).unwrap();
    assert_eq!(row.note, "自己记下的用途");
    assert_eq!(row.body, old.body);
    assert_eq!(row.title, old.title);
    assert_eq!(row.project_urls, [old.body]);
    assert_eq!(row.targets.len(), 1);
    assert!(row.targets[0].repository_id.is_none());
    let saved = mark(&c, "new-owner/renamed", "42");
    println!("discovery marks={saved}");
    assert_eq!(saved["localId"], first.id);
    assert_eq!(saved["local"], true);
    assert_eq!(c.query_row("SELECT (SELECT count(*) FROM repositories)+(SELECT count(*) FROM inbox_items)+(SELECT count(*) FROM github_accounts)",[],|r|r.get::<_,i64>(0)).unwrap(),0);
}

#[test]
fn d231_discovery_owner_transfer_and_different_skills_do_not_alias() {
    let lab = lab();
    let p = lab.0.join("test.db");
    let first = store::save(&p, &request("owner/tool", Some("72"))).unwrap();
    assert!(store::save(&p, &request("owner/tool", Some("73"))).is_err());
    let separate = store::save(&p, &request("other/tool", Some("73"))).unwrap();
    assert_ne!(first, separate);
    let mut c = v2_ops::open_db(&p).unwrap();
    let wrong = mark(&c, "owner/tool", "99");
    assert_eq!(wrong["local"], false);
    assert!(wrong["localId"].is_null());
    assert_eq!(mark(&c, "owner/tool", "72")["localId"], first);
    assert_eq!(mark(&c, "other/tool", "73")["localId"], separate);
    let original = request("owner/tool", Some("72"));
    let tx = c.transaction().unwrap();
    assert!(confirm_project(&tx, &original.selected[0], &original.body, "99").is_err());
    drop(tx);
    let mut ids = Vec::new();
    for name in ["a", "b"] {
        let mut bad = request(&format!("owner/tool/blob/main/{name}/SKILL.md"), Some("72"));
        assert!(store::save(&p, &bad).is_err());
        bad = request(&format!("owner/tool/blob/main/{name}/SKILL.md"), None);
        ids.push(store::save(&p, &bad).unwrap());
    }
    assert_ne!(ids[0], ids[1]);
    assert!(!ids.contains(&first));
    assert_eq!(store::list(&p, "", false, 0).unwrap().len(), 4);
}

#[test]
fn d231_discovery_only_replays_canonical_requests_and_no_unproven_legacy_id() {
    let lab = lab();
    let p = lab.0.join("test.db");
    let old = request("first/old", None);
    let original = store::save(&p, &old).unwrap();
    assert_eq!(store::save(&p, &old).unwrap(), original);
    let error = store::save(&p, &request("first/old", Some("55"))).unwrap_err();
    assert!(
        error.contains("身份") && error.contains("收集") && error.contains("核对"),
        "{error}"
    );
    assert!(!error.contains("重试") && !error.contains("重新保存"));
    assert_eq!(store::one(&p, &original).unwrap().body, old.body);
    assert_eq!(store::list(&p, "", false, 0).unwrap().len(), 1);
    let mut c = v2_ops::open_db(&p).unwrap();
    assert!(mark(&c, "first/old", "55")["localId"].is_null());
    let tx = c.transaction().unwrap();
    confirm_project(&tx, &old.selected[0], &old.body, "55").unwrap();
    tx.commit().unwrap();
    let moved = request("owner/renamed", Some("55"));
    assert_eq!(store::save(&p, &moved).unwrap(), original);
    assert_eq!(mark(&c, "owner/renamed", "55")["localId"], original);
    let edits: &[fn(&mut Draft)] = &[
        |d| d.title = "额外标题".into(),
        |d| d.body.push_str(" 无关内容"),
        |d| d.note = "其他备注".into(),
        |d| d.source_url = "https://example.org".into(),
        |d| d.channel = "其他".into(),
        |d| d.revision = 1,
        |d| d.read_later = true,
        |d| d.preview_stamps = Some(Default::default()),
        |d| d.source_id = Some("other".into()),
        |d| d.selected.push(d.selected[0].clone()),
        |d| d.selected.clear(),
        |d| d.selected[0] = "wrong".into(),
        |d| d.request_id = "discover-not-the-target".into(),
    ];
    for (i, edit) in edits.iter().enumerate() {
        let mut d = request("other/alias", Some("55"));
        edit(&mut d);
        assert!(store::save(&p, &d).is_err(), "未拦截请求变化 {i}");
    }
    for value in [
        "",
        "00",
        "0",
        "055",
        "-3",
        "1:55",
        "55.0",
        "18446744073709551616",
    ] {
        assert!(store::save(&p, &request("other/alias", Some(value))).is_err());
    }
    assert_eq!(store::list(&p, "", false, 0).unwrap().len(), 1);
}

#[test]
fn d231_discovery_rejects_old_receipt_key_collisions_and_unrelated_payloads() {
    let lab = lab();
    let p = lab.0.join("test.db");
    let c = v2_ops::open_db(&p).unwrap();
    let other = store::save(&p, &draft("unrelated")).unwrap();
    c.execute("INSERT INTO local_receipts(request_id,source_id,digest) VALUES('discover-github/41',?1,'another-request')",[other]).unwrap();
    assert!(store::save(&p, &request("owner/tool", Some("41"))).is_err());
    assert!(mark(&c, "owner/tool", "41")["localId"].is_null());
    let mut old = request("owner/original", None);
    old.note = "另一个请求的内容".into();
    let saved = store::save(&p, &old).unwrap();
    let tx = c.unchecked_transaction().unwrap();
    confirm_project(&tx, &old.selected[0], &old.body, "50").unwrap();
    tx.commit().unwrap();
    assert!(store::save(&p, &request("owner/renamed", Some("50"))).is_err());
    assert_eq!(store::one(&p, &saved).unwrap().note, old.note);
    assert_eq!(store::list(&p, "", false, 0).unwrap().len(), 2);
}
