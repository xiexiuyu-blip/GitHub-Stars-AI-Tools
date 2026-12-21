use super::super::{
    AnnotationSnapshotTag, RepositoryAiDocumentInput, RepositoryLibrarySnapshot,
    RepositoryLibrarySnapshotRepository, RepositoryListFilters,
};
use super::{
    connection, seed_account, seed_repository, temp_storage, AppStorage, Scratch, StarredRepository,
};
use crate::github::ReadmeDocument;

#[test]
fn repository_filter_counts_only_include_active_account_repositories() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, language, topics_json, html_url, stars_count, forks_count, starred_at, sync_status)
VALUES
  ('1001:1', '1001', 'owner', 'rust-one', 'owner/rust-one', 'Rust', '[]', 'https://github.com/owner/rust-one', 10, 1, '2026-01-04T00:00:00Z', 'active'),
  ('1001:2', '1001', 'owner', 'rust-two', 'owner/rust-two', 'Rust', '[]', 'https://github.com/owner/rust-two', 10, 1, '2026-01-03T00:00:00Z', 'active'),
  ('1001:3', '1001', 'owner', 'typescript', 'owner/typescript', 'TypeScript', '[]', 'https://github.com/owner/typescript', 10, 1, '2026-01-02T00:00:00Z', 'active'),
  ('1001:4', '1001', 'owner', 'removed', 'owner/removed', 'Python', '[]', 'https://github.com/owner/removed', 10, 1, '2026-01-01T00:00:00Z', 'removed');
INSERT INTO tags (id, account_id, name) VALUES
  ('tag:backend', '1001', '后端'),
  ('tag:web', '1001', '前端');
INSERT INTO repo_tags (repo_id, tag_id) VALUES
  ('1001:1', 'tag:backend'),
  ('1001:2', 'tag:backend'),
  ('1001:3', 'tag:web'),
  ('1001:4', 'tag:backend');
"#,
        )
        .expect("写入筛选数量测试数据");

    let counts = storage
        .get_repository_filter_counts("1001")
        .expect("应能统计仓库筛选数量");

    assert_eq!(counts.total_count, 3);
    assert_eq!(counts.language_counts.get("Rust"), Some(&2));
    assert_eq!(counts.language_counts.get("TypeScript"), Some(&1));
    assert_eq!(counts.language_counts.get("Python"), None);
    assert_eq!(counts.tag_counts.get("tag:backend"), Some(&2));
    assert_eq!(counts.tag_counts.get("tag:web"), Some(&1));
}

#[test]
fn ai_document_candidates_only_include_missing_or_changed_sources() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES
  ('1001:1', '1001', 'owner', 'current', 'owner/current', 'Current document', 'Rust', '[]', 'https://github.com/owner/current', 10, 1, '2026-01-04T00:00:00Z'),
  ('1001:2', '1001', 'owner', 'changed', 'owner/changed', 'Changed README', 'Rust', '[]', 'https://github.com/owner/changed', 10, 1, '2026-01-03T00:00:00Z'),
  ('1001:3', '1001', 'owner', 'missing-ai', 'owner/missing-ai', 'Missing AI', 'Rust', '[]', 'https://github.com/owner/missing-ai', 10, 1, '2026-01-02T00:00:00Z'),
  ('1001:4', '1001', 'owner', 'missing-readme', 'owner/missing-readme', 'Missing README', 'Rust', '[]', 'https://github.com/owner/missing-readme', 10, 1, '2026-01-01T00:00:00Z');
INSERT INTO repo_readmes (repo_id, raw_markdown, content_hash, source_path, fetched_at)
VALUES
  ('1001:1', '# Current', 'hash-current', 'README.md', '2026-01-04T00:00:00Z'),
  ('1001:2', '# Changed', 'hash-new', 'README.md', '2026-01-03T00:00:00Z'),
  ('1001:3', '# Missing AI', 'hash-missing-ai', 'README.md', '2026-01-02T00:00:00Z');
INSERT INTO repo_ai_documents (repo_id, summary_zh, model, prompt_version, source_hash, generated_at)
VALUES
  ('1001:1', '已是最新', 'test-model', 'v1', 'hash-current', '2026-01-04T00:00:00Z'),
  ('1001:2', '旧摘要', 'test-model', 'v1', 'hash-old', '2026-01-03T00:00:00Z'),
  ('1001:4', '等待补抓 README', 'test-model', 'v1', 'hash-old-readme', '2026-01-01T00:00:00Z');
