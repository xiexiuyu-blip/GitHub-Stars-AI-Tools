//! 恢复先在独立副本里证明该库可启动，不能让待恢复库先替换工作资料。
use super::*;
use std::cell::Cell;

fn original() -> Lab {
    let lab = Lab::old("046");
    lab.seed("046");
    lab.conn()
        .execute_batch(
            "INSERT INTO ai_spend_requests VALUES('receipt','read','acct','succeeded',1200,700,300,
         '2026-01-01','2026-01-01','2026-01-01',0);",
        )
        .unwrap();
    lab
}

fn assert_original(live: &Lab) {
    for _ in 0..2 {
        assert!(migrate_database(&live.path()).unwrap().applied.is_empty());
        let c = live.conn();
        super::super::validate_restore(&c).unwrap();
        verify_fields(&c, true, true);
        assert_eq!(int(&c,"SELECT input_tokens+output_tokens FROM ai_spend_requests WHERE request_id='receipt' AND estimated=0"),1000);
        assert_eq!(
            text(
                &c,
                "SELECT spend_authorized_until FROM ai_jobs WHERE id='one'"
            ),
            "2999-01-01"
        );
    }
}

#[test]
fn reject_unbootable_before_request_and_before_install() {
    let mut accepted = Vec::new();
    for (version, reason, damage) in [
        ("046","orphan-receipt",r#"INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
            VALUES ('orphan','acct','summarize','pending','legacy-charge-due:v1:missing','{"owner":"missing","input":700,"output":300,"pending":0,"at":"2026-01-01"}')"#),
        ("046","column","ALTER TABLE github_recommendation_candidates RENAME COLUMN rationale_zh TO private_fixture_column"),
        ("046","table","DROP TABLE github_recommendation_candidates"),
        ("046","view-as-table","ALTER TABLE repo_readmes RENAME TO private_table; CREATE VIEW repo_readmes AS SELECT * FROM private_table"),
        ("046","migration-table-type","ALTER TABLE discover_channels RENAME TO shadow; CREATE VIEW discover_channels AS SELECT * FROM shadow"),
        ("046","public-view","DROP VIEW v_public_tools; CREATE VIEW v_public_tools AS SELECT * FROM unavailable_private_source"),
        ("046","missing-view","DROP VIEW v_public_contract"),
        ("046","table-as-view","DROP VIEW v_public_graph_edges; CREATE TABLE v_public_graph_edges(id TEXT)"),
        ("046","missing-version","DELETE FROM schema_migrations WHERE version='012'"),
        ("046","foreign-key","PRAGMA foreign_keys=OFF; INSERT INTO repo_tags(repo_id,tag_id) VALUES ('missing','other')"),
        ("046","unknown","INSERT INTO schema_migrations(version,name) VALUES('047','future')"),
        ("045","migration","CREATE TRIGGER stop BEFORE INSERT ON schema_migrations WHEN NEW.version='046' BEGIN SELECT raise(ABORT,'interrupted'); END"),
        ("043","legacy-column","ALTER TABLE github_recommendation_candidates RENAME COLUMN rationale_zh TO private_fixture_column"),
        ("029","legacy-gap","DELETE FROM schema_migrations WHERE version='002'"),
    ] {
        let lab = original();
        let source = Lab::old(version);
        let backups = lab.backups();
        let saved = backup::create_backup(&source.path(),&backups,BackupKind::Manual).unwrap();
        let candidate = backups.join(&saved.file_name);
        backup::request_restore(&lab.0,&backups,&saved.file_name,46).unwrap();
        let pending = lab.0.join("pending-restore.json");
        // 模拟旧版已安排恢复，没有源摘要。即使更换来自外部的备份也要重新检查结构。
        let mut legacy:serde_json::Value=serde_json::from_slice(&fs::read(&pending).unwrap()).unwrap();
        legacy.as_object_mut().unwrap().remove("sourceHash");
        fs::remove_file(&pending).unwrap();
        Connection::open(&candidate).unwrap().execute_batch(damage).unwrap();
        let bytes=fs::read(&candidate).unwrap();
        let request=backup::request_restore(&lab.0,&backups,&saved.file_name,46);
        if request.is_ok() {
            accepted.push((reason,"request"));
        } else {
            assert!(!pending.exists());
        }
        fs::write(&pending,serde_json::to_vec(&legacy).unwrap()).unwrap();
        let resets = Cell::new(0);
        let result=backup::apply_pending_restore(&lab.0,&backups,||{resets.set(resets.get()+1);Ok(())});
        println!("preflight {reason} request_rejected={} apply={result:?} resets={}",request.is_err(),resets.get());
        if resets.get()!=0 || matches!(result,Ok(Some(backup::RestoreReport{ok:true,..}))) {
            accepted.push((reason,"install"));
            continue;
        }
        assert!(matches!(result,Ok(Some(backup::RestoreReport{ok:false,..}))));
        assert_eq!(fs::read(&candidate).unwrap(),bytes);
        assert!(!pending.exists());
        assert_original(&lab);
    }
    assert!(accepted.is_empty(), "错误放行 {accepted:?}");
}

#[test]
fn original_unknown_ledger_is_never_replaced() {
    for damage in [
        "INSERT INTO schema_migrations(version,name) VALUES ('047','unregistered')",
        "DELETE FROM schema_migrations WHERE version='044'",
        "UPDATE schema_migrations SET name='wrong' WHERE version='044'",
    ] {
        let lab = original();
        let src = Lab::old("046");
        let saved = backup::create_backup(&src.path(), &lab.backups(), BackupKind::Manual).unwrap();
        backup::request_restore(&lab.0, &lab.backups(), &saved.file_name, 46).unwrap();
        lab.conn().execute_batch(damage).unwrap();
        let result = backup::apply_pending_restore(&lab.0, &lab.backups(), || {
            panic!("无权撤销未知版本的授权")
        });
        assert!(result.is_err());
        assert_eq!(int(&lab.conn(),"SELECT input_tokens+output_tokens FROM ai_spend_requests WHERE request_id='receipt'"),1000);
        assert_eq!(backup::list_backups(&lab.backups()).len(), 1);
    }
}

#[test]
fn old_and_current_rehearse_without_changing_the_backup() {
    for version in ["043", "044", "045", "046"] {
        let lab = original();
        let src = Lab::old(version);
        src.seed(version);
        src.conn()
            .execute("UPDATE annotations SET note_md='备份中的记录'", [])
            .unwrap();
        let saved = backup::create_backup(&src.path(), &lab.backups(), BackupKind::Manual).unwrap();
        let path = lab.backups().join(&saved.file_name);
        let bytes = fs::read(&path).unwrap();
        backup::request_restore(&lab.0, &lab.backups(), &saved.file_name, 46).unwrap();
        assert_original(&lab);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let report = backup::apply_pending_restore(&lab.0, &lab.backups(), || Ok(()))
            .unwrap()
            .unwrap();
        assert!(report.ok);
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let old =
            Connection::open(lab.backups().join(report.pre_restore_file_name.unwrap())).unwrap();
        assert_eq!(int(&old,"SELECT input_tokens+output_tokens FROM ai_spend_requests WHERE request_id='receipt'"),1000);
        for _ in 0..2 {
            migrate_database(&lab.path()).unwrap();
            assert_eq!(
                text(&lab.conn(), "SELECT note_md FROM annotations"),
                "备份中的记录"
            );
            validate_restore(&lab.conn()).unwrap();
        }
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn matching_receipt_only_settles_on_the_installed_database_once() {
    for version in ["043", "044", "046"] {
        let lab = original();
        let source = Lab::old(version);
        source.conn().execute_batch(r#"BEGIN;
            INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status)
            VALUES('payer','acct','repo_card','repository','acct:42','running');
            INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
            VALUES ('due','acct','summarize','pending','legacy-charge-due:v1:payer','{"owner":"payer","input":700,"output":300,"pending":0,"at":"2026-01-01"}');
            COMMIT;"#).unwrap();
        let saved =
            backup::create_backup(&source.path(), &lab.backups(), BackupKind::Manual).unwrap();
        let backup_path = lab.backups().join(&saved.file_name);
        let original_bytes = fs::read(&backup_path).unwrap();
        backup::request_restore(&lab.0, &lab.backups(), &saved.file_name, 46).unwrap();
        assert_original(&lab);
        let result = backup::apply_pending_restore(&lab.0, &lab.backups(), || Ok(()))
            .unwrap()
            .unwrap();
        assert!(result.ok);
        assert_eq!(
            int(&lab.conn(), "SELECT count(*) FROM jobs WHERE id='due'"),
            1
        );
        assert_eq!(
            text(&lab.conn(), "SELECT status FROM ai_jobs WHERE id='payer'"),
            "running"
        );
        for _ in 0..2 {
            migrate_database(&lab.path()).unwrap();
            crate::spend_guard::ledger::recover(&lab.path()).unwrap();
            assert_eq!(
                int(&lab.conn(), "SELECT count(*) FROM jobs WHERE id='due'"),
                0
            );
            assert_eq!(
                int(
                    &lab.conn(),
                    "SELECT sum(input_tokens+output_tokens) FROM ai_jobs WHERE status='succeeded'"
                ),
                1000
            );
        }
        assert_eq!(fs::read(&backup_path).unwrap(), original_bytes);
    }
}
