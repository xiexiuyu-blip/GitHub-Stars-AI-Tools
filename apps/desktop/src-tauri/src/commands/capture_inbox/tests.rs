use super::*;
use crate::{db::migrations, jobs, library_view};
use rusqlite::types::FromSql;
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::{SystemTime, UNIX_EPOCH};

mod local_identity;

const REPO_ID: &str = "acct:42";
const ALIAS_URL: &str = "https://github.com/old/name";
const CANONICAL_URL: &str = "https://github.com/fox/canonical";
const STARRED_AT: &str = "2026-10-01T00:00:00Z";

struct TestDb {
    dir: PathBuf,
    path: PathBuf,
}

impl TestDb {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let tick = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fox-inbox-star-{}-{tick}-{}",
            std::process::id(),
            NEXT.fetch_add(1, SeqCst)
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("inbox.sqlite3");
        migrations::migrate_database(&path).unwrap();
        migrations::insert_test_account(&path);
        Self { dir, path }
    }

    fn capture(&self, url: &str) -> String {
        assert_eq!(
            v2_ops::commit_capture(&self.path, url, "朋友推荐")
                .unwrap()
                .created,
            1
        );
        self.connection()
            .query_row(
                "SELECT id FROM inbox_items WHERE account_id = 'acct' AND normalized_url = ?1",
                [url],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn connection(&self) -> Connection {
        v2_ops::open_db(&self.path).unwrap()
    }

    fn query<T: FromSql>(&self, sql: &str) -> T {
        self.connection()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    fn run(&self, item: &str, remote: &dyn StarRemote) -> StarInboxRepositoryResult {
        import_inbox_repository(&self.path, "acct", item, remote, |_| Ok(())).unwrap()
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Default)]
struct MockGitHub {
    starred: AtomicBool,
    put_count: AtomicUsize,
    name_reads: AtomicUsize,
    id_reads: AtomicUsize,
    renamed: AtomicBool,
    deny_star: AtomicBool,
    timeout_on_put: AtomicBool,
    fail_lookup: AtomicBool,
}

fn repository(id: &str, full_name: &str) -> github::StarredRepository {
    let (owner, name) = full_name.split_once('/').unwrap();
    github::StarredRepository {
        id: id.to_owned(),
        account_id: "acct".to_owned(),
        owner: owner.to_owned(),
        name: name.to_owned(),
        full_name: full_name.to_owned(),
        description: Some("小红书 封面".to_owned()),
        language: Some("Rust".to_owned()),
        topics_json: "[]".to_owned(),
        html_url: format!("https://github.com/{full_name}"),
        stars_count: 12,
        forks_count: 3,
        starred_at: STARRED_AT.to_owned(),
        pushed_at: None,
        license_spdx: Some("MIT".to_owned()),
        license_name: None,
        archived: Some(false),
    }
}

impl StarRemote for MockGitHub {
    fn repository(
        &self,
        account: &str,
        lookup: RepositoryLookup<'_>,
    ) -> Result<github::StarredRepository, String> {
        assert_eq!(account, "acct");
        if self.fail_lookup.load(SeqCst) {
            return Err("GitHub 仓库查询超时".to_owned());
        }
        match lookup {
            RepositoryLookup::Name(name) => {
                assert!(matches!(name, "old/name" | "fox/canonical" | "fox/renamed"));
                self.name_reads.fetch_add(1, SeqCst);
            }
            RepositoryLookup::Id(id) => {
                assert_eq!(id, 42);
                self.id_reads.fetch_add(1, SeqCst);
            }
        }
        let full_name = if self.renamed.load(SeqCst) {
            "fox/renamed"
        } else {
            "fox/canonical"
        };
        Ok(repository(REPO_ID, full_name))
    }

    fn is_starred(&self, full_name: &str) -> Result<bool, String> {
        assert!(matches!(full_name, "fox/canonical" | "fox/renamed"));
        Ok(self.starred.load(SeqCst))
    }

    fn star(&self, full_name: &str) -> Result<(), auth::PutError> {
        assert!(matches!(full_name, "fox/canonical" | "fox/renamed"));
        self.put_count.fetch_add(1, SeqCst);
        if self.deny_star.load(SeqCst) {
            return Err(auth::PutError::Rejected(
                "GitHub 缺少 Starring 写权限".to_owned(),
            ));
        }
        self.starred.store(true, SeqCst);
        if self.timeout_on_put.load(SeqCst) {
            return Err(auth::PutError::Unconfirmed("请求已超时".into()));
        }
        Ok(())
    }
}

#[test]
fn star_imports_one_repository_with_sources_readme_rules_and_budgeted_queue() {
    let db = TestDb::new();
    let storage = AppStorage::for_test(db.path.clone());
    crate::repository_snapshot::commit_snapshot(
        &storage,
        "acct",
        &[repository("acct:9", "fox/other")],
    )
    .unwrap();
    let source = capture_source::save_source(
        &db.path,
        capture_source::SourceInput {
            text: format!("推荐这个工具 {ALIAS_URL}"),
            source_url: Some("https://x.com/u/status/123".to_owned()),
            ..Default::default()
        },
        "paste_batch",
    )
    .unwrap();
    let collected =
        capture_source::collect_candidates(&db.path, &source.source_id, &[ALIAS_URL.to_owned()])
            .unwrap();
    assert_eq!((collected.created, collected.linked), (1, 1));
    let item: String = db.query("SELECT id FROM inbox_items WHERE item_type = 'github_repository'");
    inbox_view::set_inbox_note(&db.path, &item, "先看看 README").unwrap();
    let remote = MockGitHub::default();
    let request: StarInboxRepositoryRequest = serde_json::from_value(json!({
        "accountId": "acct",
        "itemId": item
    }))
    .unwrap();
    let result = import_inbox_repository(
        &db.path,
        &request.account_id,
        &request.item_id,
        &remote,
        |repo_id| {
            follow_new_inbox_repository(&storage, "acct", &repo_id, &|id, name| {
                assert_eq!((id, name), (REPO_ID, "fox/canonical"));
                Ok(Some(github::ReadmeDocument {
                    repo_id: id.to_owned(),
                    raw_markdown: "# 快速开始\n这是一份小红书封面工具说明。".to_owned(),
                    content_hash: "readme-fixture".to_owned(),
                    source_path: "README.md".to_owned(),
                    fetched_at: STARRED_AT.to_owned(),
                }))
            })
        },
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(result).unwrap(),
        json!({
            "status": "imported",
            "repositoryId": REPO_ID,
            "githubRepositoryId": "42",
            "fullName": "fox/canonical",
            "githubStarred": true,
            "retainedLocally": true,
            "error": null
        })
    );
    assert_eq!(remote.put_count.load(SeqCst), 1);
    assert_eq!(remote.id_reads.load(SeqCst), 1);
    let detail = library_view::get_library_detail(&db.path, REPO_ID).unwrap();
    assert!(detail.github_starred && detail.retained_locally);
    assert!(detail.readme_excerpt.unwrap().contains("快速开始"));
    assert!(detail.item.scenario_ids.contains(&"scn-xhs".to_owned()));
    assert!(detail
        .capture_sources
        .iter()
        .any(|source| source.id == item && source.user_note == "先看看 README"));
    assert!(detail
        .capture_sources
        .iter()
        .any(|entry| entry.id == source.source_id && entry.platform == "x"));
    assert_eq!(db.query::<i64>("SELECT COUNT(*) FROM repo_readmes"), 1);
    assert_eq!(
        db.query::<i64>("SELECT COUNT(*) FROM entity_scenarios WHERE entity_id = 'acct:9'"),
        0
    );
    let imported = inbox_view::list_inbox(&db.path, Some("imported"), None, None).unwrap();
    assert_eq!((imported.counts.pending, imported.counts.imported), (1, 1));
    assert_eq!(imported.items[0].repository_id.as_deref(), Some(REPO_ID));
    assert_eq!(imported.items[0].source_context, "");
    assert_eq!(imported.items[0].user_note, "先看看 README");

    let mut conn = db.connection();
    let gate = jobs::BudgetGate {
        paused: false,
        daily_budget_tokens: 0,
        unlimited: false,
        full_scan_periods: Vec::new(),
    };
    let candidates = [jobs::ClaimCandidate {
        job_type: "repo_card".to_owned(),
        spends_tokens: true,
    }];
    assert!(
        jobs::claim_next(&mut conn, &jobs::now_db_time(), &candidates, &gate)
            .unwrap()
            .is_none()
    );
    assert_eq!(db.query::<i64>("SELECT COUNT(*) FROM ai_jobs WHERE target_id = 'acct:42' AND status = 'queued' AND spend_authorized_until IS NULL"), 1);
    conn.execute("UPDATE ai_jobs SET status = 'succeeded'", [])
        .unwrap();
    conn.execute(
        "UPDATE repositories SET starred_at = '2026-09-01T00:00:00Z' WHERE id = 'acct:42'",
        [],
    )
    .unwrap();
    let again = import_inbox_repository(&db.path, "acct", &item, &remote, |_| {
        panic!("重复操作不应再次整理")
    })
    .unwrap();
    assert_eq!(again.status, ImportStatus::Imported);
    assert_eq!(remote.put_count.load(SeqCst), 1);
    assert_eq!(db.query::<i64>("SELECT COUNT(*) FROM ai_jobs"), 1);
    assert_eq!(
        db.query::<String>("SELECT starred_at FROM repositories WHERE id = 'acct:42'"),
        "2026-09-01T00:00:00Z"
    );
}

#[test]
fn confirmed_star_resumes_by_id_after_reopening_database_and_rename() {
    let db = TestDb::new();
    let item = db.capture(ALIAS_URL);
    inbox_view::set_inbox_note(&db.path, &item, "保留这条备注").unwrap();
    db.connection()
        .execute_batch(
            "CREATE TRIGGER block_import BEFORE INSERT ON repositories
         BEGIN SELECT RAISE(ABORT, '模拟本机写入失败'); END;",
        )
        .unwrap();
    let remote = MockGitHub::default();
    let partial = db.run(&item, &remote);
    assert_eq!(partial.status, ImportStatus::StarredPendingSync);
    assert!(partial.github_starred && !partial.retained_locally);
    assert!(partial.error.unwrap().contains("模拟本机写入失败"));
    assert_eq!(db.query::<i64>("SELECT COUNT(*) FROM repositories"), 0);
    let page = inbox_view::list_inbox(&db.path, Some("pending"), None, None).unwrap();
    assert_eq!(
        page.items[0].star_import_state.as_deref(),
        Some("starred_pending_sync")
    );
    assert!(page.items[0].github_starred);
    assert_eq!(page.counts.processing_failed, 0);
    db.connection()
        .execute_batch("DROP TRIGGER block_import;")
        .unwrap();
    remote.renamed.store(true, SeqCst);

    let result = db.run(&item, &remote);
    assert_eq!(result.status, ImportStatus::Imported);
    assert_eq!(result.repository_id.as_deref(), Some(REPO_ID));
    assert_eq!(result.full_name.as_deref(), Some("fox/renamed"));
    assert_eq!(remote.name_reads.load(SeqCst), 1);
    // 首次 PUT 后一次；恢复按 ID 读取，并在 GET 收藏状态后再核对一次身份。
    assert_eq!(remote.id_reads.load(SeqCst), 3);
    assert_eq!(remote.put_count.load(SeqCst), 1);
    let detail = library_view::get_library_detail(&db.path, REPO_ID).unwrap();
    assert_eq!(detail.capture_sources[0].original_url, ALIAS_URL);
    assert_eq!(detail.capture_sources[0].user_note, "保留这条备注");
}

#[test]
fn star_recovers_when_confirmation_or_follow_up_queue_write_is_interrupted() {
    let cases = [
        (
            "CREATE TRIGGER block_write BEFORE UPDATE OF state ON capture_star_imports
          WHEN new.state = 'starred_pending_sync'
          BEGIN SELECT RAISE(ABORT, '模拟写入失败'); END;",
            "pending",
            false,
        ),
        (
            "CREATE TRIGGER block_write BEFORE INSERT ON ai_jobs
          BEGIN SELECT RAISE(ABORT, '模拟写入失败'); END;",
            "follow_up",
            true,
        ),
    ];
    for (trigger, persisted, kept) in cases {
        let db = TestDb::new();
        let item = db.capture(CANONICAL_URL);
        let remote = MockGitHub::default();
        db.connection().execute_batch(trigger).unwrap();
        let partial = db.run(&item, &remote);
        assert_eq!(partial.status, ImportStatus::StarredPendingSync);
        assert_eq!(partial.retained_locally, kept);
        assert!(partial.github_starred);
        assert!(partial.error.unwrap().contains("模拟写入失败"));
        assert_eq!(
            db.query::<String>("SELECT state FROM capture_star_imports"),
            persisted
        );
        assert_eq!(db.query::<i64>("SELECT COUNT(*) FROM ai_jobs"), 0);
        db.connection()
            .execute_batch("DROP TRIGGER block_write;")
            .unwrap();

        let resumed = db.run(&item, &remote);
        assert_eq!(resumed.status, ImportStatus::Imported);
        assert_eq!(remote.put_count.load(SeqCst), 1);
        assert_eq!(remote.name_reads.load(SeqCst), 1);
        assert_eq!(db.query::<i64>("SELECT COUNT(*) FROM ai_jobs"), 1);
    }
}

#[test]
fn star_merges_concurrent_aliases_by_github_id_and_keeps_both_notes() {
    let db = TestDb::new();
    let first = db.capture(ALIAS_URL);
    let second = db.capture(CANONICAL_URL);
    inbox_view::set_inbox_note(&db.path, &first, "旧地址出处").unwrap();
    inbox_view::set_inbox_note(&db.path, &second, "新地址出处").unwrap();
    let remote = MockGitHub::default();
    std::thread::scope(|scope| {
        let a = scope.spawn(|| db.run(&first, &remote));
        let b = scope.spawn(|| db.run(&second, &remote));
        for result in [a.join().unwrap(), b.join().unwrap()] {
            assert_eq!(result.status, ImportStatus::Imported);
            assert_eq!(result.repository_id.as_deref(), Some(REPO_ID));
        }
    });
    assert_eq!(remote.put_count.load(SeqCst), 1);
    assert_eq!(db.query::<i64>("SELECT COUNT(*) FROM repositories"), 1);
    assert_eq!(db.query::<i64>("SELECT COUNT(*) FROM ai_jobs"), 1);
    let detail = library_view::get_library_detail(&db.path, REPO_ID).unwrap();
    assert_eq!(
        detail
            .capture_sources
            .iter()
            .map(|source| source.user_note.as_str())
            .collect::<std::collections::BTreeSet<_>>(),
        ["旧地址出处", "新地址出处"].into_iter().collect()
    );
}

#[test]
fn star_requires_current_account_and_repository_root_and_retries_remote_failure() {
    let db = TestDb::new();
    let item = db.capture(CANONICAL_URL);
    let page = db.capture("https://github.com/fox/canonical/blob/main/README.md");
    let remote = MockGitHub::default();
    assert!(import_inbox_repository(&db.path, "other", &item, &remote, |_| Ok(())).is_err());
    assert!(import_inbox_repository(&db.path, "acct", &page, &remote, |_| Ok(())).is_err());
    assert_eq!(remote.name_reads.load(SeqCst), 0);

    remote.deny_star.store(true, SeqCst);
    let failed = db.run(&item, &remote);
    assert_eq!(failed.status, ImportStatus::Failed);
    assert!(!failed.github_starred);
    let page = inbox_view::list_inbox(&db.path, Some("processing_failed"), None, None).unwrap();
    assert_eq!(
        (page.counts.processing_failed, page.counts.fetch_failed),
        (1, 0)
    );
    assert!(page.items[0].star_import_error.contains("Starring"));
    assert_eq!(db.query::<i64>("SELECT COUNT(*) FROM repositories"), 0);

    remote.deny_star.store(false, SeqCst);
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    let page = inbox_view::list_inbox(&db.path, Some("imported"), None, None).unwrap();
    assert_eq!(page.counts.processing_failed, 0);
    assert!(page.items[0].star_import_error.is_empty());
}

#[test]
fn star_authentication_errors_do_not_write_the_inbox() {
    let db = TestDb::new();
    let storage = AppStorage::for_test(db.path.clone());
    let request = StarInboxRepositoryRequest {
        account_id: "acct".to_owned(),
        item_id: db.capture(CANONICAL_URL),
    };
    for error in [
        "请先连接 GitHub 账号",
        "Token 已失效",
        "当前 GitHub 账号不一致",
    ] {
        let result = star_inbox_for_account(&storage, &request, |account| {
            assert_eq!(account, "acct");
            Err(error.to_owned())
        });
        assert_eq!(result.unwrap_err(), error);
        let page = inbox_view::list_inbox(&db.path, Some("pending"), None, None).unwrap();
        assert_eq!(page.counts.processing_failed, 0);
        assert_eq!(page.items[0].id, request.item_id);
        assert_eq!(page.items[0].status, "pending");
        assert!(page.items[0].star_import_error.is_empty());
        assert!(page.items[0].star_import_state.is_none());
        assert_eq!(
            db.query::<i64>("SELECT COUNT(*) FROM capture_star_imports"),
            0
        );
    }
}

#[test]
fn a_retry_failure_keeps_imported_and_archived_inbox_statuses() {
    let db = TestDb::new();
    let item = db.capture(CANONICAL_URL);
    let remote = MockGitHub::default();
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    remote.fail_lookup.store(true, SeqCst);

    for (status, filter) in [("ready", "imported"), ("archived", "archived")] {
        inbox_view::set_inbox_status(&db.path, &item, status).unwrap();
        let failed = db.run(&item, &remote);
        assert_eq!(failed.status, ImportStatus::Failed);
        assert_eq!(failed.error.as_deref(), Some("GitHub 仓库查询超时"));
        let page = inbox_view::list_inbox(&db.path, Some(filter), None, None).unwrap();
        assert_eq!(page.counts.processing_failed, 0);
        assert_eq!(page.items[0].status, status);
        assert_eq!(page.items[0].repository_id.as_deref(), Some(REPO_ID));
        assert_eq!(page.items[0].star_import_error, "GitHub 仓库查询超时");
        assert_eq!(page.items[0].star_import_state.as_deref(), Some("imported"));
    }
}

#[test]
fn existing_star_links_inbox_row_and_retained_repo_survives_unstar() {
    let db = TestDb::new();
    let item = db.capture(CANONICAL_URL);
    let storage = AppStorage::for_test(db.path.clone());
    let repos = [
        repository(REPO_ID, "fox/canonical"),
        repository("acct:9", "fox/other"),
    ];
    crate::repository_snapshot::commit_snapshot(&storage, "acct", &repos).unwrap();
    let page = inbox_view::list_inbox(&db.path, Some("pending"), None, None).unwrap();
    assert_eq!(page.items[0].repository_id.as_deref(), Some(REPO_ID));
    assert!(page.items[0].github_starred && !page.items[0].retained_locally);
    let remote = MockGitHub::default();
    remote.starred.store(true, SeqCst);
    let imported = import_inbox_repository(&db.path, "acct", &item, &remote, |_| {
        panic!("已有仓库无需按新仓整理")
    })
    .unwrap();
    assert_eq!(imported.status, ImportStatus::Imported);
    assert_eq!(remote.put_count.load(SeqCst), 0);
    crate::repository_snapshot::commit_snapshot(&storage, "acct", &[]).unwrap();
    assert_eq!(
        db.query::<i64>("SELECT count(*) FROM repositories WHERE github_starred=1"),
        0
    );
    assert_eq!(
        db.query::<String>("SELECT id FROM repositories WHERE sync_status='active'"),
        REPO_ID
    );
    assert_eq!(
        db.query::<String>("SELECT sync_status FROM repositories WHERE id = 'acct:9'"),
        "removed"
    );
    let page = inbox_view::list_inbox(&db.path, Some("imported"), None, None).unwrap();
    assert_eq!(page.total_count, 1);
    assert_eq!(page.items[0].id, item);
    assert!(!page.items[0].github_starred && page.items[0].retained_locally);
    assert_eq!(page.items[0].star_import_state.as_deref(), Some("imported"));
    let detail = library_view::get_library_detail(&db.path, REPO_ID).unwrap();
    assert!(!detail.github_starred && detail.retained_locally);
    assert!(detail.capture_sources.is_empty());
    assert_eq!(
        inbox_view::preview_capture(&db.path, CANONICAL_URL)
            .unwrap()
            .counts
            .starred,
        0
    );
}

#[test]
fn same_name_with_another_github_id_never_reuses_its_notes() {
    let db = TestDb::new();
    let item = db.capture(CANONICAL_URL);
    let storage = AppStorage::for_test(db.path.clone());
    crate::repository_snapshot::commit_snapshot(
        &storage,
        "acct",
        &[repository("acct:9", "fox/canonical")],
    )
    .unwrap();
    db.connection()
        .execute(
            "UPDATE annotations SET note_md = '原仓库备注' WHERE repo_id = 'acct:9'",
            [],
        )
        .unwrap();

    let remote = MockGitHub::default();
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Failed);
    assert_eq!(remote.put_count.load(SeqCst), 0);
    assert_eq!(
        db.query::<i64>(
            "SELECT count(*) FROM inbox_items WHERE star_github_repository_id IS NOT NULL"
        ),
        0
    );

    // 无同名候选的另一入口明确收藏 42，仍不能继承占用现名的 9 的注解。
    let fresh = db.capture(ALIAS_URL);
    let result = db.run(&fresh, &remote);
    assert_eq!(result.status, ImportStatus::Imported);
    assert_eq!(remote.put_count.load(SeqCst), 1);
    assert_eq!(result.github_repository_id.as_deref(), Some("42"));
    assert_eq!(result.repository_id.as_deref(), Some(REPO_ID));
    assert!(result.error.is_none());
    assert_eq!(
        db.query::<String>("SELECT github_repository_id FROM repositories WHERE id = 'acct:9'"),
        "9"
    );
    assert_eq!(
        db.query::<String>("SELECT note_md FROM annotations WHERE repo_id = 'acct:9'"),
        "原仓库备注"
    );
    assert_eq!(
        db.query::<String>("SELECT note_md FROM annotations WHERE repo_id = 'acct:42'"),
        ""
    );
    assert_eq!(
        db.query::<String>("SELECT full_name FROM repositories WHERE id = 'acct:42'"),
        "fox/canonical"
    );
}

#[test]
fn older_full_sync_match_cannot_overwrite_another_identity_by_local_id() {
    let db = TestDb::new();
    let item = db.capture(CANONICAL_URL);
    let storage = AppStorage::for_test(db.path.clone());
    crate::repository_snapshot::commit_snapshot(
        &storage,
        "acct",
        &[repository("acct:9", "fox/old-name")],
    )
    .unwrap();
    assert!(db
        .connection()
        .execute(
            "UPDATE repositories SET github_repository_id = '42' WHERE id = 'acct:9'",
            [],
        )
        .is_err());

    let result = db.run(&item, &MockGitHub::default());
    assert_eq!(result.status, ImportStatus::Imported);
    let new_repo_id = result.repository_id.unwrap();
    assert_eq!(new_repo_id, REPO_ID);
    assert_eq!(
        db.query::<String>("SELECT full_name FROM repositories WHERE github_repository_id = '9'"),
        "fox/old-name"
    );
    let again = db.run(&item, &MockGitHub::default());
    assert_eq!(again.repository_id.as_deref(), Some(new_repo_id.as_str()));
    assert_eq!(db.query::<i64>("SELECT COUNT(*) FROM repositories"), 2);
}
mod concurrency;

#[test]
fn skill_links_bind_per_post_per_path_and_ambiguous_history_waits_for_review() {
    let db = TestDb::new();
    let storage = AppStorage::for_test(db.path.clone());
    let save = |n: u32, path: &str| {
        let url = format!("{CANONICAL_URL}/blob/main/{path}/SKILL.md");
        let input = capture_source::SourceInput {
            text: url.clone(),
            source_url: Some(format!("https://x.com/u/status/{n}")),
            ..Default::default()
        };
        let id = capture_source::save_source(&db.path, input, "paste_batch")
            .unwrap()
            .source_id;
        let result =
            capture_source::collect_candidates(&db.path, &id, std::slice::from_ref(&url)).unwrap();
        (id, url, result.source.candidates[0].needs_review)
    };
    let sync = |rows: &[github::StarredRepository]| {
        crate::repository_snapshot::commit_snapshot(&storage, "acct", rows).unwrap();
    };
    sync(&[repository(REPO_ID, "fox/canonical")]);
    let (first, url, _) = save(1001, "a");
    sync(&[repository(REPO_ID, "fox/moved")]);
    let (_, _, review) = save(1002, "other");
    assert!(review);
    sync(&[
        repository(REPO_ID, "fox/moved"),
        repository("acct:9", "fox/canonical"),
    ]);
    let (second, next, _) = save(1003, "b");
    for (repo, post, original) in [(REPO_ID, first, url), ("acct:9", second, next)] {
        let detail = library_view::get_library_detail(&db.path, repo).unwrap();
        assert_eq!(detail.capture_sources.len(), 1);
        assert_eq!(detail.capture_sources[0].id, post);
        assert_eq!(db.connection().query_row("SELECT target_url FROM capture_source_links WHERE repository_id=?1 AND source_id=?2",params![repo,post],|r|r.get::<_,String>(0)).unwrap(),original);
    }
}

#[test]
fn local_capture_star_repair_and_unstar_preserve_origin() {
    let db = TestDb::new();
    crate::local_captures::seed_for_restore(&db.path);
    let target: String = db.query("SELECT id FROM local_targets");
    let remote = MockGitHub::default();
    assert!(local::bind(&db.path, "other", &target, &remote).is_err());
    remote.renamed.store(true, SeqCst);
    assert!(local::bind(&db.path, "acct", &target, &remote).is_err());
    remote.renamed.store(false, SeqCst);
    let item = local::bind(&db.path, "acct", &target, &remote).unwrap();
    assert_eq!(db.query::<String>("SELECT user_note FROM inbox_items"), "");
    db.connection().execute_batch("CREATE TRIGGER stop BEFORE INSERT ON repositories BEGIN SELECT raise(ABORT,'stop'); END;").unwrap();
    assert_eq!(
        db.run(&item, &remote).status,
        ImportStatus::StarredPendingSync
    );
    db.connection().execute_batch("DROP TRIGGER stop").unwrap();
    let again = local::bind(&db.path, "acct", &target, &remote).unwrap();
    assert_eq!(again, item);
    assert_eq!(db.run(&again, &remote).status, ImportStatus::Imported);
    remote.starred.store(false, SeqCst);
    let result = reconcile(Action::Reconcile, &db.path, "acct", &again, &remote, |_| {
        Ok(())
    })
    .unwrap();
    assert_eq!(result.status, ImportStatus::Unstarred);
    assert_eq!(remote.put_count.load(SeqCst), 1);
    assert_eq!(
        db.query::<i64>("SELECT sum(github_starred) FROM repositories"),
        0
    );
    crate::local_captures::check_restored(&db.path);
}
