//! SYNC-02.1、.5–.7。每例用迁移初始化一个文件库，断开重查真实列表、详情与关联。
use crate::{db::migrations, github::StarredRepository, library_view, storage::AppStorage};
use rusqlite::Connection;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const OLD: &str = "1001:2";
const NEW: &str = "1001:9";
const NAME: &str = "owner/two";

type Counts = (Vec<String>, usize, usize, usize); // 新 ID、更新、移除、活跃

fn apply(storage: &AppStorage, rows: &[StarredRepository]) -> Result<Counts, String> {
    let saved = crate::repository_snapshot::commit_snapshot(storage, "1001", rows)?;
    Ok((
        saved.created_ids,
        saved.updated_count,
        saved.removed_count,
        saved.active_count,
    ))
}

fn repo(n: u64, full: &str) -> StarredRepository {
    let (owner, name) = full.split_once('/').unwrap();
    StarredRepository {
        id: format!("1001:{n}"),
        account_id: "1001".into(),
        owner: owner.into(),
        name: name.into(),
        full_name: full.into(),
        description: Some(format!("project-{n}")),
        language: None,
        topics_json: "[]".into(),
        html_url: format!("https://github.com/{full}"),
        stars_count: n,
        forks_count: 0,
        starred_at: "2026-01-01T00:00:00Z".into(),
        pushed_at: None,
        license_spdx: None,
        license_name: None,
        archived: None,
    }
}

struct Lab(AppStorage);

impl Drop for Lab {
    fn drop(&mut self) {
        std::fs::remove_dir_all(self.0.database_path().parent().unwrap()).unwrap();
    }
}

