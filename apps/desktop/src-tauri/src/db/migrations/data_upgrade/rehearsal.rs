//! 只生成合成演练数据。配套旧代码在独立目录运行，每份升级前快照只交给配套旧版。
use super::*;

fn export_copy(path: &Path, version: &str, label: &str) {
    let Some(dest) = std::env::var_os("FSL_SYNTHETIC_REHEARSAL") else {
        return;
    };
    let dir = PathBuf::from(dest).canonicalize().unwrap();
    assert_eq!(
        dir.parent(),
        Some(std::env::temp_dir().canonicalize().unwrap().as_path())
    );
    assert!(dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("fsl-rollback-"));
    let mut source = fs::File::open(path).unwrap();
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(dir.join(format!("{version}-{label}.db")))
        .unwrap();
    std::io::copy(&mut source, &mut file).unwrap();
    file.sync_all().unwrap();
}

#[test]
fn clean_install_and_reopen() {
    let lab = Lab::empty();
    let report = migrate_database(&lab.path()).unwrap();
    assert_eq!(report.applied.len(), MIGRATIONS.len());
    assert!(report.backup_path.is_none());
    assert!(migrate_database(&lab.path()).unwrap().applied.is_empty());
    assert_eq!(
        text(&lab.conn(), "SELECT max(version) FROM schema_migrations"),
        "046"
    );
    assert_eq!(int(&lab.conn(), "SELECT count(*) FROM repositories"), 0);
}

