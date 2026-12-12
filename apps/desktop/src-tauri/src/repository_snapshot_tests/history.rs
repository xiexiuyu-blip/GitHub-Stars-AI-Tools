//! 名称转手之后，备份、注明旧 ID 的注解和原来的链接不能把两份资料混在一起。
use super::*;
use crate::backup::{self, BackupKind};

#[test]
fn backup_restores_each_identity_and_can_reactivate_either() {
    let db = Lab::new();
    let path = db.0.database_path();
    let root = path.parent().unwrap();
    let backups = root.join("backups");
    db.step(&[repo(9, NAME)]);
    let saved = backup::create_backup(path, &backups, BackupKind::Manual).unwrap();
    assert_eq!(saved.schema_version.as_deref(), Some("040"));
    db.step(&[repo(2, NAME)]);
    db.check(&[(OLD, NAME)]);
    backup::request_restore(root, &backups, &saved.file_name, 40).unwrap();
    let report = backup::apply_pending_restore(root, &backups, || Ok(()))
        .unwrap()
        .unwrap();
    assert!(report.ok);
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
            INSERT INTO capture_source_links VALUES ('next','https://github.com/owner/two')");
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
            INSERT INTO capture_source_links VALUES ('next','https://github.com/owner/two')");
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
