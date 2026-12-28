use super::*;
use crate::local_captures::seed_project;

#[test]
fn local_identity_after_full_snapshot_and_second_confirmation() {
    let db = TestDb::new();
    let remote = MockGitHub::default();
    let storage = AppStorage::for_test(db.path.clone());
    seed_project(&db.path, "first", "canonical");
    assert_eq!(db.query::<i64>("SELECT count(*) FROM ai_jobs"), 0);
    let first: String = db.query("SELECT id FROM local_targets");
    let item = local::bind(&db.path, "acct", &first, &remote).unwrap();
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    remote.renamed.store(true, SeqCst);
    crate::repository_snapshot::commit_snapshot(
        &storage,
        "acct",
        &[repository(REPO_ID, "fox/renamed")],
    )
    .unwrap();
    let jobs_before = db.query::<i64>("SELECT count(*) FROM ai_jobs");
    let reads_before = remote.name_reads.load(SeqCst) + remote.id_reads.load(SeqCst);
    seed_project(&db.path, "second", "renamed");
    assert_eq!(db.query::<i64>("SELECT count(*) FROM ai_jobs"), jobs_before);
    assert_eq!(
        remote.name_reads.load(SeqCst) + remote.id_reads.load(SeqCst),
        reads_before
    );
    let second: String = db.query("SELECT id FROM local_targets WHERE label='fox/renamed'");
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 2);
    db.connection().execute_batch("CREATE TRIGGER interrupt BEFORE UPDATE ON local_origins BEGIN SELECT raise(ABORT,'stop'); END;").unwrap();
    assert!(local::bind(&db.path, "acct", &second, &remote).is_err());
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 2);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM inbox_items"), 1);
    db.connection()
        .execute_batch("DROP TRIGGER interrupt")
        .unwrap();
    let item = local::bind(&db.path, "acct", &second, &remote).unwrap();
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    assert_eq!(remote.put_count.load(SeqCst), 1);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM repositories WHERE github_repository_id='42' AND full_name='fox/renamed'"),1);
    assert_eq!(
        db.query::<i64>("SELECT count(*) FROM repository_renames"),
        1
    );
    assert_eq!(
        db.query::<i64>("SELECT count(*) FROM inbox_items WHERE star_github_repository_id='42'"),
        2
    );
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 1);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_origins WHERE target_id=(SELECT id FROM local_targets WHERE label='fox/renamed')"),2);
    seed_project(&db.path, "first", "canonical");
    seed_project(&db.path, "second", "renamed");
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_captures WHERE (body LIKE '%canonical' AND note='本机对账first') OR (body LIKE '%renamed' AND note='本机对账second')"),2);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_project_urls u JOIN local_captures s ON s.id=u.source_id WHERE instr(s.body,u.url)>0"),2);
    assert_eq!(
        db.query::<i64>("SELECT count(*) FROM local_project_urls"),
        2
    );
    assert_eq!(
        local::bind(&db.path, "acct", &second, &remote).unwrap(),
        item
    );
    seed_project(&db.path, "unverified", "canonical");
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 2);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_origins WHERE target_id=(SELECT id FROM local_targets WHERE label='fox/renamed')"),2);
    assert!(local::bind(&db.path, "acct", &first, &ReusedName).is_err());
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets WHERE label='fox/canonical' AND github_repository_id IS NULL"),1);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets WHERE label='fox/renamed' AND github_repository_id='42'"),1);
    assert_eq!(
        db.query::<i64>("SELECT coalesce(sum(input_tokens+output_tokens),0) FROM ai_jobs"),
        0
    );
}

struct ReusedName;
impl StarRemote for ReusedName {
    fn repository(
        &self,
        account: &str,
        lookup: RepositoryLookup<'_>,
    ) -> Result<github::StarredRepository, String> {
        assert_eq!(account, "acct");
        assert!(matches!(
            lookup,
            RepositoryLookup::Name("fox/canonical") | RepositoryLookup::Id(99)
        ));
        Ok(repository("acct:99", "fox/canonical"))
    }
    fn is_starred(&self, _: &str) -> Result<bool, String> {
        panic!("不得查询其他项目")
    }
    fn star(&self, _: &str) -> Result<(), auth::PutError> {
        panic!("不得收藏其他项目")
    }
}

