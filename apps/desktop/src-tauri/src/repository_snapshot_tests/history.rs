//! 名称转手之后，备份、注明旧 ID 的注解和原来的链接不能把两份资料混在一起。
use super::*;
use crate::backup::{self, BackupKind};

#[test]
fn backup_restores_each_identity_and_can_reactivate_either() {
    let mut db = Lab::new();
    let path = db.0.database_path();
    let root = path.parent().unwrap();
    let backups = root.join("backups");
    db.step(&[repo(9, NAME)]);
    let saved = backup::create_backup(path, &backups, BackupKind::Manual).unwrap();
    assert_eq!(saved.schema_version.as_deref(), Some("046"));
    db.step(&[repo(2, NAME)]);
    db.check(&[(OLD, NAME)]);
    backup::request_restore(root, &backups, &saved.file_name, 46).unwrap();
    let report = backup::apply_pending_restore(root, &backups, || Ok(()))
        .unwrap()
        .unwrap();
    assert!(report.ok);
    // 恢复后旧窗口的快照不能跨库提交，重新打开才能继续同步。
    assert!(apply(&db.0, &[repo(2, NAME)]).is_err());
    db.0 = AppStorage::for_test(path.to_path_buf());
    db.check(&[(NEW, NAME)]);
    db.step(&[repo(2, NAME)]);
    db.check(&[(OLD, NAME)]);
}

#[test]
fn annotation_gist_cannot_fall_back_from_a_known_old_id_to_new_owner() {
    let db = Lab::new();
    let saved = db.0.export_annotation_snapshot("1001").unwrap();
    assert_eq!(saved.repositories[0].repository_id, OLD);
    db.step(&[repo(9, NAME)]);
    let summary = db.0.import_annotation_snapshot("1001", &saved).unwrap();
    assert_eq!(
        (summary.repository_count, summary.skipped_repository_count),
        (0, 1)
    );
    db.check(&[(NEW, NAME)]);
    db.step(&[repo(2, "owner/back"), repo(9, NAME)]);
    let restored = db.0.import_annotation_snapshot("1001", &saved).unwrap();
    assert_eq!(restored.repository_count, 1);
    db.check(&[(OLD, "owner/back"), (NEW, NAME)]);
}