#[test]
fn paired_preimage_and_preserved_writes() {
    for version in ["039", "040", "041", "042", "043", "044", "045", "046"] {
        let lab = Lab::old(version);
        lab.seed(version);
        if version >= "042" {
            crate::local_captures::seed_for_restore(&lab.path());
            if version >= "043" {
                lab.conn()
                    .execute(
                        "UPDATE local_targets SET github_repository_id='42' WHERE kind='项目'",
                        [],
                    )
                    .unwrap();
            }
        }
        if version >= "045" {
            seed_reader(&lab)
        }
        if version == "046" {
            seed_channel_and_spend(&lab);
        }
        let has_source = version >= "040";
        lab.conn().execute_batch("INSERT INTO inbox_items(id,account_id,original_url,normalized_url,title,item_type,repository_id,user_note)
            VALUES ('mine','acct','https://github.com/fox/new','https://github.com/fox/new','fox/new','github_repository','acct:42','个人标记')").unwrap();

        let pre = if version == "046" {
            // 2.3.0 和 2.3.1 结构一致，用显式升级前备份回退，无迁移时不得生成迁移前副本。
            let snapshot =
                backup::create_backup(&lab.path(), &lab.backups(), BackupKind::Manual).unwrap();
            assert_eq!(snapshot.schema_version.as_deref(), Some(version));
            let upgraded = migrate_database(&lab.path()).unwrap();
            assert!(upgraded.applied.is_empty() && upgraded.backup_path.is_none());
            lab.backups().join(snapshot.file_name)
        } else {
            // 在最后一个迁移中断，先用原结构校验，再重新启动完成迁移。
            lab.conn().execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON schema_migrations WHEN NEW.version='046' BEGIN SELECT RAISE(ABORT,'模拟中断'); END").unwrap();
            assert!(migrate_database(&lab.path()).is_err());
            verify_fields(&lab.conn(), has_source, version >= "041");
            assert_eq!(
                text(&lab.conn(), "SELECT max(version) FROM schema_migrations"),
                version
            );
            lab.conn().execute_batch("DROP TRIGGER interrupt").unwrap();
            let upgraded = migrate_database(&lab.path()).unwrap();
            let applied: Vec<_> = upgraded
                .applied
                .iter()
                .map(|entry| entry.split_once(' ').expect("迁移记录包含版本与名称").0)
                .collect();
            let expected: Vec<_> = ["040", "041", "042", "043", "044", "045", "046"]
                .into_iter()
                .filter(|&next| next > version)
                .collect();
            assert_eq!(applied, expected, "从 {version} 升级不得跳过或重复中间版本");
            upgraded.backup_path.unwrap()
        };
        let before =
            Connection::open_with_flags(&pre, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        verify_fields(&before, has_source, version >= "041");
        assert_eq!(
            text(&before, "SELECT max(version) FROM schema_migrations"),
            version
        );
        drop(before);
        export_copy(&pre, version, "before");
        for _ in 0..2 {
            let reopened = migrate_database(&lab.path()).unwrap();
            assert!(reopened.applied.is_empty() && reopened.backup_path.is_none());
        }
        verify_fields(&lab.conn(), has_source, true);
        assert_eq!(
            text(
                &lab.conn(),
                "SELECT github_repository_id FROM repositories WHERE id='acct:42'"
            ),
            "42"
        );
        let detail = crate::library_view::get_library_detail(&lab.path(), "acct:42").unwrap();
        assert_eq!(detail.capture_sources.len(), 1 + usize::from(has_source));
        assert!(detail
            .capture_sources
            .iter()
            .any(|s| s.user_note == "个人标记"));

        if version >= "042" {
            assert_eq!(int(&lab.conn(),"SELECT count(*) FROM local_project_urls WHERE url='https://github.com/fox/canonical'"),1);
            crate::local_captures::check_restored(&lab.path());
        }
        crate::local_captures::seed_for_restore(&lab.path());
        assert_eq!(
            int(&lab.conn(), "SELECT count(*) FROM ai_spend_requests"),
            i64::from(version == "046")
        );
        let pristine =
            backup::create_backup(&lab.path(), &lab.backups(), BackupKind::Manual).unwrap();
        export_copy(&lab.backups().join(pristine.file_name), version, "upgraded");
        if version < "046" {
            seed_channel_and_spend(&lab)
        }
        if version < "045" {
            seed_reader(&lab)
        }
        let saved = backup::create_backup(&lab.path(), &lab.backups(), BackupKind::Manual).unwrap();
        lab.conn().execute_batch("INSERT INTO inbox_items(id,account_id,original_url,normalized_url,title,item_type,user_note)
            VALUES ('later','acct','https://example.invalid/new','https://example.invalid/new','新增','webpage','升级后新增');
            UPDATE annotations SET note_md='升级后修改' WHERE repo_id='acct:42';
            INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,input_tokens,output_tokens)
            VALUES ('later-used','acct','repo_card','repository','acct:42','succeeded',17,3);").unwrap();
        lab.conn()
            .execute("UPDATE local_captures SET note='待还原'", [])
            .unwrap();
        let control = jobs::queue_control_path(&lab.path());
        jobs::set_daily_budget(&control, 90000).unwrap();
        jobs::set_on_demand_budget(&control, 50000).unwrap();
        jobs::begin_full_scan(&control, &jobs::now_db_time(), 1).unwrap();
        fs::write(lab.backups().join("damaged.sqlite3"), b"broken").unwrap();
        assert!(
            backup::request_restore(&lab.0, &lab.backups(), "damaged.sqlite3", 46)
                .unwrap_err()
                .contains("损坏")
        );
        assert!(!lab.0.join("pending-restore.json").exists());
        backup::request_restore(&lab.0, &lab.backups(), &saved.file_name, 46).unwrap();
        let result = backup::apply_pending_restore(&lab.0, &lab.backups(), || {
            jobs::reset_spending_authorization(&control)?;
            backup::sync_authorization_file(&control)
        })
        .unwrap()
        .unwrap();
        assert!(result.ok);
        let preserved = lab.backups().join(result.pre_restore_file_name.unwrap());
        let recovery =
            Connection::open_with_flags(&preserved, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .unwrap();
        assert_eq!(text(&recovery, "PRAGMA integrity_check"), "ok");
        assert_eq!(
            int(&recovery, "SELECT count(*) FROM pragma_foreign_key_check"),
            0
        );
        assert_eq!(
            text(
                &recovery,
                "SELECT user_note FROM inbox_items WHERE id='later'"
            ),
            "升级后新增"
        );
        assert_eq!(
            text(
                &recovery,
                "SELECT note_md FROM annotations WHERE repo_id='acct:42'"
            ),
            "升级后修改"
        );
        assert_eq!(
            int(
                &recovery,
                "SELECT sum(input_tokens+output_tokens) FROM ai_jobs WHERE status='succeeded'"
            ),
            1020
        );
        drop(recovery);
        export_copy(&preserved, version, "preserved");
        verify_fields(&lab.conn(), has_source, true);
        crate::local_captures::check_restored(&lab.path());
        assert_eq!(int(&lab.conn(),"SELECT input_tokens+output_tokens FROM ai_spend_requests WHERE request_id='anonymous-spend' AND account_id IS NULL"),1000);
        assert_eq!(int(&lab.conn(),"SELECT count(*) FROM discover_channels c JOIN discover_channel_snapshots s ON c.id=s.channel_id WHERE name='演练频道' AND items_json='[]'"),1);
        assert_eq!(int(&lab.conn(),"SELECT count(*) FROM reading_sources JOIN reading_translations USING(repo_id,source_kind) WHERE markdown='public' AND translated_json='[]'"),1);
        assert_eq!(
            int(
                &lab.conn(),
                "SELECT count(*) FROM ai_spend_requests WHERE usage_scope='read'"
            ),
            0
        );
        let ctl = jobs::read_control(&control);
        assert_eq!(ctl.on_demand_daily_budget_tokens, 0);
        assert!(ctl.full_scan.is_none() && ctl.daily_budget_tokens == 0);
        assert_eq!(
            int(
                &lab.conn(),
                "SELECT count(*) FROM ai_jobs WHERE spend_authorized_until IS NOT NULL"
            ),
            0
        );
        assert_eq!(
            int(
                &lab.conn(),
                "SELECT json_extract(payload_json,'$.revokedByRestore') FROM jobs WHERE id='batch'"
            ),
            1
        );
        assert!(migrate_database(&lab.path()).unwrap().applied.is_empty());
        assert!(
            backup::apply_pending_restore(&lab.0, &lab.backups(), || panic!("不得重复恢复"))
                .unwrap()
                .is_none()
        );
    }
}

fn seed_reader(lab: &Lab) {
    lab.conn().execute_batch("INSERT INTO reading_sources(repo_id,full_name,source_kind,source_path,git_ref,revision,markdown,fetched_at)
             VALUES('42','fox/new','readme','README.md','trunk','rev','public',1);
             INSERT INTO reading_translations VALUES('public','42','readme','README.md','slot','zh-CN','one','two','[]',1);").unwrap();
}

fn seed_channel_and_spend(lab: &Lab) {
    lab.conn().execute_batch("INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,input_tokens,output_tokens,reserved_at,sent_at,settled_at) VALUES('anonymous-spend','solve-rerank','succeeded',10000,700,300,'2026-01-02','2026-01-02','2026-01-02')").unwrap();
    lab.conn()
            .execute_batch(
                "BEGIN;
          INSERT INTO discover_channels VALUES('fixture','local','演练频道',1,'github',1,'{\"keywords\":[\"media\"],\"language\":\"rust\",\"target_os\":\"\",\"form_hint\":\"\",\"pushed_within_days\":0,\"exclude_keywords\":[]}',1);
          INSERT INTO discover_channel_snapshots VALUES('fixture',1,1,'[]');COMMIT;",
            )
            .unwrap();
}