"#,
        )
        .expect("写入 AI 增量候选测试数据");

    let candidates = storage
        .list_repositories_requiring_ai_document("1001")
        .expect("应能读取 AI 增量候选");

    assert_eq!(
        candidates
            .iter()
            .map(|repository| repository.id.as_str())
            .collect::<Vec<_>>(),
        vec!["1001:2", "1001:3", "1001:4"]
    );
}

fn legacy_ai_document_storage() -> (Scratch, AppStorage) {
    let (scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, html_url, starred_at)
VALUES
  ('1001:A', '1001', 'owner', 'card-changed', 'owner/card-changed', 'https://github.com/owner/card-changed', '2026-01-06T00:00:00Z'),
  ('1001:B', '1001', 'owner', 'card-no-readme', 'owner/card-no-readme', 'https://github.com/owner/card-no-readme', '2026-01-05T00:00:00Z'),
  ('1001:C', '1001', 'owner', 'legacy-null', 'owner/legacy-null', 'https://github.com/owner/legacy-null', '2026-01-02T00:00:00Z'),
  ('1001:D', '1001', 'owner', 'legacy-empty', 'owner/legacy-empty', 'https://github.com/owner/legacy-empty', '2026-01-04T00:00:00Z'),
  ('1001:E', '1001', 'owner', 'missing-ai', 'owner/missing-ai', 'https://github.com/owner/missing-ai', '2026-01-03T00:00:00Z'),
  ('1001:F', '1001', 'owner', 'legacy-current', 'owner/legacy-current', 'https://github.com/owner/legacy-current', '2026-01-01T00:00:00Z');
INSERT INTO repo_readmes (repo_id, raw_markdown, content_hash, source_path, fetched_at)
VALUES
  ('1001:A', '# A', 'hash-new', 'README.md', '2026-01-01T00:00:00Z'),
  ('1001:C', '# C', 'hash-new', 'README.md', '2026-01-01T00:00:00Z'),
  ('1001:D', '# D', 'hash-new', 'README.md', '2026-01-01T00:00:00Z'),
  ('1001:E', '# E', 'hash-new', 'README.md', '2026-01-01T00:00:00Z'),
  ('1001:F', '# F', 'hash-current', 'README.md', '2026-01-01T00:00:00Z');
INSERT INTO repo_ai_documents (repo_id, summary_zh, readme_zh, keywords_json, suggested_tags_json, model, prompt_version, source_hash, input_tokens, output_tokens, generated_at, card_json)
VALUES
  ('1001:A', '新版摘要', '新版中文说明', '["原关键词"]', '["原标签"]', 'card-model', 'card-v3', 'hash-old', 321, 45, '2026-01-01T00:00:00Z', '{"x":1}'),
  ('1001:B', '没有 README 的卡', NULL, '[]', '[]', 'card-model', 'readme-summary-v1', 'hash-old', 1, 2, '2026-01-01T00:00:00Z', '{"x":2}'),
  ('1001:C', '旧摘要', '旧中文说明', '["旧关键词"]', '["旧标签"]', 'old-model', 'card-v3', 'hash-old', 3, 4, '2026-01-01T00:00:00Z', NULL),
  ('1001:D', '旧摘要', '旧中文说明', '["旧关键词"]', '["旧标签"]', 'old-model', 'v1', 'hash-old', 5, 6, '2026-01-01T00:00:00Z', ''),
  ('1001:F', '已是最新', NULL, '[]', '[]', 'old-model', 'v1', 'hash-current', 7, 8, '2026-01-01T00:00:00Z', NULL);
"#,
        )
        .expect("写入新版与旧版文档夹具");
    (scratch, storage)
}

#[test]
fn ai_document_candidates_exclude_nonempty_card_documents() {
    let (_scratch, storage) = legacy_ai_document_storage();
    let candidates = storage
        .list_repositories_requiring_ai_document("1001")
        .expect("读取旧版 AI 候选");

    assert_eq!(
        candidates
            .iter()
            .map(|repository| repository.id.as_str())
            .collect::<Vec<_>>(),
        vec!["1001:D", "1001:E", "1001:C"]
    );
}

#[test]
fn has_card_document_requires_nonempty_card_json() {
    let (_scratch, storage) = legacy_ai_document_storage();

    assert!(storage.has_card_document("1001:A").expect("检查新版说明"));
    assert!(storage
        .has_card_document("1001:B")
        .expect("检查无 README 的新版说明"));
    assert!(!storage.has_card_document("1001:C").expect("检查 NULL 文档"));
    assert!(!storage
        .has_card_document("1001:D")
        .expect("检查空字符串文档"));
    assert!(!storage
        .has_card_document("1001:E")
        .expect("检查没有文档的收藏"));
}

