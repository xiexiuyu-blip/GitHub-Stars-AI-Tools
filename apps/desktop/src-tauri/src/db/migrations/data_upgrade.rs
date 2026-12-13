//! DATA-01.2–3 只用真实旧迁移和临时文件。单账号逐字段核对，避免仅靠行数验收。
use super::*;
use crate::{
    backup::{self, BackupKind},
    jobs,
    storage::AppStorage,
};
struct Lab(PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}
impl Lab {
    fn path(&self) -> PathBuf {
        self.0.join("fox-stars-lab.sqlite3")
    }
    fn backups(&self) -> PathBuf {
        self.0.join("backups")
    }
    fn conn(&self) -> Connection {
        Connection::open(self.path()).unwrap()
    }
    fn storage(&self) -> AppStorage {
        AppStorage::for_test(self.path())
    }
    fn old(version: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "fsl-data-{}-{}-{}",
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let lab = Self(root);
        let mut c = lab.conn();
        c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")
            .unwrap();
        for m in MIGRATIONS.iter().filter(|m| m.version <= version) {
            apply_one(&mut c, m).unwrap();
        }
        insert_test_account(&lab.path());
        lab
    }
    fn seed(&self, version: &str) {
        let c = self.conn();
        c.execute_batch(r#"PRAGMA foreign_keys=ON;
        INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at) VALUES ('acct:42','acct','fox','new','fox/new','https://github.com/fox/new','2026-01-01');
        INSERT INTO annotations(repo_id,account_id,note_md,read_status,rating) VALUES('acct:42','acct','人工笔记','in_use',5);
        INSERT INTO tags(id,account_id,name) VALUES('t','acct','我的标签');
        INSERT INTO repo_tags(repo_id,tag_id) VALUES('acct:42','t');
        INSERT INTO repo_ai_documents(repo_id,summary_zh,model,prompt_version,source_hash,generated_at,one_liner_zh,card_json) VALUES('acct:42','人工摘要','fixture','1','h','2026-01-01','人工一句话','{"review_status":"confirmed","form":"app"}');
        INSERT INTO inbox_items(id,account_id,original_url,normalized_url,title,item_type,user_note) VALUES('post','acct','https://example.invalid/post','https://example.invalid/post','帖子','webpage','推荐备注');
        INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,input_tokens,output_tokens) VALUES('used','acct','repo_card','repository','acct:42','succeeded',700,300);
        INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,spend_authorized_until) VALUES('one','acct','repo_card','repository','acct:42','queued','2999-01-01');
        INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json) VALUES
          ('batch','acct','summarize','succeeded','spend-batch:v1:2026-01-01','{"preview":{"stopTokens":36000},"start":"2026-01-01","until":"2999-01-01"}'),
          ('member','acct','summarize','succeeded','spend-member:v1:2026-01-01:one','{"repo":"acct:42","job":"one"}'),
          ('rename','acct','sync_stars','succeeded','stars-rename:v1:42','{"released":{"acct:42":"fox/old"}}'),
          ('old','acct','sync_stars','pending','old-work','{}');"#).unwrap();
        if version == "040" {
            c.execute_batch("INSERT INTO capture_sources(source_id,platform,body) VALUES('post','web','推荐原文');
            INSERT INTO capture_source_links(source_id,target_url) VALUES('post','https://github.com/fox/new/blob/main/a/SKILL.md')").unwrap();
        }
    }
}
fn int(c: &Connection, sql: &str) -> i64 {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}
fn text(c: &Connection, sql: &str) -> String {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn data_upgrade_refuses_unknown_and_mismatched_backups() {
    let lab = Lab::old("041");
    let c = lab.conn();
    c.execute_batch("INSERT INTO schema_migrations(version,name) VALUES('042','future')")
        .unwrap();
    assert!(migrate_database(&lab.path()).is_err());
    assert_eq!(
        text(&c, "SELECT max(version) FROM schema_migrations"),
        "042"
    );
}

#[test]
fn data_upgrade_rejects_foreign_041_backup() {
    let lab = Lab::old("041");
    let c = lab.conn();
    c.execute_batch("UPDATE schema_migrations SET name='capture_inbox_star' WHERE version='041'")
        .unwrap();
    let saved = backup::create_backup(&lab.path(), &lab.backups(), BackupKind::Manual).unwrap();
    assert!(backup::request_restore(&lab.0, &lab.backups(), &saved.file_name, 41).is_err());
    assert!(!lab.0.join("pending-restore.json").exists());
}

#[test]
fn data_upgrade_failure_at_041_rolls_back_040() {
    let lab = Lab::old("039");
    let c = lab.conn();
    c.execute_batch("CREATE TRIGGER stop_upgrade BEFORE INSERT ON schema_migrations WHEN NEW.version='041' BEGIN SELECT raise(ABORT,'模拟写入中断');END").unwrap();
    assert!(migrate_database(&lab.path()).is_err());
    assert_eq!(
        text(&c, "SELECT max(version) FROM schema_migrations"),
        "039"
    );
    assert_eq!(
        int(
            &c,
            "SELECT count(*) FROM sqlite_master WHERE name='capture_source_links'"
        ),
        0
    );
    c.execute_batch("DROP TRIGGER stop_upgrade").unwrap();
    assert_eq!(migrate_database(&lab.path()).unwrap().applied.len(), 2);
}

#[test]
fn data_upgrade_restored_receipt_is_history_only() {
    let lab = Lab::old("040");
    lab.seed("040");
    migrate_database(&lab.path()).unwrap();
    let control = jobs::queue_control_path(&lab.path());
    jobs::set_daily_budget(&control, 100000).unwrap();
    jobs::begin_full_scan(&control, &jobs::now_db_time(), 1).unwrap();
    let saved = backup::create_backup(&lab.path(), &lab.backups(), BackupKind::Manual).unwrap();
    backup::request_restore(&lab.0, &lab.backups(), &saved.file_name, 41).unwrap();
    let report = backup::apply_pending_restore(&lab.0, &lab.backups(), || {
        jobs::reset_spending_authorization(&control)
    })
    .unwrap()
    .unwrap();
    assert!(report.ok);
    let c = lab.conn();
    assert_eq!(
        int(
            &c,
            "SELECT count(*) FROM ai_jobs WHERE spend_authorized_until IS NOT NULL"
        ),
        0
    );
    assert!(jobs::read_control(&control).full_scan.is_none());
    assert_eq!(jobs::read_control(&control).daily_budget_tokens, 0);
    assert_eq!(int(&c,"SELECT count(*) FROM jobs WHERE id='batch' AND json_extract(payload_json,'$.revokedByRestore')=1"),1);
}

#[test]
fn data_upgrade_empty_gist_does_not_invent_a_remote_star() {
    let src = Lab::old("040");
    src.seed("040");
    migrate_database(&src.path()).unwrap();
    let dst = Lab::old("041");
    let snap = src
        .storage()
        .export_repository_library_snapshot("acct")
        .unwrap();
    dst.storage()
        .import_repository_library_snapshot("acct", &snap)
        .unwrap();
    assert_eq!(int(&dst.conn(),"SELECT count(*) FROM repositories WHERE id='acct:42' AND github_starred=0 AND retained_locally=1"),1);
}
