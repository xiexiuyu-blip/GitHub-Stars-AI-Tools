use super::*;
use crate::{backup, jobs, spend_guard::testing::Dir};

fn row(c: &Connection, id: &str) -> (String, i64, i64, bool, bool) {
    c.query_row("SELECT status,input_tokens,output_tokens,settled_at IS NOT NULL,estimated FROM ai_spend_requests WHERE request_id=?1",
        [id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).unwrap()
}

#[test]
fn rework_restore_reconciles_the_live_044_before_taking_its_preservation_copy() {
    let d = Dir::new();
    let p = d.path();
    let data = p.parent().unwrap();
    let backups = data.join("backups");
    let saved = backup::create_backup(p, &backups, backup::BackupKind::Manual).unwrap();
    let db = Connection::open(p).unwrap();
    // R2 已收到的回执停在第一次提交；另一笔只有发送意图；第三笔尚未发出。
    db.execute_batch("INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,reserved_at,sent_at,input_tokens,output_tokens)
        VALUES ('confirmed','solve-rerank','succeeded',10000,'2026-01-01','2026-01-01',700,300),
               ('unknown','solve-rerank','sent',10000,'2026-01-01','2026-01-01',0,0),
               ('unsent','read','reserved',10000,'2026-01-01',NULL,0,0);
        CREATE TRIGGER reject_reconcile BEFORE UPDATE OF settled_at ON ai_spend_requests
        BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
    drop(db);
    let ctl = jobs::queue_control_path(p);
    jobs::set_on_demand_budget(&ctl, 50_000).unwrap();
    backup::request_restore(data, &backups, &saved.file_name, 46).unwrap();
    assert!(
        backup::apply_pending_restore(data, &backups, || jobs::reset_spending_authorization(&ctl))
            .is_err()
    );
    assert!(data.join("pending-restore.json").exists());
    let db = Connection::open(p).unwrap();
    assert_eq!(
        row(&db, "confirmed"),
        ("succeeded".into(), 700, 300, false, false)
    );
    assert!(!backup::list_backups(&backups)
        .iter()
        .any(|b| b.kind == backup::BackupKind::PreRestore));
    db.execute_batch("DROP TRIGGER reject_reconcile").unwrap();
    drop(db);
    let report =
        backup::apply_pending_restore(data, &backups, || jobs::reset_spending_authorization(&ctl))
            .unwrap()
            .unwrap();
    assert!(report.ok);
    let image = backups.join(report.pre_restore_file_name.unwrap());
    let preserved =
        Connection::open_with_flags(image, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(
        row(&preserved, "confirmed"),
        ("succeeded".into(), 700, 300, true, false)
    );
    assert_eq!(
        row(&preserved, "unknown"),
        ("cancelled".into(), 10000, 0, true, true)
    );
    assert_eq!(
        row(&preserved, "unsent"),
        ("cancelled".into(), 0, 0, true, false)
    );
    assert_eq!(
        preserved
            .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    let active = Connection::open(p).unwrap();
    assert_eq!(
        active
            .query_row("SELECT count(*) FROM ai_spend_requests", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(
        backup::apply_pending_restore(data, &backups, || panic!("不得重放"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn rework_terminal_unknown_is_not_a_running_task_but_is_never_destroyed() {
    for background in [true, false] {
        let d = Dir::new();
        let p = d.path();
        let c = Connection::open(p).unwrap();
        if background {
            c.execute("INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,input_tokens,reserved_tokens,spend_scope,finished_at,updated_at)
               VALUES('j','acct','repo_card','repository','j','cancelled',10000,10000,'background',?1,?1)",[jobs::now_db_time()]).unwrap();
        } else {
            c.execute("INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,reserved_at,sent_at,settled_at,estimated,input_tokens)
               VALUES('p','probe','cancelled',37,?1,?1,?1,1,37)",[jobs::now_db_time()]).unwrap();
        }
        drop(c);
        let ctl = jobs::queue_control_path(p);
        jobs::set_on_demand_budget(&ctl, 100_000).unwrap();
        let old = DatabaseGeneration::capture(p).unwrap();
        let reservation = prepare_for_restore_restart(p).expect("非破坏性交接不应误报在途");
        assert!(old.enter().is_err());
        drop(reservation);
        assert!(old.enter().is_ok());
        assert!(clear_after_revocation(p).is_err(), "不能丢失待核对行");
        let snap = crate::spend_guard::ledger::snapshot(p).expect("放弃清空后可重新查看");
        assert_eq!((snap.on_demand_limit, snap.total24h), (0, 0));
        assert!(snap.pause_all_paid_ai);
        assert_eq!(
            if background {
                snap.background_pending
            } else {
                snap.probe_pending
            },
            if background { 10000 } else { 37 }
        );
        assert!(p.is_file());
    }
}

#[test]
fn rework_a_reconciled_zero_estimate_is_not_an_outstanding_charge() {
    let d = Dir::new();
    let p = d.path();
    let c = Connection::open(p).unwrap();
    c.execute("INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
        VALUES('receipt','acct','summarize','succeeded','spend-estimate:v1:claim',json_object('owner','j','tokens',0,'known',0))", []).unwrap();
    drop(c);
    clear_after_revocation(p).unwrap();
    assert!(!p.exists());
}

#[test]
fn rework_clear_removes_vector_cache_only_after_the_writers_release_it() {
    let d = Dir::new();
    let path = d.path();
    let index = path.parent().unwrap().join("vector-index");
    fs::create_dir(&index).unwrap();
    fs::write(index.join("fixture"), b"cache").unwrap();
    let generation = DatabaseGeneration::capture(path).unwrap();
    let active = generation.enter().unwrap();
    assert!(clear_after_revocation(path).is_err());
    assert!(index.join("fixture").exists());
    assert!(path.exists());
    drop(active);
    clear_after_revocation(path).unwrap();
    assert!(!index.exists());
    assert!(!path.exists());
    assert!(generation.enter().is_err());
}

#[test]
fn v231_explicit_review_is_required_before_clear_then_the_old_library_retires() {
    use crate::spend_guard::{ledger, review::review};
    let d = Dir::new();
    let p = d.path();
    let g = DatabaseGeneration::capture(p).unwrap();
    let ctl = jobs::queue_control_path(p);
    jobs::set_on_demand_budget(&ctl, 40000).unwrap();
    let at = "2025-01-01T02:03:04.000Z";
    let c = Connection::open(p).unwrap();
    c.execute("INSERT INTO ai_spend_requests(request_id,usage_scope,status,estimated,reserved_tokens,input_tokens,reserved_at,sent_at,settled_at)
        VALUES('original','read','cancelled',1,10000,13000,?1,?1,?1)",[at]).unwrap();
    drop(c);
    assert!(clear_after_revocation(p).is_err());
    assert!(g.enter().is_ok());
    let preview = review(p, None, false).unwrap();
    let data = serde_json::to_value(preview).unwrap();
    assert_eq!(data["onDemand"][0]["reserved"], 13000);
    assert_eq!(ledger::snapshot(p).unwrap().on_demand_pending, 13000);
    review(p, Some(data["previewId"].as_str().unwrap().into()), true).unwrap();
    assert_eq!(ledger::snapshot(p).unwrap().on_demand_pending, 0);
    clear_after_revocation(p).unwrap();
    assert!(g.enter().is_err());
    assert!(!p.exists());
    assert!(!p.parent().unwrap().join("backups").exists());
}

#[test]
fn b070_retry_before_review_blocks_clear_until_explicit_confirmation() {
    use crate::spend_guard::{
        ledger,
        review::{disposable, review},
    };
    for original_start in [Some("2025-01-01T02:03:04.000Z"), None] {
        let d = Dir::new();
        let p = d.path();
        let c = Connection::open(p).unwrap();
        c.execute("INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,attempts,input_tokens,spend_scope,started_at,finished_at,updated_at)
            VALUES('job','acct','repo_card','repository','repo','failed',1,12000,'background',?1,'2025-01-01T02:04:00.000Z','2025-01-01T03:05:00.000Z')",[original_start]).unwrap();
        c.execute_batch("INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
            VALUES('estimate','acct','summarize','succeeded','spend-estimate:v1:3:job:1:',json_object('owner','job','tokens',12000,'known',0))").unwrap();
        assert_eq!(
            crate::v2_ops::retry_failed_row(&c, "job", &jobs::day_ago_db_time()).unwrap(),
            1
        );
        let eligible = disposable(&c);
        drop(c);
        assert!(clear_after_revocation(p).is_err());
        assert!(p.exists());
        assert_eq!(ledger::snapshot(p).unwrap().background_pending, 12000);
        assert_eq!(eligible, Ok(false));
        let batch = serde_json::to_value(review(p, None, false).unwrap()).unwrap();
        assert_eq!(batch["background"][0]["reserved"], 12000);
        assert_eq!(batch["background"][0]["withinWindow"], false);
        review(p, Some(batch["previewId"].as_str().unwrap().into()), true).unwrap();
        assert!(disposable(&Connection::open(p).unwrap()).unwrap());
        clear_after_revocation(p).unwrap();
        assert!(!p.exists());
    }
}