#[test]
fn legacy_ai_document_save_preserves_cards_and_updates_legacy_documents() {
    let (_scratch, storage) = legacy_ai_document_storage();
    #[derive(Debug, PartialEq)]
    struct Document {
        summary: String,
        readme: Option<String>,
        keywords: String,
        suggested_tags: String,
        model: String,
        prompt_version: String,
        source_hash: String,
        input_tokens: i64,
        output_tokens: i64,
        generated_at: String,
        card_json: Option<String>,
    }
    let db = connection(&storage);
    let read_document = |repo_id: &str| {
        db.query_row(
            "SELECT summary_zh, readme_zh, keywords_json, suggested_tags_json, model,
                    prompt_version, source_hash, input_tokens, output_tokens, generated_at, card_json
             FROM repo_ai_documents WHERE repo_id = ?1",
            [repo_id],
            |r| Ok(Document {
                summary: r.get(0)?, readme: r.get(1)?, keywords: r.get(2)?,
                suggested_tags: r.get(3)?, model: r.get(4)?, prompt_version: r.get(5)?,
                source_hash: r.get(6)?, input_tokens: r.get(7)?, output_tokens: r.get(8)?,
                generated_at: r.get(9)?, card_json: r.get(10)?,
            }),
        ).expect("读取文档原始列")
    };
    let keywords = vec!["替换关键词".to_owned()];
    let suggested_tags = vec!["替换标签".to_owned()];
    let save_legacy_document = |repo_id: &str| {
        storage.save_repository_ai_document(RepositoryAiDocumentInput {
            repository_id: repo_id,
            summary_zh: "替换摘要",
            readme_zh: Some("替换中文说明"),
            keywords: &keywords,
            suggested_tags: &suggested_tags,
            model: "legacy-model",
            prompt_version: "readme-summary-v1",
            source_hash: "replacement-hash",
            input_tokens: 987,
            output_tokens: 654,
        })
    };

    let before = read_document("1001:A");
    save_legacy_document("1001:A").expect("保护新版说明时也应返回 Ok");
    let after = read_document("1001:A");
    assert_eq!(after, before, "新版说明的所有原始列均不得改变");

    for repo_id in ["1001:C", "1001:D"] {
        let before = read_document(repo_id);
        save_legacy_document(repo_id).expect("旧文档应正常覆盖");
        let after = read_document(repo_id);
        assert_ne!(after.generated_at, before.generated_at);
        assert!(!after.generated_at.is_empty());
        assert_eq!(
            after,
            Document {
                summary: "替换摘要".into(),
                readme: Some("替换中文说明".into()),
                keywords: r#"["替换关键词"]"#.into(),
                suggested_tags: r#"["替换标签"]"#.into(),
                model: "legacy-model".into(),
                prompt_version: "readme-summary-v1".into(),
                source_hash: "replacement-hash".into(),
                input_tokens: 987,
                output_tokens: 654,
                generated_at: after.generated_at.clone(),
                card_json: before.card_json,
            },
            "{repo_id} 的旧字段应正常更新"
        );
    }
}

#[test]
fn repository_detail_reads_persisted_readme_and_ai_document() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES ('1001:42', '1001', 'owner', 'repo', '演示仓库', '可验证 README 与 AI 摘要持久化', 'TypeScript', '["ai","tools"]', 'https://github.com/owner/repo', 10, 1, '2026-01-01T00:00:00Z');
"#,
        )
        .expect("写入测试仓库");

    storage
        .save_readme(&ReadmeDocument {
            repo_id: "1001:42".to_owned(),
            raw_markdown: "# README\n\n真实说明".to_owned(),
            content_hash: "readme-hash".to_owned(),
            source_path: "README.md".to_owned(),
            fetched_at: "2026-01-01T00:00:00Z".to_owned(),
        })
        .expect("保存 README");
    storage
        .save_repository_ai_document(RepositoryAiDocumentInput {
            repository_id: "1001:42",
            summary_zh: "这是中文摘要",
            readme_zh: Some("这是 README 中文整理"),
            keywords: &["关键词".to_owned(), "工具".to_owned()],
            suggested_tags: &["AI 工具".to_owned(), "开发效率".to_owned()],
            model: "gpt-test",
            prompt_version: "v1",
            source_hash: "readme-hash",
            input_tokens: 321,
            output_tokens: 45,
        })
        .expect("保存 AI 文档");

    let detail = storage
        .get_repository_detail("1001:42", "1001")
        .expect("读取仓库详情");
    let readme = detail.readme.expect("详情应包含 README");
    let ai_document = detail.ai_document.expect("详情应包含 AI 文档");

    assert_eq!(readme.raw_markdown, "# README\n\n真实说明");
    assert_eq!(readme.content_hash, "readme-hash");
    assert_eq!(readme.source_path, "README.md");
    assert_eq!(ai_document.summary_zh, "这是中文摘要");
    assert_eq!(
        ai_document.readme_zh.as_deref(),
        Some("这是 README 中文整理")
    );
    assert_eq!(ai_document.input_tokens, 321);
    assert_eq!(ai_document.output_tokens, 45);
    assert_eq!(ai_document.keywords, vec!["关键词", "工具"]);
    assert_eq!(ai_document.suggested_tags, vec!["AI 工具", "开发效率"]);
    assert_eq!(ai_document.model, "gpt-test");
    assert_eq!(ai_document.prompt_version, "v1");
    assert_eq!(ai_document.source_hash, "readme-hash");
}