#[test]
fn legacy_url_only_is_not_reassigned_on_rename_or_reuse() {
    let db = Lab::new();
    db.sql(
        "DELETE FROM inbox_items WHERE id='target';
        INSERT INTO capture_source_links(source_id,target_url)
        VALUES ('post','https://raw.githubusercontent.com/owner/two/main/README.md')",
    );
    db.check(&[(OLD, NAME)]);
    db.step(&[repo(2, "owner/back"), repo(9, NAME)]);
    db.check(&[(OLD, "owner/back"), (NEW, NAME)]);
    db.step(&[repo(9, "owner/new"), repo(2, NAME)]);
    db.check(&[(OLD, NAME), (NEW, "owner/new")]);
    assert_eq!(
        db.conn()
            .query_row(
                "SELECT count(*) FROM capture_source_links WHERE source_id='post'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
}

#[test]
fn failure_after_reserving_a_url_leaves_no_partial_association() {
    let db = Lab::new();
    db.sql(
        "DELETE FROM inbox_items WHERE id='target';
            CREATE TRIGGER fail_move BEFORE UPDATE OF sync_status ON repositories
            WHEN NEW.sync_status='removed' BEGIN SELECT RAISE(ABORT,'synthetic'); END",
    );
    assert!(apply(&db.0, &[repo(9, NAME)])
        .unwrap_err()
        .contains("synthetic"));
    db.check(&[(OLD, NAME)]);
    let count: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM kg_edges", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
    db.sql("DROP TRIGGER fail_move");
    db.step(&[repo(9, NAME)]);
    db.check(&[(NEW, NAME)]);
    db.sql("INSERT INTO inbox_items(id,account_id,original_url,normalized_url,title,item_type)
            VALUES ('next','1001','https://example.invalid/new','https://example.invalid/new','新来源','webpage');
            INSERT INTO capture_source_links(source_id,target_url) VALUES ('next','https://github.com/owner/two')");
    for (id, source) in [(OLD, "post"), (NEW, "next")] {
        let detail = library_view::get_library_detail(db.0.database_path(), id).unwrap();
        assert_eq!(
            detail
                .capture_sources
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            [source]
        );
    }
}

#[test]
fn old_target_cannot_claim_a_later_post_about_the_new_owner() {
    let db = Lab::new();
    db.step(&[repo(9, NAME)]);
    db.sql("INSERT INTO inbox_items(id,account_id,original_url,normalized_url,title,item_type)
            VALUES ('next','1001','https://example.invalid/new','https://example.invalid/new','新帖','webpage');
            INSERT INTO capture_source_links(source_id,target_url) VALUES ('next','https://github.com/owner/two')");
    for (id, source) in [(OLD, "post"), (NEW, "next")] {
        let detail = library_view::get_library_detail(db.0.database_path(), id).unwrap();
        assert_eq!(
            detail
                .capture_sources
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            [source]
        );
    }
}

#[test]
fn old_library_export_cannot_rewrite_a_new_owner() {
    let db = Lab::new();
    let backup = db.0.export_repository_library_snapshot("1001").unwrap();
    db.step(&[repo(9, NAME)]);
    let result = db.0.import_repository_library_snapshot("1001", &backup);
    assert!(result.is_err());
    db.check(&[(NEW, NAME)]);
}

#[test]
fn legacy_import_without_identity_is_preserved_separately() {
    let db = Lab::new();
    let mut backup =
        serde_json::to_value(db.0.export_repository_library_snapshot("1001").unwrap()).unwrap();
    let row = &mut backup["repositories"][0];
    row.as_object_mut().unwrap().remove("githubRepositoryId");
    row["fullName"] = "owner/import".into();
    row["name"] = "import".into();
    row["htmlUrl"] = "https://github.com/owner/import".into();
    let saved = serde_json::from_value(backup).unwrap();
    db.0.import_repository_library_snapshot("1001", &saved)
        .unwrap();
    let rows = [repo(2, NAME), repo(9, "owner/import")];
    // v1 没有远端确认。旧导入项独立保留，同名新仓不能继承它的笔记。
    assert_eq!(db.step(&rows), (vec![NEW.into()], 1, 0, 3));
    assert_eq!(db.step(&rows), (vec![], 2, 0, 3));
    db.check_retained(&[(OLD, NAME), (NEW, "owner/import")], 1);
    assert!(db.conn().query_row("SELECT retained_locally=1 AND github_starred=0 AND sync_status='active' FROM repositories WHERE id='imported:1001:owner/import'",[],|r|r.get::<_,bool>(0)).unwrap());
    let old = library_view::get_library_detail(db.0.database_path(), "imported:1001:owner/import")
        .unwrap();
    assert_eq!(old.item.reading_status, "in_use");
    let note: String = db
        .conn()
        .query_row(
            "SELECT note_md FROM annotations WHERE repo_id='imported:1001:owner/import'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(note, "only-2");
}

#[test]
fn version_one_roundtrip_keeps_numeric_identity_and_rejects_ambiguous_legacy_name() {
    let db = Lab::new();
    let saved = db.0.export_repository_library_snapshot("1001").unwrap();
    let mut encoded = serde_json::to_value(&saved).unwrap();
    assert_eq!(encoded["repositories"][0]["githubRepositoryId"], "2");
    let copy = Lab::new();
    migrations::insert_named_test_account(copy.0.database_path(), "3003", "eve");
    let decoded = serde_json::from_value(encoded.clone()).unwrap();
    let restored = copy
        .0
        .import_repository_library_snapshot("3003", &decoded)
        .unwrap();
    assert_eq!(restored.created_repository_count, 1);
    let note: String = copy
        .conn()
        .query_row(
            "SELECT note_md FROM annotations WHERE repo_id='3003:2'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(note, "only-2");
    encoded["repositories"][0]
        .as_object_mut()
        .unwrap()
        .remove("githubRepositoryId");
    let legacy = serde_json::from_value(encoded).unwrap();
    db.step(&[repo(9, NAME)]);
    assert!(db
        .0
        .import_repository_library_snapshot("1001", &legacy)
        .is_err());
    db.check(&[(NEW, NAME)]);
    let current = db.0.export_repository_library_snapshot("1001").unwrap();
    assert_eq!(
        db.0.import_repository_library_snapshot("1001", &current)
            .unwrap()
            .updated_repository_count,
        1
    );
    db.check(&[(NEW, NAME)]);
}

#[test]
fn old_annotation_with_bare_number_never_follows_a_reused_name() {
    let db = Lab::new();
    let mut backup = db.0.export_annotation_snapshot("1001").unwrap();
    backup.repositories[0].repository_id = "2".into();
    db.step(&[repo(9, NAME)]);
    let summary = db.0.import_annotation_snapshot("1001", &backup).unwrap();
    assert_eq!(summary.skipped_repository_count, 1);
    db.check(&[(NEW, NAME)]);
}

#[test]
fn legacy_gist_cannot_ignore_a_known_previous_owner_after_a_live_rename() {
    let db = Lab::new();
    let mut saved =
        serde_json::to_value(db.0.export_repository_library_snapshot("1001").unwrap()).unwrap();
    saved["repositories"][0]
        .as_object_mut()
        .unwrap()
        .remove("githubRepositoryId");
    let legacy = serde_json::from_value(saved).unwrap();
    // 两行都活跃，旧名的归属仍记录在改名前的原帖中。
    db.step(&[repo(9, NAME), repo(2, "owner/renamed")]);
    let result = db.0.import_repository_library_snapshot("1001", &legacy);
    db.check(&[(OLD, "owner/renamed"), (NEW, NAME)]);
    assert!(result.is_err());
}