#[test]
fn b2_acceptance_guest_pair_explicit_star_sync_read_both_posts() {
    let db = TestDb::new();
    let c = db.connection();
    c.execute("DELETE FROM github_accounts", []).unwrap();
    let guest = crate::local_captures::pair_for_acceptance(&db.path, "fox/canonical", true);
    let count = |table: &str| db.query::<i64>(&format!("SELECT COUNT(*) FROM {table}"));
    assert_eq!(
        [
            count("github_accounts"),
            count("inbox_items"),
            count("annotations"),
            count("ai_jobs")
        ],
        [0; 4]
    );
    migrations::insert_test_account(&db.path);
    assert_eq!(count("inbox_items"), 0);
    let remote = MockGitHub::default();
    let target: String = db.query("SELECT id FROM local_targets");
    let item = local::bind(&db.path, "acct", &target, &remote).unwrap();
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    assert_eq!(remote.put_count.load(SeqCst), 1);
    assert_eq!(db.query::<String>("SELECT user_note FROM inbox_items"), "");
    let before = c
        .query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))
        .unwrap();
    let read = || library_view::get_library_detail(&db.path, REPO_ID).unwrap();
    let detail = read();
    assert_eq!(detail.local_capture_sources.len(), 2);
    assert_eq!(read(), detail);
    let posts = crate::local_captures::pair_for_acceptance(&db.path, "fox/canonical", false);
    for (n, post) in detail.local_capture_sources.iter().enumerate() {
        assert_eq!(post.match_basis, "github_id");
        assert_eq!(post.capture_id, posts[n]["id"]);
        assert_eq!(post.original_urls, [CANONICAL_URL]);
        assert_eq!(post.source_url, guest[n]["sourceUrl"]);
        assert_eq!(post.note, guest[n]["note"]);
        assert_eq!(posts[n]["body"], guest[n]["body"]);
    }
    let page = library_view::list_library_view(
        &db.path,
        &library_view::LibraryFilters {
            card_state: Some("all".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page.total_count, 1);
    let after = c
        .query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))
        .unwrap();
    assert_eq!(before, after);
    assert_eq!(remote.put_count.load(SeqCst), 1);
    eprintln!("GUEST local=2 account=0 annotation=0 jobs=0 CONNECT no_migration=1 EXPLICIT_STAR mock_put=1 IMPORT=1 READ posts=2 old_urls=2 writes=0");
}

#[test]
fn reading_star_interrupted_then_repair_without_second_put() {
    let db = TestDb::new();
    let remote = MockGitHub::default();
    let bind = |account: &str, id: &str| {
        local::bind_identity(db.connection(), account, "fox/canonical", id, None)
    };
    assert!(bind("other", "42").is_err());
    let id = bind("acct", "42").unwrap();
    assert!(bind("acct", "99").is_err());
    db.connection().execute_batch("CREATE TRIGGER fail BEFORE INSERT ON repositories BEGIN SELECT raise(ABORT,'stop'); END").unwrap();
    let failed = db.run(&id, &remote);
    assert!(failed.github_starred);
    assert_eq!(failed.status, ImportStatus::StarredPendingSync);
    assert_eq!(remote.put_count.load(SeqCst), 1);
    db.connection().execute_batch("DROP TRIGGER fail").unwrap();
    let retry = bind("acct", "42").unwrap();
    assert_eq!(id, retry);
    let saved = reconcile(Action::Reconcile, &db.path, "acct", &retry, &remote, |_| {
        Ok(())
    })
    .unwrap();
    assert_eq!(saved.repository_id.as_deref(), Some(REPO_ID));
    assert_eq!(saved.status, ImportStatus::Imported);
    assert_eq!(remote.put_count.load(SeqCst), 1);
}

#[test]
fn reading_identity_errors_use_project_language() {
    let remote = MockGitHub::default();
    for (id, name, want) in [
        ("bad", "fox/canonical", "项目 ID 无效。"),
        (
            "42",
            "fox/other",
            "核对期间项目身份或名称已变更，请刷新后重试。",
        ),
    ] {
        let error = identity::confirm_after_read(&remote, "acct", id, name)
            .err()
            .unwrap();
        assert_eq!(error, want);
    }
    for code in [
        include_str!("../../capture_inbox.rs"),
        include_str!("../identity.rs"),
        include_str!("../local.rs"),
    ] {
        assert!(!code.contains("仓库"));
    }
    assert_eq!(remote.put_count.load(SeqCst), 0);
}

#[test]
fn reading_timeout_then_repeated_repair_only_reads_remote() {
    let db = TestDb::new();
    let remote = MockGitHub::default();
    remote.timeout_on_put.store(true, SeqCst);
    let item = local::bind_identity(db.connection(), "acct", "fox/canonical", "42", None).unwrap();
    let run = |action| reconcile(action, &db.path, "acct", &item, &remote, |_| Ok(()));
    assert_eq!(
        run(Action::Star).unwrap_err(),
        "收藏结果未确认，请补本机同步核对。"
    );
    assert_eq!(remote.put_count.load(SeqCst), 1);
    db.connection().execute_batch("CREATE TRIGGER stop BEFORE INSERT ON repositories BEGIN SELECT raise(ABORT,'stop'); END").unwrap();
    for _ in 0..2 {
        let result = run(Action::Reconcile).unwrap();
        assert_eq!(result.status, ImportStatus::StarredPendingSync);
        assert!(result.github_starred && result.error.is_some());
        assert_eq!(remote.put_count.load(SeqCst), 1);
    }
    db.connection().execute_batch("DROP TRIGGER stop").unwrap();
    assert_eq!(
        run(Action::Reconcile).unwrap().status,
        ImportStatus::Imported
    );
    assert_eq!(remote.put_count.load(SeqCst), 1);
    println!("READING first_put=1 repairs=3 repair_puts=0 final=imported");
}