#[test]
fn list_repository_tagging_sources_reads_all_repositories_without_limit() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
WITH RECURSIVE numbers(n) AS (
  SELECT 1
  UNION ALL
  SELECT n + 1 FROM numbers WHERE n < 1002
)
INSERT INTO repositories (id, account_id, owner, name, full_name, topics_json, html_url, stars_count, forks_count, starred_at)
SELECT
  '1001:' || n,
  '1001',
  'owner',
  'repo' || n,
  'owner/repo' || n,
  '[]',
  'https://github.com/owner/repo' || n,
  n,
  0,
  '2026-01-01T00:00:00Z'
FROM numbers;
"#,
        )
        .expect("写入超过一千个测试仓库");

    let all_sources = storage
        .list_repository_tagging_sources("1001", None)
        .expect("无 limit 时应读取全部标签源");
    let limited_sources = storage
        .list_repository_tagging_sources("1001", Some(10))
        .expect("显式 limit 应生效");

    assert_eq!(all_sources.len(), 1002);
    assert_eq!(limited_sources.len(), 10);
    assert_eq!(all_sources[0].full_name, "owner/repo1002");
}

#[test]
fn export_repository_library_snapshot_includes_active_repositories() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at, pushed_at, sync_status)
VALUES
  ('1001:1', '1001', 'owner', 'active', 'owner/active', 'active repo', 'Rust', '["cli","ai"]', 'https://github.com/owner/active', 10, 1, '2026-01-02T00:00:00Z', '2026-01-03T00:00:00Z', 'active'),
  ('1001:2', '1001', 'owner', 'removed', 'owner/removed', 'removed repo', 'TypeScript', '[]', 'https://github.com/owner/removed', 20, 2, '2026-01-01T00:00:00Z', NULL, 'removed');
INSERT INTO tags (id, account_id, name, color)
VALUES ('tag-1', '1001', '工具', '#3b82f6');
INSERT INTO annotations (repo_id, account_id, note_md, read_status)
VALUES ('1001:1', '1001', 'active note', 'later');
INSERT INTO repo_tags (repo_id, tag_id)
VALUES ('1001:1', 'tag-1');
"#,
        )
        .expect("写入仓库快照测试数据");

    let snapshot = storage
        .export_repository_library_snapshot("1001")
        .expect("导出仓库快照");

    assert_eq!(snapshot.repositories.len(), 1);
    assert_eq!(snapshot.repositories[0].full_name, "owner/active");
    assert_eq!(snapshot.repositories[0].topics, vec!["cli", "ai"]);
    assert_eq!(snapshot.repositories[0].note_markdown, "active note");
    assert_eq!(snapshot.repositories[0].read_status, "later");
    assert_eq!(snapshot.repositories[0].tag_names, vec!["工具"]);
}

