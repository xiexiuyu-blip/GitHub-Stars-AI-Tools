use super::*;
use crate::{backup, jobs, spend_guard::testing::Dir};
use serde_json::Value;

fn planned(d: &Dir) -> (PathBuf, PathBuf, Vec<u8>) {
    let data = d.path().parent().unwrap();
    let backups = data.join("backups");
    let b = backup::create_backup(d.path(), &backups, backup::BackupKind::Manual).unwrap();
    backup::request_restore(data, &backups, &b.file_name, 46).unwrap();
    let marker = data.join(backup::PENDING_RESTORE_FILE);
    let raw = fs::read(&marker).unwrap();
    (backups, marker, raw)
}

#[test]
fn rework_completed_request_cannot_be_replayed_by_putting_back_its_requested_marker() {
    let d = Dir::new();
    let data = d.path().parent().unwrap();
    let (backups, marker, raw) = planned(&d);
    let ctl = jobs::queue_control_path(d.path());
    assert!(
        backup::apply_pending_restore(data, &backups, || jobs::reset_spending_authorization(&ctl))
            .unwrap()
            .unwrap()
            .ok
    );
    Connection::open(d.path())
        .unwrap()
        .execute(
            "UPDATE github_accounts SET login='after-restore' WHERE id='acct'",
            [],
        )
        .unwrap();
    jobs::set_daily_budget(&ctl, 100_000).unwrap();
    fs::write(&marker, &raw).unwrap();
    assert!(
        backup::apply_pending_restore(data, &backups, || panic!("旧标记不得撤销原授权")).is_err()
    );
    assert_eq!(jobs::read_control(&ctl).daily_budget_tokens, 100_000);
    assert_eq!(
        backup::list_backups(&backups)
            .iter()
            .filter(|i| i.kind == backup::BackupKind::PreRestore)
            .count(),
        1
    );
    assert_eq!(
        Connection::open(d.path())
            .unwrap()
            .query_row(
                "SELECT login FROM github_accounts WHERE id='acct'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "after-restore"
    );
}

#[test]
fn rework_reporting_cannot_claim_success_without_an_installation_receipt() {
    let d = Dir::new();
    let data = d.path().parent().unwrap();
    let (backups, marker, raw) = planned(&d);
    let mut p: Value = serde_json::from_slice(&raw).unwrap();
    p["phase"] = "reporting".into();
    for id in [
        None,
        Some("not-an-install-id"),
        Some("0123456789abcdef0123456789abcdef"),
    ] {
        p["installId"] = id.into();
        fs::write(&marker, serde_json::to_vec(&p).unwrap()).unwrap();
        assert!(
            backup::apply_pending_restore(data, &backups, || panic!("伪成功阶段不应撤权")).is_err()
        );
        assert!(marker.is_file());
        assert!(!data.join("restore-result.json").exists());
    }
}

#[test]
fn rework_reporting_rechecks_the_installed_database_and_its_foreign_keys_before_success() {
    let d = Dir::new();
    let data = d.path().parent().unwrap();
    let (backups, marker, _) = planned(&d);
    let result = data.join("restore-result.json");
    fs::create_dir(&result).unwrap();
    let ctl = jobs::queue_control_path(d.path());
    assert!(
        backup::apply_pending_restore(data, &backups, || jobs::reset_spending_authorization(&ctl))
            .is_err()
    );
    let pending: Value = serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    assert_eq!(pending["phase"], "reporting");
    assert!(pending["installId"].as_str().is_some());
    fs::remove_dir(&result).unwrap();
    let c = Connection::open(d.path()).unwrap();
    c.execute_batch(
        "PRAGMA foreign_keys=OFF;
        CREATE TABLE fixture_child(parent TEXT REFERENCES github_accounts(id));
        INSERT INTO fixture_child VALUES('missing-foreign-key');",
    )
    .unwrap();
    drop(c);
    assert!(
        backup::apply_pending_restore(data, &backups, || panic!("报告重试不能重置授权")).is_err()
    );
    assert!(!result.exists());
    assert!(marker.is_file());
    Connection::open(d.path())
        .unwrap()
        .execute("DELETE FROM fixture_child", [])
        .unwrap();
    assert!(
        backup::apply_pending_restore(data, &backups, || panic!("不能再次切换"))
            .unwrap()
            .unwrap()
            .ok
    );
    assert!(!marker.exists());
}

fn legacy_marker(request: &[u8], phase: &str) -> Value {
    let mut p: Value = serde_json::from_slice(request).unwrap();
    let hash = p.as_object_mut().unwrap().remove("sourceHash").unwrap();
    assert_eq!(hash.as_str().unwrap().len(), 64);
    p["replacementHash"] = hash;
    p["phase"] = phase.into();
    p
}

fn login(d: &Dir) -> String {
    Connection::open(d.path())
        .unwrap()
        .query_row(
            "SELECT login FROM github_accounts WHERE id='acct'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn rework_legacy_reporting_does_not_certify_a_different_live_image() {
    let d = Dir::new();
    let data = d.path().parent().unwrap();
    let (backups, marker, raw) = planned(&d);
    // 真备份的 64 位 SHA-256，但实际主库尚未换成它。
    let p = legacy_marker(&raw, "reporting");
    let pending = serde_json::to_vec(&p).unwrap();
    Connection::open(d.path())
        .unwrap()
        .execute(
            "UPDATE github_accounts SET login='still-live' WHERE id='acct'",
            [],
        )
        .unwrap();
    fs::write(&marker, &pending).unwrap();
    assert!(backup::apply_pending_restore(data, &backups, || panic!("不能撤权")).is_err());
    assert_eq!(fs::read(&marker).unwrap(), pending);
    assert!(!data.join("restore-result.json").exists());
    assert_eq!(login(&d), "still-live");
}

#[test]
fn rework_reporting_does_not_replace_a_failed_stale_or_unbound_receipt() {
    let d = Dir::new();
    let data = d.path().parent().unwrap();
    let (backups, marker, raw) = planned(&d);
    let mut p = legacy_marker(&raw, "reporting");
    p["installId"] = "0123456789abcdef0123456789abcdef".into(); // 实际库没有此视图
    p["preRestoreFileName"] = "pre-restore-20261003-120000.sqlite3".into();
    let pending = serde_json::to_vec(&p).unwrap();
    fs::write(&marker, &pending).unwrap();
    let result = data.join("restore-result.json");
    let template = serde_json::json!({
        "requestedAt": p["requestedAt"], "fileName": p["fileName"], "ok": true,
        "backupCreatedAt": p["backupCreatedAt"], "preRestoreFileName": p["preRestoreFileName"],
        "error": null
    });
    for case in [
        "failed",
        "old-format",
        "different-request",
        "different-file",
        "different-snapshot",
    ] {
        let mut receipt = template.clone();
        match case {
            "failed" => {
                receipt["ok"] = false.into();
                receipt["error"] = "备份不可用".into();
            }
            "old-format" => {
                receipt.as_object_mut().unwrap().remove("requestedAt");
            }
            "different-request" => receipt["requestedAt"] = "2020-01-01T00:00:00Z".into(),
            "different-file" => receipt["fileName"] = "another.sqlite3".into(),
            _ => receipt["preRestoreFileName"] = Value::Null,
        }
        let previous = serde_json::to_vec(&receipt).unwrap();
        fs::write(&result, &previous).unwrap();
        assert!(
            backup::apply_pending_restore(data, &backups, || panic!("不能撤权")).is_err(),
            "{case}"
        );
        assert_eq!(fs::read(&marker).unwrap(), pending, "{case}");
        assert_eq!(fs::read(&result).unwrap(), previous, "{case}");
    }
}

#[test]
fn rework_legacy_rename_can_finish_after_reset_changed_the_verified_image() {
    retry_verified_legacy("resetPending");
}

#[test]
fn rework_verified_legacy_reporting_survives_publication_failure_and_later_writes() {
    retry_verified_legacy("reporting");
}

fn retry_verified_legacy(phase: &str) {
    let d = Dir::new();
    let needs_reset = phase == "resetPending";
    d.fill_background_usage_row(7);
    if needs_reset {
        Connection::open(d.path())
            .unwrap()
            .execute("UPDATE ai_jobs SET spend_authorized_until='2099-01-01'", [])
            .unwrap();
    }
    let data = d.path().parent().unwrap();
    let (backups, marker, raw) = planned(&d);
    let p = legacy_marker(&raw, phase);
    // 旧版原子改名已完成；新主库与当时登记的 replacementHash 完全一致。
    let source = backups.join(p["fileName"].as_str().unwrap());
    fs::copy(&source, d.path()).unwrap();
    fs::remove_file(source).unwrap();
    fs::write(&marker, serde_json::to_vec(&p).unwrap()).unwrap();
    let result = data.join("restore-result.json");
    fs::create_dir(&result).unwrap();
    let mut resets = 0;
    assert!(backup::apply_pending_restore(data, &backups, || {
        resets += 1;
        Ok(())
    })
    .is_err());
    assert_eq!(resets, usize::from(needs_reset));
    let reporting: Value = serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    assert_eq!(reporting["phase"], "reporting");
    let c = Connection::open(d.path()).unwrap();
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM ai_jobs WHERE spend_authorized_until IS NOT NULL",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    c.execute(
        "UPDATE github_accounts SET login='after-reset' WHERE id='acct'",
        [],
    )
    .unwrap();
    drop(c);
    fs::remove_dir(&result).unwrap();
    assert!(
        backup::apply_pending_restore(data, &backups, || panic!("不得重复撤权"))
            .unwrap()
            .unwrap()
            .ok
    );
    assert_eq!(login(&d), "after-reset");
    assert!(!marker.exists());
}

#[test]
fn rework_published_receipt_still_requires_an_intact_live_database() {
    let d = Dir::new();
    let data = d.path().parent().unwrap();
    let (backups, marker, _) = planned(&d);
    let result = data.join("restore-result.json");
    fs::create_dir(&result).unwrap();
    assert!(backup::apply_pending_restore(data, &backups, || Ok(())).is_err());
    let reporting = fs::read(&marker).unwrap();
    fs::remove_dir(&result).unwrap();
    let report = backup::apply_pending_restore(data, &backups, || panic!("报告重试不能撤权"))
        .unwrap()
        .unwrap();
    assert!(report.ok);
    let published = fs::read(&result).unwrap();
    // 成功报告已写且安装视图已删，但待办删除未落盘。保留安装后的正常写入。
    fs::write(&marker, &reporting).unwrap();
    fs::remove_file(backups.join(&report.file_name)).unwrap();
    let c = Connection::open(d.path()).unwrap();
    c.execute_batch(
        "CREATE TABLE fixture_page(v TEXT); INSERT INTO fixture_page VALUES ('local');
        UPDATE github_accounts SET login='after-publication' WHERE id='acct'",
    )
    .unwrap();
    let page: usize = c
        .query_row(
            "SELECT rootpage FROM sqlite_schema WHERE name='fixture_page'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let size: usize = c.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap();
    c.close().unwrap();
    let intact = fs::read(d.path()).unwrap();
    let mut corrupt = intact.clone();
    assert!(page > 1);
    corrupt[(page - 1) * size] = 0; // 只破坏该合成表的 b-tree 页，不动主库头或安装元数据
    fs::write(d.path(), corrupt).unwrap();
    let error = backup::apply_pending_restore(data, &backups, || panic!("不能撤权")).unwrap_err();
    assert!(error.contains("完整性"), "{error}");
    assert_eq!(fs::read(&marker).unwrap(), reporting);
    assert_eq!(fs::read(&result).unwrap(), published);

    fs::write(d.path(), intact).unwrap();
    assert!(
        backup::apply_pending_restore(data, &backups, || panic!("不能重装"))
            .unwrap()
            .unwrap()
            .ok
    );
    assert!(!marker.exists());
    assert_eq!(login(&d), "after-publication");
    assert!(
        backup::apply_pending_restore(data, &backups, || panic!("不能重放"))
            .unwrap()
            .is_none()
    );
}
