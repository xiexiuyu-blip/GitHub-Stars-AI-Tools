use super::super::{
    AiTagAssignment, AnnotationSnapshot, AnnotationSnapshotRepository, AnnotationSnapshotTag,
};
use super::{connection, temp_storage, AppStorage};

fn annotation_and_tag_count(storage: &AppStorage, repo_id: &str) -> (String, String, i64) {
    connection(storage).query_row(
        "SELECT a.note_md, a.read_status, (SELECT COUNT(*) FROM repo_tags rt WHERE rt.repo_id = a.repo_id)
         FROM annotations a WHERE a.repo_id = ?1",
        [repo_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).expect("读取注解和关联标签数量")
}

#[test]
fn import_annotation_snapshot_matches_repository_by_full_name() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES ('1001:42', '1001', 'owner', 'repo', 'owner/repo', '[]', 'https://github.com/owner/repo', 10, 1, '2026-01-01T00:00:00Z');
"#,
        )
        .expect("写入测试仓库");

    let snapshot = AnnotationSnapshot {
        schema_version: 1,
        exported_at: "2026-01-01T00:00:00Z".to_owned(),
        account_id: "legacy".to_owned(),
        tags: vec![AnnotationSnapshotTag {
            name: "工具".to_owned(),
            color: Some("#3b82f6".to_owned()),
        }],
        repositories: vec![AnnotationSnapshotRepository {
            repository_id: "42".to_owned(),
            full_name: "owner/repo".to_owned(),
            note_markdown: "按 full_name 恢复".to_owned(),
            read_status: "later".to_owned(),
            tag_names: vec!["工具".to_owned()],
        }],
    };

    let summary = storage
        .import_annotation_snapshot("1001", &snapshot)
        .expect("导入注解快照");
    assert_eq!(summary.repository_count, 1);
    assert_eq!(summary.skipped_repository_count, 0);

    assert_eq!(
        annotation_and_tag_count(&storage, "1001:42"),
        ("按 full_name 恢复".to_owned(), "later".to_owned(), 1)
    );
}

#[test]
fn export_annotation_snapshot_ignores_removed_repositories() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, topics_json, html_url, stars_count, forks_count, starred_at, sync_status)
VALUES
  ('1001:1', '1001', 'owner', 'active', 'owner/active', '[]', 'https://github.com/owner/active', 10, 1, '2026-01-02T00:00:00Z', 'active'),
  ('1001:2', '1001', 'owner', 'removed', 'owner/removed', '[]', 'https://github.com/owner/removed', 20, 1, '2026-01-01T00:00:00Z', 'removed');
INSERT INTO tags (id, account_id, name, color)
VALUES ('tag-1', '1001', '工具', '#3b82f6');
INSERT INTO annotations (repo_id, account_id, note_md, read_status)
VALUES
  ('1001:1', '1001', 'active note', 'later'),
  ('1001:2', '1001', 'removed note', 'read');
INSERT INTO repo_tags (repo_id, tag_id)
VALUES
  ('1001:1', 'tag-1'),
  ('1001:2', 'tag-1');
"#,
        )
        .expect("写入导出测试数据");

    let snapshot = storage
        .export_annotation_snapshot("1001")
        .expect("导出注解快照");

    assert_eq!(snapshot.repositories.len(), 1);
    assert_eq!(snapshot.repositories[0].repository_id, "1001:1");
    assert_eq!(snapshot.repositories[0].full_name, "owner/active");
    assert_eq!(snapshot.repositories[0].note_markdown, "active note");
}

#[test]
fn import_annotation_snapshot_skips_removed_repositories() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, topics_json, html_url, stars_count, forks_count, starred_at, sync_status)
VALUES
  ('1001:1', '1001', 'owner', 'active', 'owner/active', '[]', 'https://github.com/owner/active', 10, 1, '2026-01-02T00:00:00Z', 'active'),
  ('1001:2', '1001', 'owner', 'removed', 'owner/removed', '[]', 'https://github.com/owner/removed', 20, 1, '2026-01-01T00:00:00Z', 'removed');