#[test]
fn import_repository_library_snapshot_creates_missing_repositories() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
"#,
        )
        .expect("写入测试账号");
    let snapshot = RepositoryLibrarySnapshot {
        schema_version: 1,
        exported_at: "2026-01-01T00:00:00Z".to_owned(),
        account_id: "legacy".to_owned(),
        tags: vec![AnnotationSnapshotTag {
            name: "工具".to_owned(),
            color: Some("#3b82f6".to_owned()),
        }],
        repositories: vec![RepositoryLibrarySnapshotRepository {
            github_repository_id: None,
            full_name: "owner/repo".to_owned(),
            owner: "owner".to_owned(),
            name: "repo".to_owned(),
            description: Some("demo".to_owned()),
            language: Some("Rust".to_owned()),
            topics: vec!["cli".to_owned()],
            html_url: "https://github.com/owner/repo".to_owned(),
            stars_count: 42,
            forks_count: 3,
            starred_at: "2026-01-02T00:00:00Z".to_owned(),
            pushed_at: Some("2026-01-03T00:00:00Z".to_owned()),
            note_markdown: "shared note".to_owned(),
            read_status: "read".to_owned(),
            tag_names: vec!["工具".to_owned()],
        }],
    };

    let summary = storage
        .import_repository_library_snapshot("1001", &snapshot)
        .expect("导入仓库快照");
    assert_eq!(summary.repository_count, 1);
    assert_eq!(summary.created_repository_count, 1);
    assert_eq!(summary.updated_repository_count, 0);

    let row: (String, String, String, i64) = connection(&storage)
        .query_row(
            "SELECT r.id, r.sync_status, a.note_md,
                    (SELECT COUNT(*) FROM repo_tags rt WHERE rt.repo_id = r.id)
             FROM repositories r JOIN annotations a ON a.repo_id = r.id AND a.account_id = r.account_id
             WHERE r.account_id = ?1 AND r.full_name = ?2",
            ["1001", "owner/repo"],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).expect("读取导入结果");
    assert_eq!(
        row,
        (
            "imported:1001:owner/repo".to_owned(),
            "active".to_owned(),
            "shared note".to_owned(),
            1
        )
    );
}

#[test]
fn import_repository_library_snapshot_merges_existing_full_name() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, topics_json, html_url, stars_count, forks_count, starred_at, sync_status)
VALUES ('1001:42', '1001', 'owner', 'repo', 'owner/repo', '[]', 'https://github.com/owner/repo', 1, 0, '2026-01-01T00:00:00Z', 'active');
INSERT INTO annotations (repo_id, account_id, note_md, read_status)
VALUES ('1001:42', '1001', 'old note', 'unread');
"#,
        )
        .expect("写入现有仓库");
    let snapshot = RepositoryLibrarySnapshot {
        schema_version: 1,
        exported_at: "2026-01-01T00:00:00Z".to_owned(),
        account_id: "legacy".to_owned(),
        tags: Vec::new(),
        repositories: vec![RepositoryLibrarySnapshotRepository {
            github_repository_id: None,
            full_name: "OWNER/REPO".to_owned(),
            owner: "OWNER".to_owned(),
            name: "REPO".to_owned(),
            description: Some("updated".to_owned()),
            language: Some("TypeScript".to_owned()),
            topics: Vec::new(),
            html_url: "https://github.com/OWNER/REPO".to_owned(),
            stars_count: 99,
            forks_count: 5,
            starred_at: "2026-02-02T00:00:00Z".to_owned(),
            pushed_at: None,
            note_markdown: "new note".to_owned(),
            read_status: "later".to_owned(),
            tag_names: Vec::new(),
        }],
    };

    let summary = storage
        .import_repository_library_snapshot("1001", &snapshot)
        .expect("合并仓库快照");
    assert_eq!(summary.created_repository_count, 0);
    assert_eq!(summary.updated_repository_count, 1);

    let row: (i64, String, String, String) = connection(&storage)
        .query_row(
            "SELECT (SELECT COUNT(*) FROM repositories WHERE account_id = ?1 AND lower(full_name) = ?2),
                    r.id, a.note_md, a.read_status
             FROM repositories r JOIN annotations a ON a.repo_id = r.id AND a.account_id = r.account_id
             WHERE r.account_id = ?1 AND r.id = ?3",
            ["1001", "owner/repo", "1001:42"],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).expect("读取合并结果");
    assert_eq!(
        row,
        (
            1,
            "1001:42".to_owned(),
            "new note".to_owned(),
            "later".to_owned()
        )
    );
}

