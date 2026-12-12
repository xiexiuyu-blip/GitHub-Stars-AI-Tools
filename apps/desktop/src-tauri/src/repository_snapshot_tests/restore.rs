//! SYNC-02.5–.7 的 Gist 导入回归。旧格式由生产导出结果去掉可选数字 ID 得到。
use super::*;
use crate::storage::{AnnotationSnapshot, RepositoryLibrarySnapshot};
use serde_json::{json, Value};

fn no_posts() -> Lab {
    let db = Lab::new();
    db.sql("DELETE FROM inbox_items;");
    db
}
fn reopen(db: &Lab) -> AppStorage {
    AppStorage::for_test(db.0.database_path().to_owned())
}
fn backup(db: &Lab, legacy: bool) -> Value {
    let mut v =
        serde_json::to_value(db.0.export_repository_library_snapshot("1001").unwrap()).unwrap();
    if legacy {
        v["repositories"][0]
            .as_object_mut()
            .unwrap()
            .remove("githubRepositoryId");
    }
    v
}
fn read(v: Value) -> RepositoryLibrarySnapshot {
    serde_json::from_value(v).unwrap()
}
fn state(db: &Lab) -> Vec<String> {
    db.conn().prepare("SELECT json_array(r.id,r.account_id,r.full_name,r.owner,r.name,r.description,r.html_url,
        r.sync_status,a.note_md,a.read_status,a.rating,(SELECT group_concat(tag_id) FROM repo_tags WHERE repo_id=r.id),
        (SELECT raw_markdown FROM repo_readmes WHERE repo_id=r.id)) FROM repositories r LEFT JOIN annotations a ON a.repo_id=r.id ORDER BY r.id")
    .unwrap().query_map([],|r|r.get(0)).unwrap().collect::<Result<_,_>>().unwrap()
}
fn tagged(db: &Lab) {
    db.sql(
        "UPDATE annotations SET note_md='new-only',read_status='tried' WHERE repo_id='1001:9';
        INSERT INTO tags(id,account_id,name) VALUES('tag9','1001','NEW');
        INSERT INTO repo_tags(repo_id,tag_id) VALUES('1001:9','tag9');",
    );
}
fn takeover(separate: bool) {
    let db = no_posts();
    let old = backup(&db, true);
    if separate {
        db.step(&[repo(2, "owner/renamed")]);
    }
    apply(&reopen(&db), &[repo(9, NAME), repo(2, "owner/renamed")]).unwrap();
    tagged(&db);
    let before = state(&db);
    let result = reopen(&db).import_repository_library_snapshot("1001", &read(old.clone()));
    assert_eq!(state(&db), before);
    assert!(result.is_err());
    // 旧仓拿回原名也无法证明无 ID 备份是哪一任保存的。
    db.step(&[repo(2, NAME), repo(9, "owner/next")]);
    db.sql("UPDATE annotations SET note_md='edited' WHERE repo_id='1001:2'");
    let before = state(&db);
    assert!(reopen(&db)
        .import_repository_library_snapshot("1001", &read(old))
        .is_err());
    assert_eq!(state(&db), before);
}
#[test]
fn reused_without_source() {
    takeover(false)
}
#[test]
fn reused_after_rename() {
    takeover(true)
}
#[test]
fn legacy_annotation_cannot_bypass_history() {
    let db = no_posts();
    let mut saved: AnnotationSnapshot = db.0.export_annotation_snapshot("1001").unwrap();
    saved.repositories[0].repository_id = "legacy-unknown".into();
    saved.repositories[0].full_name = "OWNER/TWO".into();
    db.step(&[repo(2, "owner/renamed")]);
    db.step(&[repo(2, "owner/renamed"), repo(9, NAME)]);
    tagged(&db);
    let before = state(&db);
    let s = reopen(&db)
        .import_annotation_snapshot("1001", &saved)
        .unwrap();
    assert_eq!(state(&db), before);
    assert_eq!((s.repository_count, s.skipped_repository_count), (0, 1));
}
fn roundtrip(initial: &str, current: &str) {
    let db = no_posts();
    db.step(&[repo(2, initial)]);
    let saved = read(backup(&db, false));
    let mut live = repo(2, current);
    live.description = Some("current-only".into());
    live.html_url = format!("https://github.com/{current}/");
    db.step(&[live]);
    let before = state(&db);
    db.sql(
        "UPDATE annotations SET note_md='',read_status='tried' WHERE repo_id='1001:2';
        DELETE FROM repo_tags WHERE repo_id='1001:2'",
    );
    let result = reopen(&db)
        .import_repository_library_snapshot("1001", &saved)
        .unwrap();
    assert_eq!(
        (
            result.created_repository_count,
            result.updated_repository_count
        ),
        (0, 1)
    );
    assert_eq!(state(&db), before);
}
#[test]
fn mixed_case() {
    roundtrip("Owner/ToolKit", "Owner/ToolKit")
}
#[test]
fn known_rename() {
    roundtrip(NAME, "owner/renamed")
}
#[test]
fn authoritative_metadata_survives_same_name() {
    roundtrip(NAME, NAME)
}
#[test]
fn legacy_first_import_and_account_isolation() {
    let db = no_posts();
    let old = read(backup(&db, true));
    db.step(&[repo(2, "owner/renamed"), repo(9, NAME)]);
    let before = state(&db);
    migrations::insert_named_test_account(db.0.database_path(), "3003", "eve");
    let result = reopen(&db)
        .import_repository_library_snapshot("3003", &old)
        .unwrap();
    assert_eq!(result.created_repository_count, 1);
    assert_eq!(&state(&db)[..before.len()], before);
    let note:String=db.conn().query_row("SELECT note_md FROM annotations WHERE repo_id='imported:3003:owner/two' AND account_id='3003'",[],|r|r.get(0)).unwrap();
    assert_eq!(note, "only-2");
}
#[test]
fn contradictions_roll_back_both_orders() {
    for conflict in ["id", "name", "note"] {
        for reverse in [false, true] {
            let db = no_posts();
            let mut saved = backup(&db, false);
            let mut another = saved["repositories"][0].clone();
            match conflict {
                "id" => another["githubRepositoryId"] = json!("9"),
                "name" => {
                    another["name"] = json!("new");
                    another["fullName"] = json!("owner/new");
                }
                _ => another["noteMarkdown"] = json!("different"),
            }
            let rows = saved["repositories"].as_array_mut().unwrap();
            rows.push(another);
            if reverse {
                rows.reverse();
            }
            db.sql("UPDATE annotations SET note_md='newer' WHERE repo_id='1001:2'");
            let before = state(&db);
            let result = reopen(&db).import_repository_library_snapshot("1001", &read(saved));
            assert!(result.is_err(), "{conflict}, {reverse}");
            assert_eq!(state(&db), before);
        }
    }
}
#[test]
fn failure_on_second_row_does_not_commit_first() {
    let db = no_posts();
    let mut saved = backup(&db, false);
    let mut another = saved["repositories"][0].clone();
    another["githubRepositoryId"] = json!("9");
    another["fullName"] = json!("owner/new");
    another["name"] = json!("new");
    saved["repositories"].as_array_mut().unwrap().push(another);
    db.sql(
        "UPDATE annotations SET note_md='newer' WHERE repo_id='1001:2';
        DELETE FROM repo_tags;
        UPDATE tags SET color='blue';
        CREATE TRIGGER stop_second BEFORE INSERT ON annotations WHEN NEW.repo_id='1001:9'
        BEGIN SELECT RAISE(ABORT,'second-row-error'); END;",
    );
    let before = state(&db);
    let err =
        db.0.import_repository_library_snapshot("1001", &read(saved))
            .err()
            .unwrap();
    assert!(err.contains("second-row-error"), "{err}");
    assert_eq!(state(&db), before);
    assert_eq!(
        db.conn()
            .query_row("SELECT color FROM tags WHERE id='t'", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "blue"
    );
}
#[test]
fn failed_snapshot_leaves_no_false_rename_history() {
    let db = no_posts();
    let legacy = read(backup(&db, true));
    db.sql(
        "CREATE TRIGGER stop_sync BEFORE INSERT ON repositories WHEN NEW.id='1001:9'
        BEGIN SELECT RAISE(ABORT,'sync-error'); END;",
    );
    assert!(apply(&db.0, &[repo(2, "owner/renamed"), repo(9, NAME)]).is_err());
    db.sql("DROP TRIGGER stop_sync");
    let s = reopen(&db)
        .import_repository_library_snapshot("1001", &legacy)
        .unwrap();
    assert_eq!(s.updated_repository_count, 1);
}

#[test]
fn rename_receipt_is_atomic_and_replay_creates_no_tasks() {
    let db = no_posts();
    let rows = [repo(2, "owner/new"), repo(9, NAME)];
    let before = state(&db);
    db.sql(
        "CREATE TRIGGER skip_history BEFORE INSERT ON jobs
        WHEN NEW.type='sync_stars' BEGIN SELECT RAISE(IGNORE); END;",
    );
    assert!(apply(&db.0, &rows).is_err());
    assert_eq!(state(&db), before);
    db.sql("DROP TRIGGER skip_history");
    db.step(&rows);
    db.step(&rows);
    let conn = db.conn();
    let ok: bool = conn
        .query_row(
            "SELECT count(*)=1 AND type='sync_stars' AND status='succeeded'
        AND account_id='1001' AND json_extract(payload_json,'$.released.\"1001:2\"')='owner/two'
        AND (SELECT count(*) FROM repositories)=3 AND (SELECT count(*) FROM inbox_items)=0
        AND (SELECT count(*) FROM kg_edges)=0 AND (SELECT count(*) FROM ai_jobs)=0 FROM jobs WHERE idempotency_key GLOB 'stars-rename:v1:*'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(ok);
}

#[test]
fn known_id_and_identical_duplicates_restore_only_the_receiving_account() {
    let db = no_posts();
    let mut saved = backup(&db, false);
    let row = saved["repositories"][0].clone();
    saved["repositories"].as_array_mut().unwrap().push(row);
    db.sql(
        "UPDATE annotations SET note_md='do not change' WHERE repo_id='1001:2';
        UPDATE repositories SET full_name='Bob/Tool',owner='Bob',name='Tool',
        html_url='https://github.com/Bob/Tool' WHERE id='2002:2'",
    );
    let s = reopen(&db)
        .import_repository_library_snapshot("2002", &read(saved))
        .unwrap();
    assert_eq!(
        (
            s.created_repository_count,
            s.updated_repository_count,
            s.repository_count
        ),
        (0, 1, 1)
    );
    let ok: bool = db
        .conn()
        .query_row(
            "SELECT EXISTS(
        SELECT 1 FROM repositories r JOIN annotations a ON a.repo_id=r.id
        JOIN repo_tags rt ON rt.repo_id=r.id JOIN tags t ON t.id=rt.tag_id
        WHERE r.id='2002:2' AND r.account_id='2002' AND r.full_name='Bob/Tool'
        AND r.html_url='https://github.com/Bob/Tool' AND r.description='bob'
        AND a.account_id='2002' AND a.note_md='only-2' AND t.account_id='2002' AND t.name='legacy')
        AND (SELECT note_md FROM annotations WHERE repo_id='1001:2')='do not change'
        AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(ok);
}

#[test]
fn restore_database_keeps_no_post_rename_protection() {
    use crate::backup::{self, BackupKind};
    let db = no_posts();
    let path = db.0.database_path();
    let root = path.parent().unwrap();
    let backups = root.join("backups");
    let old = read(backup(&db, true));
    db.step(&[repo(2, "owner/renamed")]);
    let saved = backup::create_backup(path, &backups, BackupKind::Manual).unwrap();
    db.step(&[repo(2, NAME)]);
    backup::request_restore(root, &backups, &saved.file_name, 40).unwrap();
    assert!(
        backup::apply_pending_restore(root, &backups, || Ok(()))
            .unwrap()
            .unwrap()
            .ok
    );
    db.step(&[repo(2, "owner/renamed"), repo(9, NAME)]);
    tagged(&db);
    let before = state(&db);
    assert!(reopen(&db)
        .import_repository_library_snapshot("1001", &old)
        .is_err());
    assert_eq!(state(&db), before);
}
