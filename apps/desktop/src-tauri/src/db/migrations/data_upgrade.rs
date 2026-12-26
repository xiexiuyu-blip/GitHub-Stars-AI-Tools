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
    fn empty() -> Self {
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
        Self(root)
    }
    fn old(version: &str) -> Self {
        let lab = Self::empty();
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
        if version >= "041" {
            c.execute_batch(
                "UPDATE repositories SET github_starred=1 WHERE id='acct:42';
            INSERT INTO repository_renames VALUES('stars-rename:v1:42','acct','acct:42','fox/old');
            DELETE FROM jobs WHERE id='rename';
            INSERT INTO capture_star_imports VALUES('acct','42','imported');",
            )
            .unwrap();
        }
        if version >= "040" {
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
    assert!(backup::request_restore(&lab.0, &lab.backups(), &saved.file_name, 43).is_err());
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
    assert_eq!(migrate_database(&lab.path()).unwrap().applied.len(), 7);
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
    backup::request_restore(&lab.0, &lab.backups(), &saved.file_name, 46).unwrap();
    let report = backup::apply_pending_restore(&lab.0, &lab.backups(), || {
        jobs::reset_spending_authorization(&control)
    })
    .unwrap()
    .unwrap();
    assert!(report.ok);
    let c = lab.conn();
    verify_fields(&c, true, true);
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

fn verify_fields(c: &Connection, has_source: bool, upgraded: bool) {
    assert_eq!(text(c, "PRAGMA integrity_check"), "ok");
    assert_eq!(int(c, "SELECT count(*) FROM pragma_foreign_key_check"), 0);
    assert_eq!(
        int(
            c,
            r#"SELECT count(*) FROM v_public_repositories WHERE id='acct:42' AND account_id='acct' AND full_name='fox/new' AND note_md='人工笔记' AND read_status='in_use' AND rating=5 AND one_liner_zh='人工一句话' AND summary_zh='人工摘要' AND json_extract(card_json,'$.review_status')='confirmed' AND json_extract(tags_json,'$[0]')='我的标签'"#
        ),
        1
    );
    assert_eq!(int(c,"SELECT count(*) FROM inbox_items WHERE id='post' AND original_url='https://example.invalid/post' AND user_note='推荐备注'"),1);
    assert_eq!(
        int(
            c,
            "SELECT count(*) FROM jobs WHERE id='old' AND status='pending'"
        ),
        1
    );
    assert_eq!(int(c,"SELECT count(*) FROM ai_jobs WHERE id='used' AND target_id='acct:42' AND input_tokens=700 AND output_tokens=300 AND status='succeeded'"),1);
    assert_eq!(int(c,"SELECT count(*) FROM jobs WHERE (id='batch' AND json_extract(payload_json,'$.preview.stopTokens')=36000) OR (id='member' AND json_extract(payload_json,'$.repo')='acct:42')"),2);
    if upgraded {
        assert_eq!(int(c,"SELECT count(*) FROM repository_renames WHERE repo_id='acct:42' AND account_id='acct' AND old_name='fox/old' AND receipt_id='stars-rename:v1:42'"),1);
        assert_eq!(int(c, "SELECT count(*) FROM jobs WHERE id='rename'"), 0);
    } else {
        assert_eq!(int(c, "SELECT count(*) FROM jobs WHERE id='rename'"), 1);
    }
    if has_source {
        assert_eq!(int(c,"SELECT count(*) FROM capture_source_links l JOIN capture_sources s USING(source_id) WHERE s.body='推荐原文' AND l.source_id='post' AND l.target_url='https://github.com/fox/new/blob/main/a/SKILL.md'"),1);
    }
}

#[test]
fn data_upgrade_wal_preimage_and_second_run_preserve_each_field() {
    for version in ["039", "040"] {
        let lab = Lab::old(version);
        let live = lab.conn();
        live.execute_batch("PRAGMA wal_autocheckpoint=0;").unwrap();
        lab.seed(version);
        live.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
            INSERT INTO tags(id,account_id,name) VALUES('wal','acct','WAL 已提交');",
        )
        .unwrap();
        assert!(
            lab.0
                .join("fox-stars-lab.sqlite3-wal")
                .metadata()
                .unwrap()
                .len()
                > 32
        );
        let report = migrate_database(&lab.path()).unwrap();
        assert_eq!(report.applied.len(), if version == "039" { 7 } else { 6 });
        let saved = Connection::open_with_flags(
            report.backup_path.unwrap(),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(
            text(&saved, "SELECT max(version) FROM schema_migrations"),
            version
        );
        verify_fields(&saved, version == "040", false);
        assert_eq!(
            text(&saved, "SELECT name FROM tags WHERE id='wal'"),
            "WAL 已提交"
        );
        for _ in 0..2 {
            let c = lab.conn();
            assert_eq!(
                text(&c, "SELECT max(version) FROM schema_migrations"),
                "046"
            );
            assert_eq!(
                text(
                    &c,
                    "SELECT spend_authorized_until FROM ai_jobs WHERE id='one'"
                ),
                "2999-01-01"
            );
            verify_fields(&c, version == "040", true);
            assert_eq!(
                text(&c, "SELECT name FROM tags WHERE id='wal'"),
                "WAL 已提交"
            );
            assert_eq!(
                crate::library_view::get_library_detail(&lab.path(), "acct:42")
                    .unwrap()
                    .capture_sources
                    .len(),
                usize::from(version == "040")
            );
            let again = migrate_database(&lab.path()).unwrap();
            assert!(again.applied.is_empty() && again.backup_path.is_none());
        }
    }
}

#[test]
fn data_upgrade_write_failure_before_first_statement_and_invalid_fk_stop() {
    let lab = Lab::old("040");
    lab.seed("040");
    fs::write(lab.backups(), b"blocked").unwrap();
    assert!(migrate_database(&lab.path()).is_err());
    verify_fields(&lab.conn(), true, false);
    fs::remove_file(lab.backups()).unwrap();
    lab.conn()
        .execute_batch(
            "PRAGMA foreign_keys=OFF;INSERT INTO repo_tags(repo_id,tag_id) VALUES('missing','t')",
        )
        .unwrap();
    assert!(migrate_database(&lab.path()).is_err());
    assert_eq!(
        text(&lab.conn(), "SELECT max(version) FROM schema_migrations"),
        "040"
    );
}

#[test]
fn data_upgrade_restore_failed_revoke_keeps_pending_and_never_replaces_again() {
    let lab = Lab::old("040");
    lab.seed("040");
    migrate_database(&lab.path()).unwrap();
    let clean = backup::create_backup(&lab.path(), &lab.backups(), BackupKind::Manual).unwrap();
    lab.conn().execute_batch("CREATE TRIGGER stop_reset BEFORE UPDATE ON jobs WHEN OLD.id='batch' BEGIN SELECT RAISE(IGNORE);END").unwrap();
    let saved = backup::create_backup(&lab.path(), &lab.backups(), BackupKind::Manual).unwrap();
    lab.conn()
        .execute_batch("UPDATE annotations SET note_md='恢复前新增'")
        .unwrap();
    backup::request_restore(&lab.0, &lab.backups(), &saved.file_name, 46).unwrap();
    let err =
        backup::apply_pending_restore(&lab.0, &lab.backups(), || panic!("撤销失败不能启动消费者"))
            .unwrap_err();
    assert!(err.contains("停止启动"));
    assert!(lab.0.join("pending-restore.json").exists());
    assert_eq!(
        text(
            &lab.conn(),
            "SELECT spend_authorized_until FROM ai_jobs WHERE id='one'"
        ),
        "2999-01-01"
    );
    assert_eq!(
        text(&lab.conn(), "SELECT note_md FROM annotations"),
        "恢复前新增"
    );
    assert!(
        backup::apply_pending_restore(&lab.0, &lab.backups(), || panic!("坏快照不能撤权或切库"))
            .is_err()
    );
    fs::rename(
        lab.backups().join(&saved.file_name),
        lab.backups().join("rejected.sqlite3"),
    )
    .unwrap();
    let rejected =
        backup::apply_pending_restore(&lab.0, &lab.backups(), || panic!("不能撤销原库权限"))
            .unwrap()
            .unwrap();
    assert!(!rejected.ok);
    assert_eq!(
        text(&lab.conn(), "SELECT note_md FROM annotations"),
        "恢复前新增"
    );
    backup::request_restore(&lab.0, &lab.backups(), &clean.file_name, 46).unwrap();
    let result = backup::apply_pending_restore(&lab.0, &lab.backups(), || {
        jobs::reset_spending_authorization(&jobs::queue_control_path(&lab.path()))
    })
    .unwrap()
    .unwrap();
    assert!(result.ok);
    let before =
        Connection::open(lab.backups().join(result.pre_restore_file_name.unwrap())).unwrap();
    assert_eq!(
        text(&before, "SELECT note_md FROM annotations"),
        "恢复前新增"
    );
    assert_eq!(
        text(&lab.conn(), "SELECT note_md FROM annotations"),
        "人工笔记"
    );
    lab.conn()
        .execute("UPDATE annotations SET note_md='替换后新增'", [])
        .unwrap();
    assert!(
        backup::apply_pending_restore(&lab.0, &lab.backups(), || panic!("不得再次替换"))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        text(&lab.conn(), "SELECT note_md FROM annotations"),
        "替换后新增"
    );
    assert!(!lab.0.join("pending-restore.json").exists());
}

#[test]
fn data_upgrade_both_v1_formats_empty_and_existing_keep_uncarried_fields() {
    let src = Lab::old("040");
    src.seed("040");
    migrate_database(&src.path()).unwrap();
    crate::local_captures::seed_for_restore(&src.path());
    src.conn().execute_batch("INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,input_tokens,output_tokens,reserved_at,sent_at,settled_at)
        VALUES('private-device-request-044','probe','succeeded',64,7,2,'2026-01-01','2026-01-01','2026-01-01')").unwrap();
    let control = jobs::queue_control_path(&src.path());
    jobs::set_on_demand_budget(&control, 50000).unwrap();
    jobs::set_all_paid_paused(&control, true).unwrap();
    let library = src
        .storage()
        .export_repository_library_snapshot("acct")
        .unwrap();
    let notes = src.storage().export_annotation_snapshot("acct").unwrap();
    for payload in [
        serde_json::to_string(&library).unwrap(),
        serde_json::to_string(&notes).unwrap(),
    ] {
        for private in [
            "本机对账",
            "fox/canonical",
            "人工摘要",
            "推荐原文",
            "推荐备注",
            "fox/old",
            "private-device-request-044",
            "ai_spend_requests",
            "onDemandDailyBudgetTokens",
            "pauseAllPaidAi",
            "stopTokens",
            "2999-01-01",
            "SKILL.md",
        ] {
            assert!(!payload.contains(private));
        }
    }
    let empty = Lab::old("041");
    let result = empty
        .storage()
        .import_annotation_snapshot("acct", &notes)
        .unwrap();
    assert_eq!(result.skipped_repository_count, 1);
    assert_eq!(int(&empty.conn(), "SELECT count(*) FROM repositories"), 0);
    empty
        .storage()
        .import_repository_library_snapshot("acct", &library)
        .unwrap();
    assert_eq!(
        text(
            &empty.conn(),
            "SELECT note_md FROM annotations WHERE repo_id='acct:42'"
        ),
        "人工笔记"
    );
    assert_eq!(int(&empty.conn(),"SELECT (SELECT count(*) FROM jobs)+(SELECT count(*) FROM ai_jobs)+(SELECT count(*) FROM capture_source_links)+(SELECT count(*) FROM repository_renames)+(SELECT count(*) FROM repo_ai_documents)"),0);
    for annotation in [true, false] {
        let c = src.conn();
        c.execute_batch("UPDATE annotations SET note_md='待回导';UPDATE ai_jobs SET spend_authorized_until=NULL;UPDATE jobs SET payload_json=json_set(payload_json,'$.revokedByRestore',1) WHERE id='batch'").unwrap();
        if annotation {
            src.storage()
                .import_annotation_snapshot("acct", &notes)
                .unwrap();
        } else {
            src.storage()
                .import_repository_library_snapshot("acct", &library)
                .unwrap();
        }
        verify_fields(&c, true, true);
        assert_eq!(
            int(
                &c,
                "SELECT count(*) FROM ai_jobs WHERE spend_authorized_until IS NOT NULL"
            ),
            0
        );
        assert!(!crate::spend_contract::fits(&c, "2026-01-01", 1).unwrap());
    }
}

mod preflight;
mod rehearsal;
mod spend_schema;