#[test]
fn imported_repository_library_row_merges_with_future_github_sync() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
"#,
        )
        .expect("写入测试账号");
    let snapshot = RepositoryLibrarySnapshot {
        schema_version: 1,
        exported_at: "2026-01-01T00:00:00Z".to_owned(),
        account_id: "legacy".to_owned(),
        tags: Vec::new(),
        repositories: vec![RepositoryLibrarySnapshotRepository {
            github_repository_id: Some("42".into()),
            full_name: "owner/repo".to_owned(),
            owner: "owner".to_owned(),
            name: "repo".to_owned(),
            description: None,
            language: None,
            topics: Vec::new(),
            html_url: "https://github.com/owner/repo".to_owned(),
            stars_count: 1,
            forks_count: 0,
            starred_at: "2026-01-02T00:00:00Z".to_owned(),
            pushed_at: None,
            note_markdown: "imported note".to_owned(),
            read_status: "read".to_owned(),
            tag_names: Vec::new(),
        }],
    };
    storage
        .import_repository_library_snapshot("1001", &snapshot)
        .expect("导入仓库快照");
    storage
        .sync_fixture(&[StarredRepository {
            id: "1001:42".to_owned(),
            account_id: "1001".to_owned(),
            owner: "owner".to_owned(),
            name: "repo".to_owned(),
            full_name: "owner/repo".to_owned(),
            description: Some("real sync".to_owned()),
            language: Some("Rust".to_owned()),
            topics_json: r#"["synced"]"#.to_owned(),
            html_url: "https://github.com/owner/repo".to_owned(),
            stars_count: 100,
            forks_count: 7,
            starred_at: "2026-02-02T00:00:00Z".to_owned(),
            pushed_at: Some("2026-02-03T00:00:00Z".to_owned()),
            license_spdx: None,
            license_name: None,
            archived: None,
        }])
        .expect("GitHub 同步应按相同稳定 ID 合并导入仓库");

    let row: (i64, String, i64, String) = connection(&storage)
        .query_row(
            "SELECT (SELECT COUNT(*) FROM repositories WHERE account_id = ?1 AND full_name = ?2),
                    r.id, r.stars_count, a.note_md
             FROM repositories r JOIN annotations a ON a.repo_id = r.id AND a.account_id = r.account_id
             WHERE r.account_id = ?1 AND r.full_name = ?2",
            ["1001", "owner/repo"],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).expect("读取同步合并结果");
    assert_eq!(
        row,
        (1, "1001:42".to_owned(), 100, "imported note".to_owned())
    );
}

#[test]
fn readme_retry_matches_exact_account_and_name_beyond_first_page() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts(id,login,token_ref) VALUES ('1','first','test'),('2','second','test');
INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at)
VALUES ('legacy:1','1','fixture','old','fixture/old','https://example.invalid/old','2025-01-01'),
   ('legacy:2','2','fixture','old','fixture/old','https://example.invalid/old','2026-01-01');
WITH RECURSIVE newer(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM newer WHERE n<80)
INSERT INTO repositories(id,account_id,owner,name,full_name,description,html_url,starred_at)
SELECT 'recent:'||n,'1','fixture','recent-'||n,'fixture/recent-'||n,'参考 fixture/old',
   'https://example.invalid/'||n,'2026-01-01' FROM newer;
"#,
        )
        .unwrap();
    let lookup = |account: &str, keyword: &str, exact: bool| {
        let mut args = serde_json::json!({
            "accountId": account, "keyword": keyword, "limit": 80, "offset": 0
        });
        if exact {
            args["exactFullName"] = true.into();
        }
        crate::query_repository_page(&storage, serde_json::from_value(args).unwrap())
    };
    let normal = lookup("1", "fixture/old", false).unwrap();
    assert_eq!((normal.total_count, normal.items.len()), (81, 80));
    assert!(normal.items.iter().all(|row| row.id.starts_with("recent:")));
    for account in ["1", "2"] {
        let page = lookup(account, "fixture/old", true).unwrap();
        assert_eq!((page.total_count, page.items.len()), (1, 1));
        assert_eq!(page.items[0].id, format!("legacy:{account}"));
        assert_eq!(page.items[0].account_id, account);
    }
    assert!(lookup("1", "fixture/%", true).unwrap().items.is_empty());
    assert!(lookup("1", " ", true).is_err());
    assert!(lookup("", "fixture/old", true).is_err());
    connection(&storage)
        .execute_batch("UPDATE repositories SET sync_status='removed' WHERE id='legacy:1';")
        .unwrap();
    assert!(lookup("1", "fixture/old", true).unwrap().items.is_empty());
    assert_eq!(
        lookup("2", "fixture/old", true).unwrap().items[0].id,
        "legacy:2"
    );
}

