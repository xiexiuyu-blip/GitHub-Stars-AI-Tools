use super::*;
use crate::{
    backup, jobs,
    spend_guard::{self, testing::Dir},
};
use rusqlite::OpenFlags;
use std::sync::mpsc;

fn existing(path: &Path) -> Connection {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap()
}

fn assert_whole(path: &Path) {
    let c = existing(path);
    assert_eq!(
        c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
    assert_eq!(
        c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
            .get::<_, i64>(
            0
        ))
        .unwrap(),
        0
    );
    assert_eq!(
        c.query_row("SELECT max(version) FROM schema_migrations", [], |r| r
            .get::<_, String>(
            0
        ))
        .unwrap(),
        "045"
    );
}

#[test]
fn clear_refuses_a_live_writer_and_preserves_its_committed_data() {
    let d = Dir::new();
    let p = d.path();
    let control = jobs::queue_control_path(p);
    jobs::set_on_demand_budget(&control, 100_000).unwrap();
    let c = existing(p);
    c.execute_batch(
        "BEGIN IMMEDIATE; UPDATE github_accounts SET login='committed' WHERE id='acct'",
    )
    .unwrap();
    assert!(clear_after_revocation(p).is_err(), "持写锁期间不能清库");
    assert!(p.is_file());
    assert!(jobs::with_paid_control(&control, |_| Ok(())).is_err());
    c.execute_batch("COMMIT").unwrap();
    drop(c);
    assert_whole(p);
    assert_eq!(
        existing(p)
            .query_row(
                "SELECT login FROM github_accounts WHERE id='acct'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "committed"
    );
}

#[test]
fn rework_physical_044_wal_restart_preserves_post_backup_write() {
    let d = Dir::new();
    let path = d.path();
    let data = path.parent().unwrap();
    let backups = data.join("backups");
    let c = existing(path);
    assert_eq!(
        c.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "wal"
    );
    let saved = backup::create_backup(path, &backups, backup::BackupKind::Manual).unwrap();
    c.execute(
        "UPDATE github_accounts SET login='after-backup' WHERE id='acct'",
        [],
    )
    .unwrap();
    assert!(
        fs::metadata(path.with_file_name(format!("{SQLITE_DATABASE_FILE_NAME}-wal")))
            .unwrap()
            .len()
            > 32
    );
    backup::request_restore(data, &backups, &saved.file_name, 45).unwrap();
    let ctl = jobs::queue_control_path(path);
    jobs::set_on_demand_budget(&ctl, 50_000).unwrap();
    c.execute_batch("BEGIN; SELECT login FROM github_accounts")
        .unwrap();
    assert!(
        prepare_for_restore_restart(path).is_err(),
        "活动 WAL 读者必须阻挡交接"
    );
    assert_eq!(
        jobs::read_control(&ctl).on_demand_daily_budget_tokens,
        50_000
    );
    c.close().unwrap();

    let handoff =
        prepare_for_restore_restart(path).expect("收齐真实 WAL 后无需删除主库即可准备重启");
    drop(handoff);
    let login = |p: &Path| {
        existing(p)
            .query_row(
                "SELECT login FROM github_accounts WHERE id='acct'",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
    };
    assert_eq!(login(path), "after-backup");
    assert_eq!(jobs::read_control(&ctl).on_demand_daily_budget_tokens, 0);
    assert!(data.join(backup::PENDING_RESTORE_FILE).is_file());
    let report =
        backup::apply_pending_restore(data, &backups, || jobs::reset_spending_authorization(&ctl))
            .unwrap()
            .unwrap();
    assert!(report.ok);
    assert_eq!(
        login(&backups.join(report.pre_restore_file_name.unwrap())),
        "after-backup"
    );
    assert_eq!(login(path), "fox");
    assert_whole(path);
}

#[test]
fn rework_physical_unlink_rechecks_sidecars_at_the_last_boundary() {
    let d = Dir::new();
    let path = d.path();
    existing(path)
        .execute_batch("PRAGMA journal_mode=DELETE")
        .unwrap();
    let gate = LibrarySwitch::begin(path, false).unwrap();
    let db = backup::lock_existing_database(path).unwrap();
    let side = path.with_file_name(format!("{SQLITE_DATABASE_FILE_NAME}-wal"));
    fs::write(&side, b"unaccounted").unwrap();
    assert!(gate.unlink_locked(db).is_err(), "不能只凭先前的检查删主库");
    assert!(path.is_file());
    assert_eq!(fs::read(&side).unwrap(), b"unaccounted");
}

#[test]
fn clear_rejects_non_regular_sidecars_before_unlinking_the_main_file() {
    for suffix in ["-wal", "-shm", "-journal"] {
        let d = Dir::new();
        let path = d.path();
        let blocked = path.with_file_name(format!("{SQLITE_DATABASE_FILE_NAME}{suffix}"));
        let c = existing(path);
        c.execute_batch("PRAGMA journal_mode=DELETE;").unwrap();
        drop(c);
        fs::create_dir(&blocked).unwrap();
        let old = fs::read(path).unwrap();
        assert!(clear_after_revocation(path).is_err(), "{suffix}");
        assert_eq!(fs::read(path).unwrap(), old, "{suffix}");
        assert!(blocked.is_dir());
        fs::remove_dir(&blocked).unwrap();
        assert_whole(path);
    }
}

#[test]
fn waking_an_old_worker_after_clear_never_creates_an_empty_database() {
    let d = Dir::new();
    let path = d.path();
    std::thread::scope(|scope| {
        // 清库断言失败也要先释放发送端，让等待中的 worker 可以退出并显示原始失败。
        let (wake, go) = mpsc::sync_channel(0);
        let worker = scope.spawn(move || {
            go.recv().unwrap();
            jobs::claim_for_worker(path, &[])
        });
        clear_after_revocation(path).unwrap();
        assert!(!path.exists());
        wake.send(()).unwrap();
        assert!(worker.join().unwrap().is_err());
        assert!(!path.exists(), "空队列认领也不能 CREATE");
    });
}

#[test]
fn old_storage_cannot_disconnect_account_in_a_new_library_at_the_same_path() {
    let d = Dir::new();
    let path = d.path();
    let old = AppStorage::for_test(path.to_owned());
    clear_after_revocation(path).unwrap();
    crate::db::migrations::migrate_database(path).unwrap();
    existing(path).execute(
        "INSERT INTO github_accounts(id,login,token_ref,connection_status) VALUES ('101','new','fixture','connected')",[]).unwrap();
    assert!(old.mark_github_accounts_disconnected().is_err());
    assert_eq!(
        existing(path)
            .query_row(
                "SELECT connection_status FROM github_accounts WHERE id='101'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "connected"
    );
    assert_whole(path);
}

#[test]
fn abandoning_a_busy_clear_after_real_settlement_never_restores_the_old_grant() {
    let d = Dir::new();
    let _scope = d.use_in_this_thread();
    let p = d.path();
    let control = jobs::queue_control_path(p);
    jobs::set_on_demand_budget(&control, 100_000).unwrap();
    jobs::set_daily_budget(&control, 600_000).unwrap();
    let mut sends = 0;
    spend_guard::solve_rerank(|| {
        let permit = spend_guard::check_before_request("测").unwrap();
        spend_guard::before_send().unwrap();
        sends += 1;
        assert!(clear_after_revocation(p).is_err());
        assert!(p.is_file());
        spend_guard::record_after_request("fixture", "fixture", "测", "", Some((700, 300)))
            .unwrap();
        drop(permit);
    });
    let snap = spend_guard::ledger::snapshot(p).unwrap();
    assert_eq!(
        (
            snap.background_limit,
            snap.on_demand_limit,
            snap.on_demand_used
        ),
        (0, 0, 1000)
    );
    assert!(spend_guard::solve_rerank(|| spend_guard::check_before_request("测")).is_err());
    jobs::set_on_demand_budget(&control, 0).unwrap();
    jobs::set_on_demand_budget(&control, 30_000).unwrap();
    assert_eq!(
        spend_guard::ledger::snapshot(p).unwrap().on_demand_limit,
        30_000
    );
    assert_eq!(sends, 1);
    assert_whole(p);
}

#[test]
fn copied_request_id_does_not_accept_receipt_from_pre_restore_generation() {
    let d = Dir::new();
    let _scope = d.use_in_this_thread();
    let path = d.path();
    let data = path.parent().unwrap();
    let backups = data.join("backups");
    let control = jobs::queue_control_path(path);
    jobs::set_on_demand_budget(&control, 100_000).unwrap();
    let request_row = || {
        existing(path).query_row(
        "SELECT request_id,status,input_tokens,output_tokens,estimated FROM ai_spend_requests",
        [], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?,r.get::<_,bool>(4)?))).unwrap()
    };
    let mut sends = 0;
    spend_guard::solve_rerank(|| {
        let permit = spend_guard::check_before_request("测").unwrap();
        spend_guard::before_send().unwrap();
        sends += 1;
        let id = request_row().0;
        let saved = backup::create_backup(path, &backups, backup::BackupKind::Manual).unwrap();
        backup::request_restore(data, &backups, &saved.file_name, 45).unwrap();
        // 原库已持久登记未知，允许切换；故意留着旧物理请求的迟到回调。
        spend_guard::ledger::recover(path).unwrap();
        assert!(
            backup::apply_pending_restore(data, &backups, || jobs::reset_spending_authorization(
                &control
            ))
            .unwrap()
            .unwrap()
            .ok
        );
        spend_guard::ledger::recover(path).unwrap();
        let before = request_row();
        assert_eq!(before.0, id);
        assert!(spend_guard::record_after_request(
            "fixture",
            "fixture",
            "测",
            "",
            Some((700, 300))
        )
        .is_err());
        drop(permit);
        assert_eq!(request_row(), before);
    });
    assert_eq!(sends, 1);
    assert_whole(path);
    assert!(
        backup::apply_pending_restore(data, &backups, || panic!("不能重放"))
            .unwrap()
            .is_none()
    );
}