#[test]
fn d231_discovery_renamed_star_requires_current_name_id_account_and_explicit_click() {
    let db = TestDb::new();
    let remote = MockGitHub::default();
    let save = |name: &str| {
        let url = format!("https://github.com/{name}");
        let target =
            crate::local_captures::candidates::target(capture::source_url_link(&url).unwrap());
        let draft = serde_json::from_value(json!({
            "requestId":format!("discover-{}",target.id),"body":url,"title":name,"channel":"发现",
            "githubRepositoryId":"42","selected":[target.id]
        }))
        .unwrap();
        (
            target.id,
            crate::local_captures::save_for_test(&db.path, &draft).unwrap(),
        )
    };
    let (original, source) = save("fox/canonical");
    let (renamed, replay) = save("fox/renamed");
    assert_eq!(source, replay);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 1);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM inbox_items"), 0);
    assert_eq!(remote.put_count.load(SeqCst), 0);
    assert!(local::bind(&db.path, "other", &renamed, &remote).is_err());
    assert_eq!(remote.id_reads.load(SeqCst), 0);
    // 名称尚未改动和同名换号都不能借用旧的请求回执。
    assert!(local::bind(&db.path, "acct", &renamed, &remote).is_err());
    assert!(local::bind(&db.path, "acct", &original, &ReusedName).is_err());
    assert_eq!(db.query::<i64>("SELECT count(*) FROM inbox_items"), 0);
    remote.renamed.store(true, SeqCst);
    struct Switch<'a>(&'a TestDb, &'a MockGitHub);
    impl StarRemote for Switch<'_> {
        fn repository(
            &self,
            account: &str,
            lookup: RepositoryLookup<'_>,
        ) -> Result<github::StarredRepository, String> {
            self.0
                .connection()
                .execute(
                    "UPDATE github_accounts SET connection_status='disconnected'",
                    [],
                )
                .unwrap();
            self.1.repository(account, lookup)
        }
        fn is_starred(&self, _: &str) -> Result<bool, String> {
            panic!("断开后不应查询收藏")
        }
        fn star(&self, _: &str) -> Result<(), auth::PutError> {
            panic!("断开后不应收藏")
        }
    }
    assert!(local::bind(&db.path, "acct", &renamed, &Switch(&db, &remote)).is_err());
    assert_eq!(db.query::<i64>("SELECT count(*) FROM inbox_items"), 0);
    db.connection()
        .execute(
            "UPDATE github_accounts SET connection_status='connected'",
            [],
        )
        .unwrap();
    db.connection().execute_batch("CREATE TRIGGER reject_alias BEFORE UPDATE ON local_origins BEGIN SELECT raise(ABORT,'stop'); END;").unwrap();
    assert!(local::bind(&db.path, "acct", &renamed, &remote).is_err());
    assert_eq!(db.query::<i64>("SELECT count(*) FROM inbox_items"), 0);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 1);
    db.connection()
        .execute_batch("DROP TRIGGER reject_alias;")
        .unwrap();
    let item = local::bind(&db.path, "acct", &renamed, &remote).unwrap();
    assert_eq!(remote.put_count.load(SeqCst), 0);
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    assert_eq!(
        local::bind(&db.path, "acct", &renamed, &remote).unwrap(),
        item
    );
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    assert_eq!(remote.put_count.load(SeqCst), 1);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM local_targets"), 1);
    assert_eq!(
        db.query::<String>("SELECT body FROM local_captures"),
        CANONICAL_URL
    );
    assert_eq!(
        db.query::<String>("SELECT url FROM local_project_urls"),
        CANONICAL_URL
    );
    assert_eq!(
        db.query::<String>("SELECT id FROM local_targets WHERE github_repository_id='42'"),
        renamed
    );
    let detail = library_view::get_library_detail(&db.path, REPO_ID).unwrap();
    assert_eq!(detail.local_capture_sources.len(), 1);
    assert_eq!(detail.local_capture_sources[0].capture_id, source);
    assert_eq!(
        detail.local_capture_sources[0].original_urls,
        [CANONICAL_URL]
    );
    println!("RENAMED STAR confirmed_put=1 repeated_put=0 original_url_kept=true");
}