#[test]
fn repository_page_sparse_filters_keep_named_values_and_paging_boundaries() {
    let (_scratch, storage) = temp_storage();
    let db = connection(&storage);
    let literal = r"50%_owner's\docs";
    for account in ["A", "B"] {
        seed_account(&db, account);
    }
    for (id, account, language, description) in [
        ("a", "A", None, literal),
        ("b", "B", Some(""), literal),
        ("c", "A", Some("  "), literal),
        ("read", "A", None, literal),
        ("rust", "A", Some("Rust"), literal),
        ("near", "A", None, r"50xxowner's\docs"),
    ] {
        seed_repository(
            &db,
            id,
            account,
            &format!("demo/{id}"),
            Some(description),
            language,
            "2026-01-01",
        );
    }
    db.execute(
        "INSERT INTO annotations (repo_id,account_id,read_status) VALUES ('read','A','in_use')",
        [],
    )
    .unwrap();

    let page = |account_id, limit, offset| {
        storage.list_repository_page(
            limit,
            offset,
            RepositoryListFilters {
                account_id,
                keyword: Some(literal),
                language: Some("其他"),
                tag_id: Some(" \t"),
                reading_status: Some("unread"),
            },
        )
    };
    let max_offset = usize::try_from(i64::MAX).unwrap_or(usize::MAX);
    for (account, limit, offset, effective_limit, count, ids) in [
        (Some(" "), 0, 1, 1, 3, &["b"][..]),
        (Some("A"), 2, 1, 2, 2, &["c"]),
        (None, 5001, 3, 5000, 3, &[]),
        (Some("B"), 1, max_offset, 1, 1, &[]),
    ] {
        let page = page(account, limit, offset).unwrap();
        assert_eq!(
            (page.limit, page.offset, page.total_count),
            (effective_limit, offset, count)
        );
        let actual: Vec<_> = page.items.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(actual, ids);
    }
    if let Some(overflow) = max_offset.checked_add(1) {
        assert_eq!(
            page(None, 2, overflow).err().as_deref(),
            Some("SQLite 查询读取失败：datatype mismatch")
        );
    }
}

#[test]
fn list_repository_page_applies_keyword_language_and_tag_intersection() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES
  ('1001:1', '1001', 'owner', 'react-ui', 'owner/react-ui', 'React UI toolkit', 'TypeScript', '["react","ui"]', 'https://github.com/owner/react-ui', 10, 1, '2026-01-03T00:00:00Z'),
  ('1001:2', '1001', 'owner', 'react-python', 'owner/react-python', 'React helper in Python', 'Python', '["react"]', 'https://github.com/owner/react-python', 9, 1, '2026-01-02T00:00:00Z'),
  ('1001:3', '1001', 'owner', 'plain-ui', 'owner/plain-ui', 'Plain UI toolkit', 'TypeScript', '["ui"]', 'https://github.com/owner/plain-ui', 8, 1, '2026-01-01T00:00:00Z'),
  ('1001:4', '1001', 'owner', 'unknown-language', 'owner/unknown-language', 'No detected language', NULL, '[]', 'https://github.com/owner/unknown-language', 7, 1, '2026-01-05T00:00:00Z'),
  ('1001:5', '1001', 'owner', 'blank-language', 'owner/blank-language', 'Blank language', '', '[]', 'https://github.com/owner/blank-language', 6, 1, '2026-01-04T00:00:00Z'),
  ('1001:6', '1001', 'owner', 'whitespace-language', 'owner/whitespace-language', 'Whitespace language', '   ', '[]', 'https://github.com/owner/whitespace-language', 5, 1, '2026-01-03T00:00:00Z');
INSERT INTO tags (id, account_id, name) VALUES ('tag-ui', '1001', 'UI');
INSERT INTO repo_tags (repo_id, tag_id) VALUES ('1001:1', 'tag-ui');
INSERT INTO repo_tags (repo_id, tag_id) VALUES ('1001:2', 'tag-ui');
INSERT INTO annotations (repo_id, account_id, note_md, read_status)
VALUES
  ('1001:1', '1001', '已纳入 Fox 日常工具链', 'in_use'),
  ('1001:2', '1001', '待评估 Python 辅助能力', 'want_to_try');