impl Lab {
    fn empty() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "stars-snapshot-{}-{}-{}",
            NEXT.fetch_add(1, Ordering::Relaxed),
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let db = Self(AppStorage::for_test(
            dir.join(crate::storage::SQLITE_DATABASE_FILE_NAME),
        ));
        let path = db.0.database_path();
        migrations::migrate_database(path).unwrap();
        for (id, login) in [("1001", "alice"), ("2002", "bob")] {
            migrations::insert_named_test_account(path, id, login);
        }
        // 两个初始账号的时间戳相同。显式选择本轮同步账号，不能依赖 SQL 返回顺序。
        db.sql("UPDATE github_accounts SET updated_at='2001-01-01' WHERE id='1001'");
        db
    }

    fn new() -> Self {
        let db = Self::empty();
        db.sql(r#"
INSERT INTO repositories (id,account_id,owner,name,full_name,description,html_url,starred_at)
 VALUES ('1001:2','1001','owner','two','owner/two','project-2','https://github.com/owner/two','2026-01-01'),
        ('2002:2','2002','owner','two','owner/two','bob','https://github.com/owner/two','2026-01-01');
INSERT INTO annotations(repo_id,account_id,note_md,read_status,rating) VALUES('1001:2','1001','only-2','in_use',5);
INSERT INTO tags(id,account_id,name) VALUES('t','1001','legacy');
INSERT INTO repo_tags(repo_id,tag_id) VALUES ('1001:2','t');
INSERT INTO repo_readmes(repo_id,raw_markdown,content_hash,source_path,fetched_at)
 VALUES ('1001:2','README-only-2','hash','README.md','2026-01-01');
INSERT INTO repo_ai_documents(repo_id,summary_zh,model,prompt_version,source_hash,generated_at,one_liner_zh,card_json)
 VALUES ('1001:2','old','fixture','1','hash','2026-01-01','old','{"review_status":"confirmed","form":"app"}');
INSERT INTO inbox_items(id,account_id,original_url,normalized_url,title,item_type,repository_id)
 VALUES ('post','1001','https://example.invalid/post','https://example.invalid/post','旧来源','webpage',NULL),
        ('target','1001','https://github.com/owner/two','https://github.com/owner/two','原项目','github_repository','1001:2');
INSERT INTO capture_source_links(source_id,target_url) VALUES ('post','https://github.com/owner/two');
"#);
        db
    }

    fn conn(&self) -> Connection {
        crate::v2_ops::open_db(self.0.database_path()).unwrap()
    }
    fn sql(&self, sql: &str) {
        self.conn().execute_batch(sql).unwrap()
    }
    fn step(&self, rows: &[StarredRepository]) -> Counts {
        apply(&self.0, rows).unwrap()
    }

    fn check(&self, expected: &[(&str, &str)]) {
        self.check_retained(expected, 0)
    }
    fn check_retained(&self, expected: &[(&str, &str)], retained: i64) {
        let path = self.0.database_path();
        let page = library_view::list_library_view(
            path,
            &library_view::LibraryFilters {
                card_state: Some("all".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let mut actual: Vec<_> = page
            .items
            .iter()
            .filter(|r| r.id.starts_with("1001:"))
            .map(|r| (r.id.as_str(), r.full_name.as_str()))
            .collect();
        actual.sort();
        // 原有的全库守恒断言与新增加的当前账号可见范围分别检查。
        let active: i64 = self
            .conn()
            .query_row(
                "SELECT count(*) FROM repositories WHERE sync_status='active'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(active, expected.len() as i64 + 1 + retained);
        assert_eq!(page.total_count, expected.len() as i64 + retained);
        assert!(page.items.iter().all(|r| r.id != "2002:2"));
        assert!(library_view::get_library_detail(path, "2002:2").is_err());
        assert_eq!(actual, expected);
        let old = library_view::get_library_detail(path, OLD).unwrap();
        assert_eq!(old.item.description.as_deref(), Some("project-2"));
        assert_eq!(old.item.reading_status, "in_use");
        assert_eq!(old.item.card_review.as_deref(), Some("confirmed"));
        assert_eq!(old.readme_excerpt.as_deref(), Some("README-only-2"));
        assert_eq!(
            old.capture_sources
                .iter()
                .map(|s| s.id.as_str())
                .collect::<Vec<_>>(),
            ["post"]
        );
        let c = self.conn();
        let valid: bool = c.query_row(
        "SELECT
            EXISTS(SELECT 1 FROM annotations WHERE repo_id='1001:2' AND note_md='only-2' AND rating=5)
            AND EXISTS(SELECT 1 FROM repo_tags WHERE repo_id='1001:2' AND tag_id='t')
            AND EXISTS(SELECT 1 FROM repositories WHERE id='2002:2' AND description='bob' AND full_name='owner/two' AND sync_status='active')
            AND NOT EXISTS(SELECT 1 FROM pragma_foreign_key_check)", [], |r| r.get(0)).unwrap();
        assert!(valid);
        for &(id, name) in expected {
            let detail = library_view::get_library_detail(path, id).unwrap();
            assert_eq!(detail.item.full_name, name);
            if id == NEW {
                assert_eq!(detail.item.description.as_deref(), Some("project-9"));
                assert_eq!(detail.item.reading_status, "unread");
                assert!(!detail.item.has_card && detail.readme_excerpt.is_none());
                assert!(detail.capture_sources.is_empty());
                let blank: bool = c
                    .query_row(
                        "SELECT note_md='' AND rating IS NULL
                     AND NOT EXISTS(SELECT 1 FROM repo_tags WHERE repo_id=?1)
                     FROM annotations WHERE repo_id=?1 AND account_id='1001'",
                        [id],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert!(blank);
            }
        }
    }
}

#[test]
fn replaces_same_name_and_restores_old_identity() {
    let db = Lab::new();
    let rows = [repo(9, NAME)];
    assert_eq!(db.step(&rows), (vec![NEW.into()], 0, 1, 1));
    db.check(&[(NEW, NAME)]);
    assert_eq!(db.step(&[repo(2, NAME)]), (vec![], 1, 1, 1));
    db.check(&[(OLD, NAME)]);
}

#[test]
fn same_name_repeat_cannot_mix_old_and_new() {
    let db = Lab::new();
    db.step(&[repo(9, NAME)]);
    assert_eq!(db.step(&[repo(9, NAME)]), (vec![], 1, 0, 1));
    db.check(&[(NEW, NAME)]);
}

#[test]
fn previously_removed_owner_keeps_history() {
    let db = Lab::new();
    assert_eq!(db.step(&[]), (vec![], 0, 1, 0));
    assert_eq!(db.step(&[repo(9, NAME)]), (vec![NEW.into()], 0, 0, 1));
    db.check(&[(NEW, NAME)]);
}

#[test]
fn new_owner_before_and_after_rename() {
    for first in [false, true] {
        let db = Lab::new();
        let mut rows = [repo(9, NAME), repo(2, "owner/renamed")];
        if first {
            rows.reverse()
        }
        assert_eq!(db.step(&rows), (vec![NEW.into()], 1, 0, 2));
        db.check(&[(OLD, "owner/renamed"), (NEW, NAME)]);
        rows.reverse();
        assert_eq!(db.step(&rows), (vec![], 2, 0, 2));
        db.check(&[(OLD, "owner/renamed"), (NEW, NAME)]);
    }
}

#[test]
fn rename_and_swap_keep_attachments() {
    let db = Lab::new();
    db.step(&[repo(2, NAME), repo(9, "owner/nine")]);
    assert_eq!(
        db.step(&[repo(9, NAME), repo(2, "owner/nine")]),
        (vec![], 2, 0, 2)
    );
    db.check(&[(OLD, "owner/nine"), (NEW, NAME)]);
    assert_eq!(db.step(&[repo(2, "owner/renamed")]), (vec![], 1, 1, 1));
    db.check(&[(OLD, "owner/renamed")]);
}

#[test]
fn ambiguous_batch_fails_before_any_change() {
    let mut wrong = repo(7, "owner/mixed");
    wrong.account_id = "2002".into();
    for rows in [
        vec![repo(2, NAME), repo(9, "OWNER/TWO")],
        vec![repo(9, NAME), repo(2, NAME)],
        vec![repo(9, NAME), repo(9, "owner/b")],
        vec![wrong],
    ] {
        let db = Lab::new();
        assert!(apply(&db.0, &rows).is_err());
        db.check(&[(OLD, NAME)]);
    }
}

#[test]
fn duplicate_is_counted_once() {
    let db = Lab::new();
    assert_eq!(
        db.step(&[repo(9, "owner/nine"), repo(9, "owner/nine")]),
        (vec![NEW.into()], 0, 1, 1)
    );
    db.check(&[(NEW, "owner/nine")]);
}

#[test]
fn removal_failure_rolls_back_then_retries() {
    let db = Lab::new();
    db.sql("CREATE TRIGGER fail_removal BEFORE UPDATE OF sync_status ON repositories WHEN new.sync_status='removed' BEGIN SELECT RAISE(ABORT,'synthetic-removal-error'); END;");
    let rows = [repo(9, "owner/nine")];
    assert!(apply(&db.0, &rows)
        .unwrap_err()
        .contains("synthetic-removal-error"));
    db.check(&[(OLD, NAME)]);
    let count: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM annotations WHERE repo_id='1001:9'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    db.sql("DROP TRIGGER fail_removal");
    assert_eq!(db.step(&rows), (vec![NEW.into()], 0, 1, 1));
    db.check(&[(NEW, "owner/nine")]);
}

#[test]
fn full_pages_only_and_replay() {
    let db = Lab::new();
    let mut pages = Vec::new();
    let initial = crate::collect_authoritative_star_pages(2, |p| {
        pages.push(p);
        Ok(if p == 1 {
            vec![repo(2, NAME), repo(3, "owner/b")]
        } else {
            vec![]
        })
    })
    .unwrap();
    db.step(&initial);
    assert_eq!(pages, [1, 2]);
    let scan = |fail| {
        crate::collect_authoritative_star_pages(2, |p| match p {
            1 => Ok(vec![repo(2, NAME), repo(4, "owner/c")]),
            _ if fail => Err("page two".to_owned()),
            _ => Ok(vec![repo(5, "owner/d")]),
        })
        .and_then(|items| apply(&db.0, &items))
    };
    assert_eq!(scan(true).unwrap_err(), "page two");
    db.check(&[(OLD, NAME), ("1001:3", "owner/b")]);
    assert_eq!(
        scan(false).unwrap(),
        (vec!["1001:4".into(), "1001:5".into()], 1, 1, 3)
    );
    assert_eq!(scan(false).unwrap(), (vec![], 3, 0, 3));
    db.check(&[(OLD, NAME), ("1001:4", "owner/c"), ("1001:5", "owner/d")]);
}

mod durable_followups;
mod effects;
mod gist_collision;
mod history;
mod restore;

#[test]
fn hidden_url_never_opens_a_reassigned_name_or_api_response() {
    let db = Lab::new();
    let url = || {
        db.conn()
            .query_row(
                "SELECT html_url FROM repositories WHERE id='1001:2'",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
    };
    db.step(&[repo(2, "owner/moved"), repo(9, NAME)]);
    assert_eq!(url(), "https://github.com/owner/moved");
    db.step(&[repo(9, "owner/moved")]);
    assert_eq!(url(), "");
    db.step(&[repo(9, "owner/moved"), repo(2, "owner/back")]);
    assert_eq!(url(), "https://github.com/owner/back");
}

#[test]
fn cap_retains_explicit_local_identity_after_remote_removal() {
    let db = Lab::new();
    db.sql("UPDATE repositories SET retained_locally=1 WHERE id='1001:2'");
    assert_eq!(apply(&db.0, &[]).unwrap(), (vec![], 0, 0, 1));
    assert_eq!(db.conn().query_row("SELECT github_starred, sync_status,github_repository_id FROM repositories WHERE id='1001:2'",[],|r|Ok((r.get::<_,bool>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).unwrap(),(false,"active".into(),"2".into()));
}

#[test]
fn cap_retained_takeover_keeps_local_identity_and_only_opens_verified_urls() {
    let db = Lab::new();
    db.sql("UPDATE repositories SET retained_locally=1 WHERE id='1001:2'");
    for _ in 0..2 {
        db.step(&[repo(9, NAME)]);
        db.check(&[(OLD, "owner／two（原仓库 1001:2）"), (NEW, NAME)]);
        let old = library_view::get_library_detail(db.0.database_path(), OLD).unwrap();
        assert!(old.retained_locally && !old.github_starred);
        assert!(old.item.html_url.is_empty());
        let new = library_view::get_library_detail(db.0.database_path(), NEW).unwrap();
        assert!(new.github_starred && !new.retained_locally);
        assert_eq!(new.item.html_url, "https://github.com/owner/two");
        let saved = db.0.export_repository_library_snapshot("1001").unwrap();
        assert_eq!(saved.repositories.len(), 2);
        let row = saved
            .repositories
            .iter()
            .find(|row| row.github_repository_id.as_deref() == Some("2"))
            .unwrap();
        assert_eq!(
            (&*row.owner, &*row.name, &*row.note_markdown),
            ("owner", "two", "only-2")
        );
        assert_eq!(row.full_name, old.item.full_name);
        assert!(row.html_url.is_empty());
    }
    db.step(&[repo(9, NAME), repo(2, "owner/back")]);
    db.check(&[(OLD, "owner/back"), (NEW, NAME)]);
    let old = library_view::get_library_detail(db.0.database_path(), OLD).unwrap();
    assert_eq!(old.item.html_url, "https://github.com/owner/back");
    assert!(old.github_starred && old.retained_locally);
}