INSERT INTO annotations (repo_id, account_id, note_md, read_status)
VALUES ('1001:2', '1001', '原有已移除仓库注解', 'unread');
"#,
        )
        .expect("写入导入测试数据");

    let snapshot = AnnotationSnapshot {
        schema_version: 1,
        exported_at: "2026-01-01T00:00:00Z".to_owned(),
        account_id: "legacy".to_owned(),
        tags: vec![AnnotationSnapshotTag {
            name: "工具".to_owned(),
            color: Some("#3b82f6".to_owned()),
        }],
        repositories: vec![
            AnnotationSnapshotRepository {
                repository_id: "legacy-active".to_owned(),
                full_name: "owner/active".to_owned(),
                note_markdown: "恢复 active 仓库".to_owned(),
                read_status: "read".to_owned(),
                tag_names: vec!["工具".to_owned()],
            },
            AnnotationSnapshotRepository {
                repository_id: "1001:2".to_owned(),
                full_name: "owner/removed".to_owned(),
                note_markdown: "不应恢复 removed 仓库".to_owned(),
                read_status: "later".to_owned(),
                tag_names: vec!["工具".to_owned()],
            },
        ],
    };

    let summary = storage
        .import_annotation_snapshot("1001", &snapshot)
        .expect("导入注解快照");
    assert_eq!(summary.repository_count, 1);
    assert_eq!(summary.skipped_repository_count, 1);

    assert_eq!(
        annotation_and_tag_count(&storage, "1001:1"),
        ("恢复 active 仓库".to_owned(), "read".to_owned(), 1)
    );
    assert_eq!(
        annotation_and_tag_count(&storage, "1001:2"),
        ("原有已移除仓库注解".to_owned(), "unread".to_owned(), 0)
    );
}

#[test]
fn create_tag_reuses_existing_name_for_account() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
"#,
        )
        .expect("写入测试账号");

    let created = storage
        .create_tag("1001", "工具", Some("#3b82f6"))
        .expect("首次创建标签");
    let reused = storage
        .create_tag("1001", "工具", Some("#10b981"))
        .expect("重复创建标签应复用");

    assert_eq!(created.id, reused.id);
    assert_eq!(reused.name, "工具");
    assert_eq!(reused.color.as_deref(), Some("#10b981"));

    let count: i64 = connection(&storage)
        .query_row(
            "SELECT COUNT(*) FROM tags WHERE account_id = ?1 AND name = ?2",
            ["1001", "工具"],
            |row| row.get(0),
        )
        .expect("读取标签数量");
    assert_eq!(count, 1);
}

#[test]
fn ai_tag_assignments_match_repository_full_names_robustly() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES
  ('1001:1', '1001', 'Owner', 'React-UI', 'Owner/React-UI', 'React UI toolkit', 'TypeScript', '["react","ui"]', 'https://github.com/Owner/React-UI', 10, 1, '2026-01-03T00:00:00Z');
"#,
        )
        .expect("写入 AI 标签测试数据");

    let summary = storage
        .apply_ai_tag_assignments(
            "1001",
            &[AiTagAssignment {
                tag_name: "前端".to_owned(),
                color: Some("#3b82f6".to_owned()),
                repository_full_names: vec![
                    "HTTPS://github.com/Owner/React-UI.git".to_owned(),
                    "`owner/react-ui`".to_owned(),
                    "missing/repo".to_owned(),
                ],
            }],
        )
        .expect("应用 AI 标签建议");

    assert_eq!(summary.tag_count, 1);
    assert_eq!(summary.linked_count, 1);
    assert_eq!(summary.skipped_repository_count, 1);

    let counts: (i64, i64) = connection(&storage)
        .query_row(
            "SELECT (SELECT COUNT(*) FROM tags WHERE account_id = ?1 AND name = ?2),
                    (SELECT COUNT(*) FROM repo_tags rt JOIN tags t ON t.id = rt.tag_id
                     WHERE rt.repo_id = ?3 AND t.account_id = ?1 AND t.name = ?2)",
            ["1001", "前端", "1001:1"],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("读取 AI 标签写入结果");
    assert_eq!(counts, (1, 1));
}

#[test]
fn ai_tag_assignments_do_not_create_empty_tags_for_unmatched_repositories() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES
  ('1001:1', '1001', 'owner', 'real-repo', 'owner/real-repo', '真实仓库', 'TypeScript', '[]', 'https://github.com/owner/real-repo', 10, 1, '2026-01-03T00:00:00Z');
"#,
        )
        .expect("写入 AI 空标签测试数据");

    let summary = storage
        .apply_ai_tag_assignments(
            "1001",
            &[AiTagAssignment {
                tag_name: "幻觉标签".to_owned(),
                color: Some("#ef4444".to_owned()),
                repository_full_names: vec![
                    "ghost/missing-one".to_owned(),
                    "https://github.com/ghost/missing-two".to_owned(),
                ],
            }],
        )
        .expect("应用全未命中 AI 标签建议");

    assert_eq!(summary.tag_count, 0);
    assert_eq!(summary.linked_count, 0);
    assert_eq!(summary.skipped_repository_count, 2);

    let counts: (i64, i64) = connection(&storage)
        .query_row(
            "SELECT (SELECT COUNT(*) FROM tags WHERE account_id = ?1 AND name = ?2),
                    (SELECT COUNT(*) FROM repo_tags)",
            ["1001", "幻觉标签"],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("读取空标签写入结果");
    assert_eq!(counts, (0, 0));
}