"#,
        )
        .expect("写入筛选测试数据");

    let page = storage
        .list_repository_page(
            20,
            0,
            RepositoryListFilters {
                account_id: Some("1001"),
                keyword: Some("react"),
                language: Some("TypeScript"),
                tag_id: Some("tag-ui"),
                reading_status: None,
            },
        )
        .expect("组合筛选应可执行");

    assert_eq!(page.total_count, 1);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "1001:1");
    assert_eq!(page.items[0].full_name, "owner/react-ui");
    assert_eq!(page.items[0].reading_status, "in_use");
    assert_eq!(page.items[0].tag_ids, vec!["tag-ui".to_owned()]);
    assert_eq!(page.items[0].tag_names, vec!["UI".to_owned()]);

    let status_page = storage
        .list_repository_page(
            20,
            0,
            RepositoryListFilters {
                account_id: Some("1001"),
                keyword: None,
                language: None,
                tag_id: None,
                reading_status: Some("want_to_try"),
            },
        )
        .expect("选型状态筛选应可执行");
    assert_eq!(status_page.total_count, 1);
    assert_eq!(status_page.items[0].id, "1001:2");
    assert_eq!(status_page.items[0].reading_status, "want_to_try");

    let other_language_page = storage
        .list_repository_page(
            20,
            0,
            RepositoryListFilters {
                account_id: Some("1001"),
                keyword: None,
                language: Some("其他"),
                tag_id: None,
                reading_status: None,
            },
        )
        .expect("其他语言筛选应匹配未识别语言仓库");
    assert_eq!(other_language_page.total_count, 3);
    assert_eq!(
        other_language_page
            .items
            .iter()
            .map(|repository| repository.id.as_str())
            .collect::<Vec<_>>(),
        vec!["1001:4", "1001:5", "1001:6"]
    );

    let typescript_page = storage
        .list_repository_page(
            20,
            0,
            RepositoryListFilters {
                account_id: Some("1001"),
                keyword: None,
                language: Some("TypeScript"),
                tag_id: None,
                reading_status: None,
            },
        )
        .expect("普通语言筛选仍应精确匹配");
    assert_eq!(typescript_page.total_count, 2);
    assert!(typescript_page
        .items
        .iter()
        .all(|repository| repository.language.as_deref() == Some("TypeScript")));
}

#[test]
fn list_repository_page_matches_keyword_across_readme_ai_and_tags() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES
  ('1001:1', '1001', 'owner', 'plain', 'owner/plain', '基础仓库', 'TypeScript', '[]', 'https://github.com/owner/plain', 10, 1, '2026-01-03T00:00:00Z'),
  ('1001:2', '1001', 'owner', 'other', 'owner/other', '无关仓库', 'Go', '[]', 'https://github.com/owner/other', 8, 1, '2026-01-02T00:00:00Z');
INSERT INTO repo_readmes (repo_id, raw_markdown, content_hash, source_path, fetched_at)
VALUES ('1001:1', 'This README explains vector-search indexing.', 'readme-hash', 'README.md', '2026-01-01T00:00:00Z');
INSERT INTO repo_ai_documents (repo_id, summary_zh, keywords_json, suggested_tags_json, model, prompt_version, source_hash, generated_at)
VALUES ('1001:1', '适合构建向量检索索引。', '["向量检索","索引"]', '["知识库"]', 'gpt-test', 'v1', 'readme-hash', '2026-01-01T00:00:00Z');
INSERT INTO tags (id, account_id, name) VALUES ('tag-knowledge', '1001', '知识库');
INSERT INTO repo_tags (repo_id, tag_id) VALUES ('1001:1', 'tag-knowledge');
"#,
        )
        .expect("写入知识筛选测试数据");

    let readme_page = storage
        .list_repository_page(
            20,
            0,
            RepositoryListFilters {
                account_id: Some("1001"),
                keyword: Some("vector-search"),
                language: None,
                tag_id: None,
                reading_status: None,
            },
        )
        .expect("README 关键词筛选应可执行");
    let ai_page = storage
        .list_repository_page(
            20,
            0,
            RepositoryListFilters {
                account_id: Some("1001"),
                keyword: Some("向量检索"),
                language: None,
                tag_id: None,
                reading_status: None,
            },
        )
        .expect("AI 关键词筛选应可执行");
    let tag_page = storage
        .list_repository_page(
            20,
            0,
            RepositoryListFilters {
                account_id: Some("1001"),
                keyword: Some("知识库"),
                language: None,
                tag_id: None,
                reading_status: None,
            },
        )
        .expect("标签关键词筛选应可执行");

    assert_eq!(readme_page.items[0].id, "1001:1");
    assert_eq!(ai_page.items[0].id, "1001:1");
    assert_eq!(tag_page.items[0].id, "1001:1");
    assert_eq!(readme_page.total_count, 1);
    assert_eq!(ai_page.total_count, 1);
    assert_eq!(tag_page.total_count, 1);
}
