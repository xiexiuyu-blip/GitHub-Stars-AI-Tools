use super::*;
mod browser;
mod discovery;
use crate::db::migrations;
fn draft(key: &str) -> Draft {
    Draft {
        request_id: key.into(),
        title: "示例标题".into(),
        body: "推荐\nhttps://github.com/fox/canonical".into(),
        channel: "群聊".into(),
        note: "本机对账".into(),
        ..Default::default()
    }
}
pub(crate) fn seed_for_restore(path: &Path) {
    seed_project(path, "test", "canonical");
}
pub(crate) fn seed_project(path: &Path, key: &str, name: &str) {
    let mut d = draft(key);
    d.body = d.body.replace("canonical", name);
    if key != "test" {
        // 模拟多篇内容相同的独立原帖，改名后原地址也须保留。
        d.source_url = format!("https://example.org/posts/{key}");
        d.note.push_str(key);
    }
    d.selected.push(
        candidates::preview(&v2_ops::open_db(path).unwrap(), &d)
            .unwrap()
            .remove(0)
            .id,
    );
    store::save(path, &d).unwrap();
}
pub(crate) fn check_restored(path: &Path) {
    let rows = store::list(path, "本机对账", false, 0).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].targets.len(), 1);
    assert_eq!(rows[0].body, draft("test").body);
    seed_for_restore(path);
    assert_eq!(store::list(path, "示例标题", false, 0).unwrap().len(), 1);
}
struct Lab(std::path::PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn lab() -> Lab {
    let dir = std::env::temp_dir().join(format!(
        "local-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir(&dir).unwrap();
    let lab = Lab(dir);
    migrations::migrate_database(&lab.0.join("test.db")).unwrap();
    lab
}
#[test]
fn two_posts_five_targets_and_atomic_retry() {
    let lab = lab();
    let p = lab.0.join("test.db");
    let c = v2_ops::open_db(&p).unwrap();
    let mut d = draft("first");
    d.source_url = "https://x.com/demo/status/123456".into();
    d.body.push_str("\nhttps://github.com/fox/canonical/blob/main/a/SKILL.md\nhttps://raw.githubusercontent.com/fox/canonical/main/a/SKILL.md\nhttps://github.com/fox/canonical/blob/main/b/SKILL.md\nhttps://github.com/fox/canonical/blob/main/a.md\nhttps://example.org/doc\nhttps://example.org/no");
    let rows = candidates::preview(&c, &d).unwrap();
    assert_eq!(rows.len(), 6);
    d.selected = rows.into_iter().take(5).map(|t| t.id).collect();
    c.execute_batch("CREATE TRIGGER stop BEFORE INSERT ON local_origins WHEN (SELECT count(*) FROM local_origins)=2 BEGIN SELECT raise(ABORT,'stop'); END;").unwrap();
    assert!(store::save(&p, &d).is_err());
    for table in [
        "local_captures",
        "local_origins",
        "local_targets",
        "local_receipts",
        "github_accounts",
        "ai_jobs",
    ] {
        assert_eq!(
            c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    c.execute_batch("DROP TRIGGER stop").unwrap();
    let id = store::save(&p, &d).unwrap();
    assert_eq!(store::save(&p, &d).unwrap(), id);
    d.note.push('变');
    assert!(store::save(&p, &d).is_err());
    seed_for_restore(&p);
    let rows = store::list(&p, "canonical", false, 0).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].targets[0].origins, 2);
    assert_eq!(rows[1].targets.len(), 5);
    assert_eq!(
        rows[1].targets.iter().filter(|t| t.kind == "Skill").count(),
        2
    );
    assert_eq!(rows[1].platform, "x");
    assert_eq!(
        c.query_row("SELECT count(*) FROM local_targets", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        5
    );
    store::archive(&p, &id, true).unwrap();
    assert_eq!(store::list(&p, "群聊", true, 0).unwrap()[0].body, d.body);
    store::archive(&p, &id, false).unwrap();
}
#[test]
fn local_owner_survives_disconnect_and_account_change() {
    let lab = lab();
    let p = lab.0.join("test.db");
    let mut d = draft("local");
    d.body = "纯文字\n第二行".into();
    let id = store::save(&p, &d).unwrap();
    migrations::insert_test_account(&p);
    let c = v2_ops::open_db(&p).unwrap();
    c.execute_batch("UPDATE github_accounts SET connection_status='disconnected'")
        .unwrap();
    seed_for_restore(&p);
    migrations::insert_named_test_account(&p, "another", "change");
    c.execute_batch("DELETE FROM github_accounts WHERE id='acct'")
        .unwrap();
    assert_eq!(store::list(&p, "第二行", false, 0).unwrap()[0].id, id);
    assert_eq!(store::list(&p, "%", false, 0).unwrap().len(), 0);
    assert_eq!(
        c.query_row("SELECT count(*) FROM inbox_items", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn local_capture_aliases_keep_one_archived_origin_through_restore() {
    use crate::backup::{self, BackupKind};
    let lab = lab();
    let path = lab.0.join("fox-stars-lab.sqlite3");
    migrations::migrate_database(&path).unwrap();
    let mut d = draft("aliases");
    d.body.push_str("\nhttps://github.com/fox/renamed\nhttps://github.com/fox/canonical/blob/main/a/SKILL.md\nhttps://github.com/fox/canonical/blob/main/b/SKILL.md");
    let mut c = v2_ops::open_db(&path).unwrap();
    let targets = candidates::preview(&c, &d).unwrap();
    d.selected = targets.iter().map(|t| t.id.clone()).collect();
    let id = store::save(&path, &d).unwrap();
    store::archive(&path, &id, true).unwrap();
    let tx = c.transaction().unwrap();
    for t in &targets[..2] {
        confirm_project(&tx, &t.id, &t.url, "42").unwrap();
    }
    tx.commit().unwrap();
    drop(c);
    let backups = lab.0.join("backups");
    let backup = backup::create_backup(&path, &backups, BackupKind::Manual).unwrap();
    store::archive(&path, &id, false).unwrap();
    backup::request_restore(&lab.0, &backups, &backup.file_name, 46).unwrap();
    assert!(
        backup::apply_pending_restore(&lab.0, &backups, || Ok(()))
            .unwrap()
            .unwrap()
            .ok
    );
    let receipt = store::save_with_state(&path, &d).unwrap();
    assert!(receipt.duplicate && receipt.archived && receipt.id == id);
    let rows = store::query(&path, "", false, 0, Some(&targets[1].id)).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].archived);
    assert_eq!(rows[0].targets.len(), 3);
    assert_eq!(
        rows[0].project_urls,
        [targets[0].url.clone(), targets[1].url.clone()]
    );
    assert!(rows[0].targets.iter().all(|t| t.origins == 1));
    let c = v2_ops::open_db(&path).unwrap();
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM local_project_urls WHERE source_id=?1",
            [id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    assert_eq!(
        c.query_row(
            "SELECT label FROM local_targets WHERE github_repository_id='42'",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "fox/renamed"
    );
}

#[test]
fn ux03_1_empty_device_reopens_pasted_text_without_model_or_account() {
    let lab = lab();
    let path = lab.0.join("test.db");
    let mut d = draft("first-use-offline");
    d.body = "纯文字\n保留第二段".into();
    d.note = "离线粘贴的查找词".into();
    let id = store::save(&path, &d).unwrap();
    for _ in 0..2 {
        assert!(migrations::migrate_database(&path)
            .unwrap()
            .applied
            .is_empty());
        let rows = store::list(&path, &d.note, false, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((&rows[0].id, &rows[0].body), (&id, &d.body));
        let db = v2_ops::open_db(&path).unwrap();
        let counts:(i64,i64,i64)=db.query_row("SELECT (SELECT count(*) FROM github_accounts),(SELECT count(*) FROM ai_jobs),(SELECT count(*) FROM ai_spend_requests)",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        assert_eq!(counts, (0, 0, 0));
    }
}

pub(crate) fn pair_for_acceptance(path: &Path, repo: &str, seed: bool) -> serde_json::Value {
    if seed {
        for n in 1..=2 {
            let mut request = Draft {
                request_id: format!("pair-{n}"),
                source_url: format!("https://example.org/recommend/{n}"),
                body: format!("分享第{n}篇正文\nhttps://github.com/{repo}"),
                title: format!("第{n}篇推荐"),
                note: format!("第{n}条本机备注"),
                channel: "群聊".to_owned(),
                ..Draft::default()
            };
            let targets = candidates::preview(&v2_ops::open_db(path).unwrap(), &request).unwrap();
            assert_eq!(targets.len(), 1);
            let t = &targets[0];
            let m = t.matched.as_ref().unwrap();
            assert_eq!(
                m.match_state,
                if n == 1 { "new" } else { "existing_new_origin" }
            );
            request.selected.push(t.id.clone());
            request.preview_stamps = Some(std::collections::BTreeMap::from([(
                t.id.clone(),
                m.stamp(),
            )]));
            store::save_with_state(path, &request).unwrap();
        }
    }
    let rows = store::query(path, "", false, 0, None).unwrap();
    assert_eq!(rows.len(), 2);
    for row in &rows {
        let source = store::one(path, &row.id).unwrap();
        assert_eq!(source.body, row.body);
        assert_eq!(source.note, row.note);
        assert_eq!(source.targets[0].origins, 2);
        assert_eq!(
            source.targets[0].repository_id.as_deref(),
            (!seed).then_some("acct:42")
        );
    }
    serde_json::to_value(rows).unwrap()
}
