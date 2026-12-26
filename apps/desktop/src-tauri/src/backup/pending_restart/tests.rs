use super::*;
use crate::test_scratch::Scratch;
use std::cell::Cell;

fn fixture() -> (Scratch, String) {
    let dir = Scratch::directory();
    let live = dir.join(DATABASE_FILE_NAME);
    let conn = Connection::open(&live).unwrap();
    conn.execute_batch(
        "CREATE TABLE schema_migrations(version TEXT, name TEXT);
        INSERT INTO schema_migrations VALUES('029','public_views'); CREATE TABLE marker(v TEXT);
        INSERT INTO marker VALUES('backup');",
    )
    .unwrap();
    drop(conn);
    let backup = create_backup(&live, &dir.join("backups"), BackupKind::Manual).unwrap();
    (dir, backup.file_name)
}

#[test]
fn r4_invalid_requested_is_read_only_for_status_button_and_cold_start() {
    let (dir, name) = fixture();
    let backups = dir.join("backups");
    let marker = dir.join(PENDING_RESTORE_FILE);
    let live = dir.join(DATABASE_FILE_NAME);
    request_restore(&dir, &backups, &name, 46).unwrap();
    Connection::open(&live)
        .unwrap()
        .execute("UPDATE marker SET v='later'", [])
        .unwrap();
    let original: serde_json::Value = read_json(&marker).unwrap();
    let before = file_hash(&live).unwrap();
    let result = dir.join(RESTORE_RESULT_FILE);
    write_json(
        &result,
        &serde_json::json!({"requestedAt":"2025-01-01T00:00:00Z",
        "fileName":name,"ok":true}),
    )
    .unwrap();
    let prior = fs::read(&result).unwrap();

    for (key, value) in [
        ("reportError", "旧错误"),
        ("installId", "旧安装"),
        ("replacementHash", "旧摘要"),
        ("backupCreatedAt", "2026-01-01T00:00:00Z"),
        ("preRestoreFileName", "earlier.sqlite3"),
        ("requestedAt", "不是时间"),
        ("requestedAt", "2026-01-01T00:00:00.xZ"),
        ("fileName", ""),
    ] {
        let mut p = original.clone();
        p[key] = value.into();
        write_json(&marker, &p).unwrap();
        let raw = fs::read(&marker).unwrap();
        assert_eq!(status(&dir).0, RestoreState::Unknown, "{key}");
        let calls = Cell::new(0);
        let call = || {
            calls.set(calls.get() + 1);
            Ok(())
        };
        assert!(
            RestartGate::default()
                .request("main", &dir, call, call)
                .is_err(),
            "{key}"
        );
        assert!(
            apply_pending_restore(&dir, &backups, call).is_err(),
            "{key}"
        );
        assert_eq!(calls.get(), 0, "{key}");
        assert_eq!(file_hash(&live).unwrap(), before);
        assert_eq!(fs::read(&marker).unwrap(), raw);
        assert_eq!(fs::read(&result).unwrap(), prior);
        assert_eq!(list_backups(&backups).len(), 1);
    }
}

#[test]
fn r4_finished_operation_blocks_prepared_replay_but_not_a_different_request() {
    for (ok, same_time, same_file) in [
        (true, true, true),
        (false, true, true),
        (true, false, true),
        (true, true, false),
    ] {
        let (dir, name) = fixture();
        let backups = dir.join("backups");
        let marker = dir.join(PENDING_RESTORE_FILE);
        request_restore(&dir, &backups, &name, 46).unwrap();
        let mut p: PendingRestore = read_json(&marker).unwrap();
        p.phase = RestorePhase::Prepared;
        p.source_hash = None;
        write_json(&marker, &p).unwrap();
        let report = dir.join(RESTORE_RESULT_FILE);
        write_json(
            &report,
            &serde_json::json!({
                "requestedAt": if same_time { &p.requested_at } else { "2025-01-01T00:00:00Z" },
                "fileName": if same_file { &name } else { "other.sqlite3" }, "ok":ok
            }),
        )
        .unwrap();
        let previous = fs::read(&report).unwrap();
        let count = Cell::new(0);
        let applied = apply_pending_restore(&dir, &backups, || {
            count.set(count.get() + 1);
            Ok(())
        });
        if same_time && same_file {
            assert!(applied.is_err());
            assert_eq!(count.get(), 0);
            assert!(marker.is_file());
            assert_eq!(fs::read(&report).unwrap(), previous);
            assert_eq!(list_backups(&backups).len(), 1);
        } else {
            assert!(applied.unwrap().unwrap().ok);
            assert_eq!(count.get(), 1);
            assert!(!marker.exists());
        }
    }
}

