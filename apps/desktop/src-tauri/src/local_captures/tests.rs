use super::*;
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
    let mut d = draft("test");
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
