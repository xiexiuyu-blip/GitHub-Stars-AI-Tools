use super::super::{
    remove_legacy_sqlite_database_files, AiTagAssignment, RepositoryListFilters,
    SQLITE_DATABASE_FILE_NAME,
};
use super::{connection, seed_account, seed_repository, temp_storage, AppStorage, Scratch};
use crate::github::ReadmeDocument;
use rusqlite::Connection;
use serde_json::json;

fn install_sidecars(path: &std::path::Path) -> [std::path::PathBuf; 3] {
    let name = path.file_name().unwrap().to_str().unwrap();
    ["-wal", "-shm", "-journal"].map(|suffix| {
        let sidecar = path.with_file_name(format!("{name}{suffix}"));
        std::fs::write(&sidecar, b"legacy sqlite sidecar").unwrap();
        sidecar
    })
}

#[test]
fn initialization_preserves_incompatible_local_test_database() {
    let scratch = Scratch::database();
    let storage = AppStorage::for_test(scratch.to_path_buf());
    connection(&storage).execute_batch("
        CREATE TABLE schema_migrations (version TEXT PRIMARY KEY, name TEXT NOT NULL, applied_at TEXT NOT NULL);
        INSERT INTO schema_migrations VALUES ('001', 'initial_schema', '2026-01-01T00:00:00Z');
        CREATE TABLE repo_ai_documents (repo_id TEXT PRIMARY KEY, summary_zh TEXT NOT NULL);
        INSERT INTO repo_ai_documents VALUES ('legacy-repo', '旧测试数据');"
    ).expect("准备不兼容的测试库");
    install_sidecars(&scratch);
    assert!(storage.migrate().is_err(), "不兼容旧库应报告迁移错误");
    let db = connection(&storage);
    let count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM repo_ai_documents WHERE repo_id = ?1",
            ["legacy-repo"],
            |r| r.get(0),
        )
        .expect("应能确认旧测试数据仍在");
    let summary: String = db
        .query_row(
            "SELECT summary_zh FROM repo_ai_documents WHERE repo_id = ?1",
            ["legacy-repo"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    assert_eq!(summary, "旧测试数据");
}

const MISSING_SCHEMA: &str = "本地数据库初始化后仍缺少当前版本所需表结构";

#[test]
fn schema_diagnostic_corrupt_file_fails_during_migration_without_cleanup() {
    let scratch = Scratch::database();
    let bytes = b"not a SQLite database; private-fixture-content";
    std::fs::write(&*scratch, bytes).unwrap();
    let sidecars = install_sidecars(&scratch);
    // SQLite 自身可能回收格式无效的日志；与直接读取同样坏库的结果逐文件比较。
    let control = Scratch::database();
    std::fs::write(&*control, bytes).unwrap();
    let control_sidecars = install_sidecars(&control);
    let cause = Connection::open(&control)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap_err();
    let storage = AppStorage::for_test(scratch.to_path_buf());

    let error = storage.migrate().unwrap_err();
    assert!(error.contains("SQLite 迁移表检查失败"), "{error}");
    assert!(cause.to_string().contains("file is not a database"));
    assert!(error.contains(&cause.to_string()), "{error}");
    assert!(!error.contains(MISSING_SCHEMA));
    assert!(!error.contains("private-fixture-content"));
    assert!(!error.contains(scratch.to_str().unwrap()));
    assert_eq!(std::fs::read(&*scratch).unwrap(), bytes);
    for (actual, reference) in sidecars.into_iter().zip(control_sidecars) {
        assert_eq!(
            actual.try_exists().unwrap(),
            reference.try_exists().unwrap()
        );
        if reference.is_file() {
            assert_eq!(
                std::fs::read(actual).unwrap(),
                std::fs::read(reference).unwrap()
            );
        }
    }
}

fn assert_incomplete_current_schema(change: &str, expected: &str, repair: &str) {
    let (scratch, storage) = temp_storage();
    let db = connection(&storage);
    seed_account(&db, "private-fixture-login");
    db.execute_batch(change).unwrap();
    let name = scratch.file_name().unwrap().to_str().unwrap();
    let wal = scratch.with_file_name(format!("{name}-wal"));
    let shm = scratch.with_file_name(format!("{name}-shm"));
    let wal_before = std::fs::read(&wal).expect("夹具的写连接应持有真实 WAL");
    assert!(shm.is_file());

    let error = storage.migrate().unwrap_err();
    assert!(error.starts_with(MISSING_SCHEMA), "{error}");
    assert!(error.contains(expected), "{error}");
    assert!(!error.contains("private"));
    assert!(!error.contains(scratch.to_str().unwrap()));
    assert_eq!(std::fs::read(wal).unwrap(), wal_before);
    assert!(shm.is_file());
    let login: String = connection(&storage)
        .query_row("SELECT login FROM github_accounts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(login, "private-fixture-login");

    db.execute_batch(repair).unwrap();
    storage.migrate().expect("修正结构后原库可重试");
}

#[test]
fn schema_diagnostic_current_marker_reports_missing_table() {
    assert_incomplete_current_schema(
        "ALTER TABLE github_recommendation_candidates RENAME TO private_fixture_table",
        "缺少表 github_recommendation_candidates",
        "ALTER TABLE private_fixture_table RENAME TO github_recommendation_candidates",
    );
}

#[test]
fn schema_diagnostic_current_marker_reports_missing_column() {
    assert_incomplete_current_schema(
        "ALTER TABLE github_recommendation_candidates RENAME COLUMN rationale_zh TO private_fixture_column",
        "缺少列 github_recommendation_candidates.rationale_zh",
        "ALTER TABLE github_recommendation_candidates RENAME COLUMN private_fixture_column TO rationale_zh",
    );
}

#[test]
fn schema_diagnostic_failed_table_info_is_not_a_missing_table() {
    let (_scratch, storage) = temp_storage();
    let db = connection(&storage);
    db.execute_batch(
        "ALTER TABLE repo_readmes RENAME TO saved_readmes;
         CREATE VIEW repo_readmes AS SELECT * FROM private_fixture_source;",
    )
    .unwrap();
    // 迁移记录完好；查询此视图的元数据时，SQLite 才会解析其已失效的来源。
    let sqlite_error = db
        .query_row(
            "SELECT name FROM pragma_table_info('repo_readmes')",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap_err();
    assert!(sqlite_error.to_string().contains("private_fixture_source"));

    let error = storage.migrate().unwrap_err();
    assert!(!error.contains(MISSING_SCHEMA), "{error}");
    assert!(error.contains("SQLite 表结构读取失败"), "{error}");
    assert!(error.contains("repo_readmes"), "{error}");
    assert!(
        error.contains(&sqlite_error.sqlite_error().unwrap().to_string()),
        "{error}"
    );
    assert!(!error.contains("private_fixture_source"));
    assert!(!error.contains(storage.database_path().to_str().unwrap()));
}

#[test]
fn startup_removes_legacy_local_test_database_without_migrating() {
    let data_dir = Scratch::directory();
    let old_db = data_dir.join("stars-ai-tools.sqlite3");
    Connection::open(&old_db)
        .unwrap()
        .execute_batch(
            "
        CREATE TABLE legacy_items (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
        INSERT INTO legacy_items (name) VALUES ('old-local-data');",
        )
        .expect("准备旧命名测试库");
    let sidecars = install_sidecars(&old_db);
    remove_legacy_sqlite_database_files(&data_dir).expect("直接清理旧命名库");
    assert!(!old_db.exists());
    for path in sidecars {
        assert!(!path.exists(), "旧旁路文件未清理：{}", path.display());
    }
    assert!(
        !data_dir.join(SQLITE_DATABASE_FILE_NAME).exists(),
        "清理不应创建新库"
    );
}

#[test]
fn sqlite_batch_reads_typed_scalar_and_ordered_rows() {
    let (_scratch, storage) = temp_storage();
    connection(&storage).execute_batch("
        INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
        INSERT INTO repositories
          (id, account_id, owner, name, full_name, html_url, stars_count, starred_at, pushed_at) VALUES
          ('1001:2','1001','owner','beta','owner/beta','https://example.invalid/beta',2,'2026-01-01',NULL),
          ('1001:1','1001','owner','alpha','owner/alpha','https://example.invalid/alpha',1,'2026-01-02','2026-01-03');"
    ).expect("批量写入合成账号和仓库");
    let db = connection(&storage);
    let count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM repositories WHERE account_id = ?1",
            ["1001"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 2);
    let rows: Vec<(i64, String, Option<String>)> = db.prepare(
        "SELECT stars_count, name, pushed_at FROM repositories WHERE account_id = ?1 ORDER BY starred_at DESC",
    ).unwrap().query_map(["1001"], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap()
        .collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(
        rows,
        [
            (1, "alpha".to_owned(), Some("2026-01-03".to_owned())),
            (2, "beta".to_owned(), None),
        ]
    );
    assert_eq!(
        storage
            .count_active_repositories_for_account("1001")
            .unwrap(),
        2
    );
    let active = storage.list_active_repositories(Some("1001")).unwrap();
    let actual: Vec<_> = active
        .iter()
        .map(|r| (r.id.as_str(), r.full_name.as_str()))
        .collect();
    assert_eq!(
        actual,
        [("1001:1", "owner/alpha"), ("1001:2", "owner/beta")]
    );
}

#[test]
fn readme_round_trips_multiline_text_with_dot_prefixed_lines() {
    let (_scratch, storage) = temp_storage();
    let db = connection(&storage);
    seed_account(&db, "1001");
    seed_repository(
        &db,
        "1001:1",
        "1001",
        "owner/repo",
        None,
        None,
        "2026-01-01",
    );
    let content = "README section\n.github/workflows/ GitHub Actions workflows, including GHCR image publishing\n.中文 'quote'; \\path\n\n";
    storage
        .save_readme(&ReadmeDocument {
            repo_id: "1001:1".into(),
            raw_markdown: content.into(),
            content_hash: "hash".into(),
            source_path: "README.md".into(),
            fetched_at: "2026-01-01".into(),
        })
        .expect("保存原样多行 README");
    let reopened = AppStorage::for_test(storage.database_path().to_owned());
    let detail = reopened.get_repository_detail("1001:1", "1001").unwrap();
    assert_eq!(detail.readme.unwrap().raw_markdown, content);
}

fn filters<'a>(
    account_id: Option<&'a str>,
    keyword: Option<&'a str>,
    language: Option<&'a str>,
    tag_id: Option<&'a str>,
    reading_status: Option<&'a str>,
) -> RepositoryListFilters<'a> {
    RepositoryListFilters {
        account_id,
        keyword,
        language,
        tag_id,
        reading_status,
    }
}

fn assert_filter_ids(storage: &AppStorage, filter: RepositoryListFilters<'_>, expected: &[&str]) {
    let page = storage
        .list_repository_page(20, 0, filter)
        .expect("读取筛选结果");
    assert_eq!(page.total_count, expected.len());
    let ids: Vec<_> = page.items.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, expected);
}

#[test]
fn repository_keyword_matches_wildcards_backslash_and_quote_literally() {
    let (_scratch, storage) = temp_storage();
    let db = connection(&storage);
    seed_account(&db, "acct_1");
    for (id, description) in [
        ("a", r"50%_owner's\docs"),
        ("b", r"50x_owner's\docs"),
        ("c", r"50%Xowner's\docs"),
        ("d", r"50%_owners\docs"),
        ("e", "50%_owner'sdocs"),
    ] {
        seed_repository(
            &db,
            id,
            "acct_1",
            &format!("demo/{id}"),
            Some(description),
            None,
            "2026-01-01",
        );
    }
    let check = |keyword, ids: &[&str]| {
        assert_filter_ids(
            &storage,
            filters(Some("acct_1"), Some(keyword), None, None, None),
            ids,
        );
    };
    check("%", &["a", "c", "d", "e"]);
    check("_", &["a", "b", "d", "e"]);
    check("\\", &["a", "b", "c", "d"]);
    check("'", &["a", "b", "c", "e"]);
    check("50%_owner's", &["a", "e"]);
    check(r"50%_owner's\docs", &["a"]);
}

#[test]
fn repository_filters_intersect_account_keyword_language_tag_and_reading_status() {
    let (_scratch, storage) = temp_storage();
    let db = connection(&storage);
    seed_account(&db, "acct_1");
    seed_account(&db, "acctX1");
    let tag = r"tag_%\'";
    db.execute("INSERT INTO tags (id,account_id,name) VALUES (?1,'acct_1','工具'),('other-tag','acctX1','工具')",
        [tag]).unwrap();
    let literal = r"react 50%_owner's\docs";
    for (id, account, name, description, language, status, tag_id) in [
        (
            "a",
            "acct_1",
            "demo/shared",
            literal,
            "TypeScript",
            "in_use",
            Some(tag),
        ),
        (
            "b",
            "acct_1",
            "demo/wrong-keyword",
            r"react 50xxowner's\docs",
            "TypeScript",
            "in_use",
            Some(tag),
        ),
        (
            "c",
            "acct_1",
            "demo/wrong-language",
            literal,
            "Rust",
            "in_use",
            Some(tag),
        ),
        (
            "d",
            "acct_1",
            "demo/wrong-tag",
            literal,
            "TypeScript",
            "in_use",
            None,
        ),
        (
            "e",
            "acct_1",
            "demo/wrong-reading",
            literal,
            "TypeScript",
            "unread",
            Some(tag),
        ),
        (
            "f",
            "acct_1",
            "demo/removed",
            literal,
            "TypeScript",
            "in_use",
            Some(tag),
        ),
        (
            "g",
            "acctX1",
            "demo/shared",
            literal,
            "TypeScript",
            "in_use",
            Some("other-tag"),
        ),
    ] {
        seed_repository(
            &db,
            id,
            account,
            name,
            Some(description),
            Some(language),
            "2026-02-01",
        );
        db.execute(
            "INSERT INTO annotations (repo_id,account_id,read_status) VALUES (?1,?2,?3)",
            [id, account, status],
        )
        .unwrap();
        if let Some(tag_id) = tag_id {
            db.execute(
                "INSERT INTO repo_tags (repo_id,tag_id) VALUES (?1,?2)",
                [id, tag_id],
            )
            .unwrap();
        }
    }
    db.execute(
        "UPDATE repositories SET sync_status = 'removed' WHERE id = ?1",
        ["f"],
    )
    .unwrap();

    let check = |q, lang, t, read, ids: &[&str]| {
        assert_filter_ids(&storage, filters(Some("acct_1"), q, lang, t, read), ids);
    };
    let (q, lang, tag, read) = (Some(literal), Some("TypeScript"), Some(tag), Some("in_use"));
    check(q, lang, tag, read, &["a"]);
    check(None, lang, tag, read, &["a", "b"]);
    check(q, None, tag, read, &["a", "c"]);
    check(q, lang, None, read, &["a", "d"]);
    check(q, lang, tag, None, &["a", "e"]);
    check(q, lang, Some("other-tag"), read, &[]);
    assert_filter_ids(
        &storage,
        filters(Some("acctX1"), q, lang, None, read),
        &["g"],
    );
}

#[test]
fn repository_pages_keep_account_fields_and_sort_before_pagination() {
    let (_scratch, storage) = temp_storage();
    let db = connection(&storage);
    seed_account(&db, "A");
    seed_account(&db, "B");
    for (id, account, name, desc, language, starred) in [
        ("a-old", "A", "demo/old", None, None, "2026-01-01"),
        (
            "a-shared",
            "A",
            "demo/Zulu",
            Some("A 的仓库"),
            Some("Rust"),
            "2026-02-01",
        ),
        (
            "b-shared",
            "B",
            "demo/Zulu",
            Some("B 的仓库"),
            None,
            "2026-03-01",
        ),
        ("a-first", "A", "demo/alpha", None, None, "2026-02-01"),
    ] {
        seed_repository(&db, id, account, name, desc, language, starred);
    }
    db.execute_batch(r#"
UPDATE repositories SET topics_json = '["桌面","sqlite"]', stars_count = 42, forks_count = 3, pushed_at = '2026-01-28' WHERE id = 'a-shared';
INSERT INTO tags (id,account_id,name) VALUES ('tag-first','A','alpha'),('tag-last','A','Zulu');
INSERT INTO repo_tags (repo_id,tag_id) VALUES ('a-shared','tag-last'),('a-shared','tag-first');
INSERT INTO annotations (account_id,repo_id,note_md,read_status) VALUES ('A','a-shared','A 的注解','in_use');
INSERT INTO repo_readmes (repo_id,raw_markdown,content_hash,source_path,fetched_at)
VALUES ('a-shared','README','hash-a','README.md','2026-02-02');
INSERT INTO repo_ai_documents (repo_id,summary_zh,keywords_json,suggested_tags_json,model,prompt_version,source_hash,generated_at)
VALUES ('a-shared','A 的摘要','["数据"]','["工具"]','test','v1','hash-a','2026-02-03');
"#).unwrap();
    let page = |account, limit, offset| {
        storage
            .list_repository_page(
                limit,
                offset,
                filters(Some(account), None, None, None, None),
            )
            .unwrap()
    };
    let first = page("A", 1, 0);
    assert_eq!(first.total_count, 3);
    assert_eq!(first.items.len(), 1);
    assert_eq!(first.items[0].id, "a-first", "同日按全名忽略大小写排序");

    let middle = serde_json::to_value(page("A", 1, 1)).unwrap();
    let expected = json!({
        "id":"a-shared","accountId":"A","owner":"demo","name":"Zulu","fullName":"demo/Zulu",
        "description":"A 的仓库","language":"Rust","topics":["桌面","sqlite"],
        "htmlUrl":"https://example.invalid/demo/Zulu","starsCount":42,"forksCount":3,
        "starredAt":"2026-02-01","pushedAt":"2026-01-28","readingStatus":"in_use",
        "hasReadme":true,"aiSummary":"A 的摘要","aiKeywords":["数据"],"suggestedTags":["工具"],
        "tagIds":["tag-first","tag-last"],"tagNames":["alpha","Zulu"],"aiGeneratedAt":"2026-02-03"
    });
    assert_eq!(
        middle,
        json!({"totalCount":3,"limit":1,"offset":1,"items":[expected]})
    );
    let tail = page("A", 2, 2);
    assert_eq!(
        (tail.total_count, tail.limit, tail.offset, tail.items.len()),
        (3, 2, 2, 1)
    );
    assert_eq!(tail.items[0].id, "a-old");
    assert_eq!(
        serde_json::to_value(page("A", 1, 3)).unwrap(),
        json!({"totalCount":3,"limit":1,"offset":3,"items":[]})
    );

    assert_eq!(
        serde_json::to_value(page("B", 1, 0)).unwrap(),
        json!({
            "totalCount":1,"limit":1,"offset":0,"items":[{
                "id":"b-shared","accountId":"B","owner":"demo","name":"Zulu","fullName":"demo/Zulu",
                "description":"B 的仓库","language":null,"topics":[],
                "htmlUrl":"https://example.invalid/demo/Zulu","starsCount":0,"forksCount":0,
                "starredAt":"2026-03-01","pushedAt":null,"readingStatus":"unread","hasReadme":false,
                "aiSummary":null,"aiKeywords":[],"suggestedTags":[],"tagIds":[],"tagNames":[],"aiGeneratedAt":null
            }]
        })
    );
}

// 通过新连接读取已提交的逻辑状态；重试可以刷新时间戳，不能换标签 ID、重复建关联或污染邻号。
#[derive(Debug, PartialEq)]
struct TagState {
    tags: Vec<(String, String, String, Option<String>)>,
    annotations: Vec<(String, String, String, String)>,
    links: Vec<(String, String)>,
    dirty: Vec<(String, String)>,
    embeddings: Vec<(String, String, String)>,
}

fn tag_state(storage: &AppStorage) -> TagState {
    let db = connection(storage);
    let tags = db
        .prepare("SELECT account_id,name,id,color FROM tags ORDER BY account_id,name")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let annotations = db
        .prepare("SELECT repo_id,account_id,note_md,read_status FROM annotations ORDER BY repo_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let links = db
        .prepare("SELECT repo_id,tag_id FROM repo_tags ORDER BY repo_id,tag_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let dirty = db
        .prepare("SELECT account_id,repo_id FROM embedding_dirty_queue ORDER BY account_id,repo_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let embeddings = db
        .prepare("SELECT repo_id,source_hash,vector_json FROM repo_embeddings ORDER BY repo_id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    TagState {
        tags,
        annotations,
        links,
        dirty,
        embeddings,
    }
}

#[test]
fn tag_batch_aborts_after_first_link_then_retries_without_duplicates() {
    let (_scratch, storage) = temp_storage();
    let db = connection(&storage);
    let foreign_keys: i64 = db
        .pragma_query_value(None, "foreign_keys", |r| r.get(0))
        .unwrap();
    assert_eq!(foreign_keys, 1);
    seed_account(&db, "A");
    seed_account(&db, "B");
    for (id, account, name) in [
        ("a1", "A", "demo/shared"),
        ("a2", "A", "demo/two"),
        ("b1", "B", "demo/shared"),
    ] {
        seed_repository(&db, id, account, name, None, None, "2026-01-01");
    }
    db.execute_batch("
        INSERT INTO tags (id,account_id,name,color,updated_at) VALUES
          ('a-tag','A','已有','#111111','2020-01-01'), ('b-tag','B','已有','#555555','2020-01-02');
        INSERT INTO annotations (repo_id,account_id,note_md,read_status) VALUES ('b1','B','邻号注解','later');
        INSERT INTO repo_tags (repo_id,tag_id) VALUES ('b1','b-tag');
        DELETE FROM embedding_dirty_queue;
        INSERT INTO repo_embeddings (repo_id,source_kind,source_hash,model,model_version,dimensions,vector_json,generated_at)
          VALUES ('a1','repository_knowledge','hash-a','test','v1',2,'[0.0,1.0]','2026-01-02');
        CREATE TRIGGER abort_second_link BEFORE INSERT ON repo_tags
          WHEN NEW.repo_id IN ('a1','a2') AND EXISTS (SELECT 1 FROM repo_tags WHERE repo_id IN ('a1','a2'))
          BEGIN SELECT RAISE(ABORT,'abort after first link'); END;
    ").unwrap();
    let before = tag_state(&storage);
    assert!(before.dirty.is_empty());
    assert_eq!(before.embeddings.len(), 1);
    let assignments = [
        AiTagAssignment {
            tag_name: "已有".into(),
            color: Some("#222222".into()),
            repository_full_names: vec!["demo/shared".into()],
        },
        AiTagAssignment {
            tag_name: "新增".into(),
            color: None,
            repository_full_names: vec!["demo/two".into()],
        },
    ];
    let error = storage
        .apply_ai_tag_assignments("A", &assignments)
        .err()
        .expect("第二条关联应失败");
    assert!(
        error.contains("abort after first link"),
        "应命中中途失败触发器：{error}"
    );
    assert_eq!(
        tag_state(&storage),
        before,
        "标签、注解、关联及向量触发器副作用均应回滚"
    );
    let original_stamp: String = connection(&storage)
        .query_row(
            "SELECT updated_at FROM tags WHERE id = ?1",
            ["a-tag"],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        original_stamp, "2020-01-01",
        "先执行的标签更新不能留下时间戳"
    );

    db.execute_batch("DROP TRIGGER abort_second_link;").unwrap();
    let submit = || {
        let summary = storage
            .apply_ai_tag_assignments("A", &assignments)
            .expect("重试同一批次");
        assert_eq!(
            (
                summary.tag_count,
                summary.linked_count,
                summary.skipped_repository_count,
                summary.failed_batch_count
            ),
            (2, 2, 0, 0)
        );
        assert!(summary.failures.is_empty());
    };
    submit();
    let committed = tag_state(&storage);
    assert_eq!(committed.tags.len(), 3);
    let new_id = committed
        .tags
        .iter()
        .find(|(a, n, _, _)| a == "A" && n == "新增")
        .unwrap()
        .2
        .clone();
    assert!(committed.tags.contains(&(
        "A".into(),
        "已有".into(),
        "a-tag".into(),
        Some("#222222".into())
    )));
    assert!(committed.tags.contains(&(
        "B".into(),
        "已有".into(),
        "b-tag".into(),
        Some("#555555".into())
    )));
    assert_eq!(
        committed.links,
        [
            ("a1".to_owned(), "a-tag".to_owned()),
            ("a2".to_owned(), new_id),
            ("b1".to_owned(), "b-tag".to_owned()),
        ]
    );
    assert_eq!(
        committed.annotations,
        [
            (
                "a1".to_owned(),
                "A".to_owned(),
                String::new(),
                "unread".to_owned()
            ),
            (
                "a2".to_owned(),
                "A".to_owned(),
                String::new(),
                "unread".to_owned()
            ),
            (
                "b1".to_owned(),
                "B".to_owned(),
                "邻号注解".to_owned(),
                "later".to_owned()
            ),
        ]
    );
    assert_eq!(
        committed.dirty,
        [
            ("A".to_owned(), "a1".to_owned()),
            ("A".to_owned(), "a2".to_owned())
        ]
    );
    assert!(committed.embeddings.is_empty());
    submit();
    assert_eq!(
        tag_state(&storage),
        committed,
        "重复提交不能产生新 ID、跨号写入或重复行"
    );
    let violations: i64 = db
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(violations, 0);
}

#[test]
fn read_connections_refuse_writes_and_failed_commit_returns_no_receipt() {
    let (_scratch, storage) = temp_storage();
    storage
        .read(|db| {
            let error = db
                .execute(
                    "INSERT INTO github_accounts(id, login, token_ref) VALUES ('A','a','test')",
                    [],
                )
                .unwrap_err();
            assert_eq!(
                error.sqlite_error_code(),
                Some(rusqlite::ErrorCode::ReadOnly)
            );
            Ok(())
        })
        .unwrap();

    let result = storage.write(|tx| {
        tx.pragma_update(None, "defer_foreign_keys", true).unwrap();
        tx.execute(
            "INSERT INTO github_accounts(id, login, token_ref) VALUES ('A','a','test')",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO tags(id, account_id, name) VALUES ('t','missing','待提交')",
            [],
        )
        .unwrap();
        Ok("已写入")
    });
    assert!(result.unwrap_err().contains("提交写入事务失败"));
    let db = connection(&storage);
    let counts: (usize, usize) = db
        .query_row(
            "SELECT (SELECT COUNT(*) FROM github_accounts), (SELECT COUNT(*) FROM tags)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(counts, (0, 0));
}

#[test]
fn local_ids_skip_committed_and_uncommitted_keys_at_the_same_clock_tick() {
    use super::super::local_id::LocalId;
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE tags(id TEXT PRIMARY KEY);
        CREATE TABLE github_recommendation_candidates(id TEXT PRIMARY KEY);
        INSERT INTO github_recommendation_candidates VALUES ('gh_candidate_42');",
    )
    .unwrap();
    let tx = db.transaction().unwrap();
    let first = LocalId::Candidate.available_at(&tx, 42).unwrap();
    assert_eq!(first, "gh_candidate_43");
    tx.execute(
        "INSERT INTO github_recommendation_candidates VALUES (?1)",
        [&first],
    )
    .unwrap();
    assert_eq!(
        LocalId::Candidate.available_at(&tx, 42).unwrap(),
        "gh_candidate_44"
    );
    assert_eq!(LocalId::Tag.available_at(&tx, 42).unwrap(), "tag_42");
    tx.rollback().unwrap();
    assert_eq!(
        LocalId::Candidate
            .available_at(&db.transaction().unwrap(), 42)
            .unwrap(),
        first
    );
}