#[test]
fn restart_validates_before_revocation_and_hands_lock_to_next_process() {
    let (dir, name) = fixture();
    let gate = RestartGate::default();
    let revoked = Cell::new(0);
    let restarts = Cell::new(0);
    let restart = |label: &str| {
        gate.request(
            label,
            &dir,
            || {
                revoked.set(revoked.get() + 1);
                Ok(())
            },
            || {
                let _lock = restore::lock(&dir)?;
                restarts.set(restarts.get() + 1);
                Ok(())
            },
        )
    };
    assert_eq!(restart("main"), Err(NO_PENDING.to_owned()));
    request_restore(&dir, &dir.join("backups"), &name, 46).unwrap();
    assert!(restart("secondary").is_err());
    let lock = restore::lock(&dir).unwrap();
    assert!(restart("main").is_err());
    drop(lock);
    assert_eq!((revoked.get(), restarts.get()), (0, 0));
    assert!(gate
        .request("main", &dir, || Err("撤权失败".into()), || panic!())
        .is_err());
    assert!(!gate.0.load(Ordering::Acquire));
    assert!(gate
        .request("main", &dir, || Ok(()), || Err("提交失败".into()))
        .is_err());
    restart("main").unwrap();
    assert!(restart("main").is_err());
    assert_eq!((revoked.get(), restarts.get()), (1, 1));
}

#[test]
fn invalid_or_completed_operation_cannot_restart_or_claim_stale_success() {
    let (dir, name) = fixture();
    let backups = dir.join("backups");
    let marker = dir.join(PENDING_RESTORE_FILE);
    request_restore(&dir, &backups, &name, 46).unwrap();
    let original = fs::read(&marker).unwrap();
    let state = || backup_status(&dir, &backups, time::OffsetDateTime::now_utc()).restore_state;
    assert_eq!(state(), RestoreState::Pending);
    let blocked = || {
        RestartGate::default()
            .request("main", &dir, || panic!(), || panic!())
            .is_err()
    };
    fs::write(&marker, b"broken").unwrap();
    assert!(blocked());
    assert_eq!(state(), RestoreState::Unknown);
    fs::write(&marker, &original).unwrap();
    let mut p: PendingRestore = read_json(&marker).unwrap();
    p.phase = RestorePhase::Reporting;
    write_json(&marker, &p).unwrap();
    assert!(blocked());
    fs::write(&marker, &original).unwrap();
    let report = apply_pending_restore(&dir, &backups, || Ok(()))
        .unwrap()
        .unwrap();
    assert!(report.ok);
    assert_eq!(state(), RestoreState::None);
    let status = backup_status(&dir, &backups, time::OffsetDateTime::now_utc());
    assert_eq!(
        status.for_launch(Some(&report)).restore_state,
        RestoreState::Completed
    );
    fs::write(&marker, original).unwrap();
    assert!(blocked());
    fs::remove_file(&marker).unwrap();
    request_restore(&dir, &backups, &name, 46).unwrap();
    assert_eq!(state(), RestoreState::Pending);
    let db = Connection::open(backups.join(&name)).unwrap();
    db.execute("UPDATE marker SET v='other valid image'", [])
        .unwrap();
    drop(db);
    assert!(blocked());
    fs::remove_file(backups.join(name)).unwrap();
    assert!(blocked());
    assert_eq!(state(), RestoreState::Unknown);
}
