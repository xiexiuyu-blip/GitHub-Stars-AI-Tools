use super::*;
use crate::{
    jobs,
    spend_guard::{self, testing::Dir},
    storage::{switching::clear_after_revocation, AppStorage, DatabaseGeneration, ProcessLibrary},
};
use rusqlite::Connection;

fn verify_refusal(d: &Dir, expected: &str) {
    let p = d.path();
    let controller = Coordinator::new();
    let settings = p.with_file_name("settings.json");
    fs::write(&settings, b"unchanged").unwrap();
    let mut effects = Vec::new();
    let result = controller.begin(|| clear_after_revocation(p));
    if let Ok(step) = result {
        controller.finish(p, step, |s| {
            effects.push(s);
            Ok(())
        });
    }
    let reason = result.unwrap_err();
    assert!(
        reason.contains(expected),
        "expected {expected}, got {reason}"
    );
    assert_eq!(controller.status(), Status::Ready);
    assert!(effects.is_empty());
    assert!(p.is_file());
    assert!(!p.with_file_name(FILE).is_file());
    assert_eq!(fs::read(&settings).unwrap(), b"unchanged");
}

#[test]
fn pending_restore_refuses_before_any_cleanup_and_retains_grants() {
    let d = Dir::new();
    let p = d.path();
    let root = p.parent().unwrap();
    let dest = root.join("backups");
    let saved = backup::create_backup(p, &dest, backup::BackupKind::Manual).unwrap();
    backup::request_restore(root, &dest, &saved.file_name, 46).unwrap();
    let pending = root.join(backup::PENDING_RESTORE_FILE);
    let record = fs::read(&pending).unwrap();
    d.control(r#"{"onDemandDailyBudgetTokens":20000}"#);
    verify_refusal(&d, "待完成的恢复");
    assert_eq!(fs::read(pending).unwrap(), record);
    assert_eq!(
        jobs::read_control(&jobs::queue_control_path(p)).on_demand_daily_budget_tokens,
        20000
    );
}

#[test]
fn aged_unknown_remains_reserved_after_two_launches_and_clear_refusal() {
    let d = Dir::new();
    let _scope = d.use_in_this_thread();
    d.control(r#"{"onDemandDailyBudgetTokens":20000}"#);
    d.fill_background_usage_row(310);
    let permit = spend_guard::solve_rerank(|| spend_guard::check_before_request("test")).unwrap();
    spend_guard::before_send().unwrap();
    spend_guard::account_slow_failure(4096);
    drop(permit);
    let p = d.path();
    let c = Connection::open(p).unwrap();
    c.execute_batch("BEGIN; UPDATE ai_spend_requests SET reserved_at='2025-01-01',sent_at='2025-01-01',settled_at='2025-01-02'; COMMIT;").unwrap();
    drop(c);
    for _ in 0..2 {
        spend_guard::ledger::recover(p).unwrap();
    }
    let snap = spend_guard::ledger::snapshot(p).unwrap();
    assert_eq!(
        (snap.on_demand_pending, snap.rerank_remaining, snap.total24h),
        (10000, 0, 310)
    );
    assert!(spend_guard::solve_rerank(|| spend_guard::check_before_request("test")).is_err());
    // 只有日期的旧行无法证明原请求时刻。清空和手动结转必须同时拒绝。
    assert!(spend_guard::review::review(p, None, false).is_err());
    verify_refusal(&d, "待核对用量");
    let snap = spend_guard::ledger::snapshot(p).unwrap();
    assert_eq!(
        (snap.on_demand_pending, snap.on_demand_limit, snap.total24h),
        (10000, 0, 310)
    );
    assert!(snap.pause_all_paid_ai);
}

#[test]
fn pending_settlement_and_reviewable_estimates_explain_different_clear_refusals() {
    let d = Dir::new();
    let _scope = d.use_in_this_thread();
    d.control(r#"{"onDemandDailyBudgetTokens":20000}"#);
    let permit = spend_guard::solve_rerank(|| spend_guard::check_before_request("test")).unwrap();
    spend_guard::before_send().unwrap();
    spend_guard::account_slow_failure(4096);
    drop(permit);
    let p = d.path();
    spend_guard::review::review(p, None, false).unwrap();
    verify_refusal(&d, "资料库有待核对用量");
    let c = Connection::open(p).unwrap();
    c.execute_batch(
        "BEGIN; INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
        VALUES('due','acct','summarize','pending','spend-due:v1:j','{}'); COMMIT;",
    )
    .unwrap();
    drop(c);
    assert!(spend_guard::review::review(p, None, false).is_err());
    verify_refusal(&d, "等待落账");
    assert_eq!(
        spend_guard::ledger::snapshot(p).unwrap().on_demand_pending,
        10000
    );
}

#[test]
fn active_writer_reservation_and_failed_revocation_preserve_history() {
    for reason in ["任务在使用", "无法独占", "正在结算", "授权状态", "清空进度"]
    {
        let d = Dir::new();
        let p = d.path();
        d.fill_background_usage_row(310);
        let control = jobs::queue_control_path(p);
        let mut active = None;
        let mut writer = None;
        match reason {
            "任务在使用" => active=Some(DatabaseGeneration::capture(p).unwrap().enter().unwrap()),
            "无法独占" => {
                let c=Connection::open(p).unwrap();
                c.execute_batch("BEGIN IMMEDIATE").unwrap();
                writer=Some(c);
            }
            "正在结算" => Connection::open(p).unwrap().execute_batch("BEGIN; INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,reserved_at) VALUES('flight','search','reserved',10000,CURRENT_TIMESTAMP); COMMIT;").unwrap(),
            "授权状态" => fs::create_dir(&control).unwrap(),
            _ => fs::create_dir(p.with_file_name(FILE)).unwrap(),
        }
        verify_refusal(&d, reason);
        drop(writer);
        drop(active);
        let c = Connection::open(p).unwrap();
        assert_eq!(
            c.query_row("SELECT sum(input_tokens) FROM ai_jobs", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            310
        );
        assert_eq!(
            c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
        assert!(!c
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap());
        assert!(jobs::with_paid_control(&control, |v| Ok(v.pause_all_paid_ai)).unwrap_or(true));
    }
}

#[test]
fn each_failed_slot_retries_only_the_remainder_without_a_second_unlink() {
    for (index, &(failed, _)) in STEPS[..STEPS.len() - 1].iter().enumerate() {
        let d = Dir::new();
        let p = d.path();
        let flow = Coordinator::new();
        let mut calls = vec![];
        let first = flow.begin(|| clear_after_revocation(p)).unwrap();
        assert_eq!(flow.status(), Status::Running);
        assert!(flow.begin(|| panic!("重复点击不能清库")).is_err());
        flow.finish(p, first, |s| {
            assert!(!p.exists());
            assert!(flow
                .with_credentials::<()>(|| panic!("不允许写回旧密钥"))
                .is_err());
            if s == failed {
                return Err("模拟失败".into());
            }
            calls.push(s);
            Ok(())
        });
        assert_eq!(
            flow.status(),
            Status::Pending {
                completed: STEPS[..index].iter().map(|s| s.1).collect(),
                remaining: STEPS[index..].iter().map(|s| s.1).collect(),
            }
        );
        assert_eq!(
            backup::read_json::<Step>(&p.with_file_name(FILE)).unwrap(),
            failed
        );
        let retry = flow.begin(|| panic!("重试不能清库")).unwrap();
        assert_eq!(retry, failed);
        flow.finish(p, retry, |s| {
            calls.push(s);
            Ok(())
        });
        assert_eq!(
            calls,
            [OpenAi, Compatible, Anthropic, Embedding, Settings, Github]
        );
        assert_eq!(flow.status(), Status::Complete);
        assert!(!p.with_file_name(FILE).exists());
        fs::write(p, b"new").unwrap();
        assert!(flow.begin(|| panic!("旧回执不能清新库")).is_err());
        assert_eq!(fs::read(p).unwrap(), b"new");
    }
}

#[test]
fn interruption_never_replays_unlink_or_touches_a_replacement() {
    let d = Dir::new();
    let p = d.path();
    arm(p).unwrap();
    let flow = Coordinator::new();
    assert!(!flow.resume(p).unwrap());
    assert!(p.exists());
    assert!(!p.with_file_name(FILE).exists());
    let step = flow.begin(|| clear_after_revocation(p)).unwrap();
    fs::write(p, b"new").unwrap();
    flow.finish(p, step, |_| panic!("不能清理新库凭据"));
    assert_eq!(fs::read(p).unwrap(), b"new");
    assert!(matches!(flow.status(), Status::Pending { .. }));
    let d = Dir::new();
    let p = d.path();
    fs::remove_file(p).unwrap();
    save(p, Settings).unwrap();
    let cold = Coordinator::new();
    assert!(cold.resume(p).unwrap());
    assert!(DatabaseGeneration::capture(p).is_err());
    let next = cold.begin(|| panic!("退出中断不能重放数据库操作")).unwrap();
    let mut resumed = vec![];
    cold.finish(p, next, |s| {
        resumed.push(s);
        Ok(())
    });
    assert_eq!(resumed, [Settings, Github]);
    assert_eq!(cold.status(), Status::Complete);
}

#[test]
fn retired_owner_cannot_bootstrap_or_accept_a_late_action() {
    let d = Dir::new();
    let p = d.path();
    let owner = ProcessLibrary::claim(p).unwrap();
    AppStorage::bootstrap(&owner).unwrap();
    let old = AppStorage::from_owner(&owner).unwrap().into_idle_handle();
    let flow = Coordinator::new();
    flow.with_credentials(|| {
        assert!(flow.begin(|| panic!("有凭据正在保存")).is_err());
        Ok(())
    })
    .unwrap();
    let step = flow.begin(|| clear_after_revocation(p)).unwrap();
    flow.finish(p, step, |_| Ok(()));
    assert!(AppStorage::from_owner(&owner).is_err());
    assert!(AppStorage::bootstrap(&owner).is_err());
    assert!(old.mark_github_accounts_disconnected().is_err());
    assert!(jobs::claim_for_worker(p, &[]).is_err());
    assert!(!p.exists());
}

#[test]
fn after_clear_checks_a_new_claim_and_restore_cannot_enter_before_unlink() {
    let d = Dir::new();
    let path = d.path();
    let root = path.parent().unwrap();
    let backups = root.join("backups");
    let saved = backup::create_backup(path, &backups, backup::BackupKind::Manual).unwrap();
    let generation = DatabaseGeneration::capture(path).unwrap();
    let flow = Coordinator::new();
    let mut hits = 0;
    let first = flow
        .begin(|| {
            crate::storage::switching::clear_with_record(path, |p| {
                assert!(p.is_file());
                assert!(generation.enter().is_err());
                std::thread::scope(|scope| {
                    let claim = scope.spawn(|| jobs::claim_for_worker(path, &[]));
                    let schedule = scope
                        .spawn(|| backup::request_restore(root, &backups, &saved.file_name, 46));
                    assert!(claim.join().unwrap().is_err());
                    assert!(schedule.join().unwrap().unwrap_err().contains("锁定目录"));
                });
                assert!(!root.join(backup::PENDING_RESTORE_FILE).exists());
                hits += 1;
                arm(p)
            })
        })
        .unwrap();
    assert_eq!(hits, 1);
    assert_eq!(first, OpenAi);
    assert!(!path.exists());
}
