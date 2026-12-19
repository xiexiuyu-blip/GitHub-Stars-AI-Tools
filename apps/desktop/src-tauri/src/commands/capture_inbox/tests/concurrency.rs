//! CAP-01.3、CAP-01.5 和 SYNC-02.4。本机 HTTP 收据和临时文件库分别核对。
use super::*;
use std::{sync::Barrier, thread};

mod http;
mod identity;
use http::{Local, BY_ID, BY_NAME};

#[test]
fn restart_reconcile_twice_never_puts_even_if_cancelled() {
    for (table, fault) in [
        ("repositories", "INSERT ON repositories"),
        ("ai_jobs", "INSERT ON ai_jobs"),
        (
            "confirmation",
            "UPDATE OF state ON capture_star_imports WHEN new.state='starred_pending_sync'",
        ),
    ] {
        for cancelled in [false, true] {
            let db = TestDb::new();
            let item = db.capture(CANONICAL_URL);
            let remote = Local::new();
            db.connection().execute_batch(&format!("CREATE TRIGGER reject BEFORE {fault} BEGIN SELECT RAISE(ABORT,'空间不足'); END;")).unwrap();
            assert_eq!(
                db.run(&item, &remote).status,
                ImportStatus::StarredPendingSync
            );
            assert_eq!(remote.state.writes.load(SeqCst), 1);
            db.connection()
                .execute_batch("DROP TRIGGER reject")
                .unwrap();
            remote.state.starred.store(!cancelled, SeqCst);
            migrations::migrate_database(&db.path).unwrap();
            let before = remote.state.calls.load(SeqCst);
            remote.reply_once("GET /star", 503, "");
            let failed = reconcile(Action::Reconcile, &db.path, "acct", &item, &remote, |_| {
                Ok(())
            })
            .unwrap();
            assert!(failed.error.is_some());
            assert_eq!(remote.state.writes.load(SeqCst), 1);
            if table == "confirmation" {
                assert_eq!(
                    db.query::<String>("SELECT state FROM capture_star_imports"),
                    "pending"
                );
            }
            for _ in 0..2 {
                migrations::migrate_database(&db.path).unwrap();
                let result = reconcile(Action::Reconcile, &db.path, "acct", &item, &remote, |_| {
                    Ok(())
                })
                .unwrap();
                assert_eq!(
                    result.status,
                    if cancelled {
                        ImportStatus::Unstarred
                    } else {
                        ImportStatus::Imported
                    }
                );
                assert_eq!(result.github_starred, !cancelled);
                assert_eq!(remote.state.writes.load(SeqCst), 1);
                assert_eq!(
                    db.query::<i64>("SELECT count(*) FROM repositories"),
                    i64::from(!cancelled || table == "ai_jobs")
                );
                assert_eq!(
                    db.query::<i64>("SELECT count(*) FROM ai_jobs"),
                    i64::from(!cancelled)
                );
            }
            let reads = remote.received_since(before);
            assert!(reads.iter().all(|r| r.0 == BY_ID || r.0 == "GET /star"));
            assert_eq!(
                reads
                    .iter()
                    .filter(|r| r.0 == "GET /star")
                    .map(|r| r.1)
                    .collect::<Vec<_>>(),
                [
                    503,
                    if cancelled { 404 } else { 204 },
                    if cancelled { 404 } else { 204 }
                ]
            );
            eprintln!("restart table={table} cancelled={cancelled} http={reads:?} extra_PUT=0");
            if cancelled {
                assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
                assert_eq!(remote.state.writes.load(SeqCst), 2);
            }
        }
    }
}

fn full(db: &TestDb, remote: &Local, pause: impl Fn()) -> Result<(), String> {
    let lock = github::star_reconciliation_lock(&db.path, "acct")?;
    let _guard = lock.lock().unwrap();
    let rows = crate::collect_authoritative_star_pages(1, |page| {
        let rows = remote.page(page)?;
        if page == 1 {
            pause();
        }
        Ok(rows)
    })?;
    crate::repository_snapshot::commit_snapshot(
        &AppStorage::for_test(db.path.clone()),
        "acct",
        &rows,
    )?;
    Ok(())
}

#[test]
fn slow_pages_and_single_star_use_one_account_lock_both_orders() {
    for first_full in [true, false] {
        let db = TestDb::new();
        let item = db.capture(CANONICAL_URL);
        let remote = Local::new();
        let entered = Barrier::new(2);
        let resume = Barrier::new(2);
        let pause = || {
            entered.wait();
            resume.wait();
        };
        let start = Barrier::new(2);
        thread::scope(|scope| {
            scope.spawn(|| {
                if first_full {
                    full(&db, &remote, pause).unwrap()
                } else {
                    let result = import_inbox_repository(&db.path, "acct", &item, &remote, |_| {
                        pause();
                        Ok(())
                    })
                    .unwrap();
                    assert_eq!(result.status, ImportStatus::Imported);
                }
            });
            entered.wait();
            let lock = github::star_reconciliation_lock(&db.path, "acct").unwrap();
            let held = lock.try_lock().is_err();
            let count = remote.state.calls.load(SeqCst);
            scope.spawn(|| {
                start.wait();
                if first_full {
                    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported)
                } else {
                    full(&db, &remote, || {}).unwrap()
                }
            });
            start.wait();
            let before_resume = remote.state.calls.load(SeqCst);
            resume.wait();
            assert!(held);
            assert_eq!(before_resume, count);
        });
        let received = remote.received_since(0);
        let first_page = received
            .iter()
            .position(|r| r.0 == "GET /stars?page=1")
            .unwrap();
        let successful_put = received
            .iter()
            .position(|r| r == &("PUT /star".into(), 204))
            .unwrap();
        assert_eq!(first_page < successful_put, first_full);
        assert_eq!(db.query::<String>("SELECT group_concat(id,',') FROM (SELECT id FROM repositories WHERE account_id='acct' AND sync_status='active' AND github_starred=1 ORDER BY id)"), "acct:42,acct:9");
        eprintln!("full_first={first_full} http={received:?} active=[acct:42,acct:9]");
        for _ in 0..2 {
            assert_eq!(db.query::<i64>("SELECT count(*) FROM repositories WHERE sync_status='active' AND github_starred=1"),2);
            assert_eq!(
                db.query::<i64>("SELECT count(*) FROM ai_jobs WHERE target_id='acct:42'"),
                1
            );
            assert_eq!(remote.state.writes.load(SeqCst), 1);
            full(&db, &remote, || {}).unwrap();
        }
    }
}

#[test]
fn full_sync_then_reconcile_unbound_item() {
    let mut outcomes = Vec::new();
    for cancelled in [false, true] {
        let db = TestDb::new();
        let item = db.capture(CANONICAL_URL);
        let remote = Local::new();
        remote.state.starred.store(true, SeqCst);
        full(&db, &remote, || {}).unwrap();
        let page = inbox_view::list_inbox(&db.path, Some("pending"), None, None).unwrap();
        assert_eq!(page.items[0].id, item);
        assert_eq!(page.items[0].repository_id.as_deref(), Some(REPO_ID));
        assert!(page.items[0].github_starred);
        assert_eq!(page.items[0].candidate_github_id.as_deref(), Some("42"));
        assert_eq!(page.items[0].bound_full_name, None);
        // 列表同名提示和数据库持久绑定是两件事，不依赖命令内部的目标加载器。
        let binding: (Option<String>, Option<String>) = db.connection().query_row(
            "SELECT repository_id,star_github_repository_id FROM inbox_items WHERE account_id='acct' AND id=?1",
            [&item], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(binding, (None, None));

        remote.state.starred.store(!cancelled, SeqCst);
        let before = remote.state.calls.load(SeqCst);
        let result = reconcile(Action::Reconcile, &db.path, "acct", &item, &remote, |_| {
            Ok(())
        });
        let calls = remote.state.calls.load(SeqCst) - before;
        let puts = remote.state.writes.load(SeqCst);
        eprintln!("unbound cancelled={cancelled} requests={calls} PUT={puts} result={result:?}");
        assert_eq!(puts, 0);
        let received = remote.received_since(before);
        eprintln!("unbound cancelled={cancelled} http={received:?}");
        let verified = received.iter().any(|r| r.0 == BY_NAME && r.1 == 200)
            && received
                .iter()
                .any(|r| r == &("GET /star".into(), if cancelled { 404 } else { 204 }));
        outcomes.push((result.map(|r| r.status), calls > 0 && verified));
    }
    assert_eq!(
        outcomes,
        [
            (Ok(ImportStatus::Imported), true),
            (Ok(ImportStatus::Unstarred), true)
        ]
    );
}

#[test]
fn explicit_star_retry_records_one_success_and_no_model_spend() {
    let db = TestDb::new();
    let item = db.capture(CANONICAL_URL);
    let remote = Local::new();
    remote.reply_once(BY_NAME, 503, "");
    let offline = db.run(&item, &remote);
    assert_eq!(offline.status, ImportStatus::Failed);
    assert!(offline.error.is_some());
    assert_eq!(remote.received_since(0), [(BY_NAME.to_owned(), 503)]);

    remote.reply_once("PUT /star", 403, "");
    let denied = db.run(&item, &remote);
    assert_eq!(denied.status, ImportStatus::Failed);
    assert!(!denied.github_starred && denied.error.is_some());
    assert!(!remote.state.starred.load(SeqCst));
    assert_eq!(remote.state.writes.load(SeqCst), 1);
    assert_eq!(db.query::<i64>("SELECT count(*) FROM ai_jobs"), 0);

    // 只有新的显式 Star 才可重试被拒的写入。
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    let before = remote.state.calls.load(SeqCst);
    for _ in 0..2 {
        let result = reconcile(Action::Reconcile, &db.path, "acct", &item, &remote, |_| {
            Ok(())
        })
        .unwrap();
        assert_eq!(result.status, ImportStatus::Imported);
        assert!(result.error.is_none());
    }
    assert!(remote
        .received_since(before)
        .iter()
        .all(|r| r.0.starts_with("GET ")));
    let received = remote.received_since(0);
    let puts: Vec<_> = received
        .iter()
        .filter(|r| r.0 == "PUT /star")
        .map(|r| r.1)
        .collect();
    assert_eq!(puts, [403, 204]);
    eprintln!(
        "explicit retry http={received:?} PUT_attempts={} PUT_successes={}",
        puts.len(),
        puts.iter().filter(|&&status| status == 204).count()
    );
    check_zero_spend(&db);
}

fn check_zero_spend(db: &TestDb) {
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    struct ModelProbe {
        polls: AtomicUsize,
        after_first_poll: mpsc::Sender<()>,
        requests: AtomicUsize,
    }
    impl jobs::JobHandler for ModelProbe {
        fn job_type(&self) -> &'static str {
            "repo_card"
        }
        fn spends_tokens(&self) -> bool {
            // 单线程 worker 开始第二次选候选，证明第一次认领/派发已结束。
            if self.polls.fetch_add(1, SeqCst) == 1 {
                let _ = self.after_first_poll.send(());
            }
            true
        }
        fn run(&self, _: &jobs::JobRecord, _: &Path) -> Result<jobs::JobSuccess, jobs::JobFailure> {
            self.requests.fetch_add(1, SeqCst);
            Err(jobs::JobFailure::Fatal {
                kind: jobs::ErrorKind::Other,
                message: "零额度不应到达模型替身".into(),
            })
        }
    }
    let control = jobs::read_control(&jobs::queue_control_path(&db.path));
    assert!(!control.paused);
    assert_eq!(control.daily_budget_tokens, 0);
    let (after_first_poll, polled) = mpsc::channel();
    let probe = Arc::new(ModelProbe {
        polls: AtomicUsize::new(0),
        after_first_poll,
        requests: AtomicUsize::new(0),
    });
    let worker = jobs::Worker::start(
        db.path.clone(),
        vec![probe.clone()],
        jobs::WorkerConfig {
            concurrency: 1,
            idle_poll: Duration::from_millis(10),
        },
    );
    let observed = polled.recv_timeout(Duration::from_secs(5));
    worker.stop();
    observed.expect("未观察到真实队列的第二次认领检查");
    let requests = probe.requests.load(SeqCst);
    let ledger: (i64,i64,i64,i64,i64,i64,i64) = db.connection().query_row(
        "SELECT count(*),count(*) FILTER (WHERE status='queued' AND account_id='acct' AND target_id='acct:42' AND job_type='repo_card' AND spend_authorized_until IS NULL),
                sum(attempts),sum(input_tokens),sum(output_tokens),(SELECT count(*) FROM usage_log),
                (SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'spend-batch:v1:*' OR idempotency_key GLOB 'spend-member:v1:*')
         FROM ai_jobs",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).unwrap();
    eprintln!("budget={} mock_model_requests={requests} (jobs,queued_unapproved,attempts,input_tokens,output_tokens,usage_rows,spend_receipts)={ledger:?}",control.daily_budget_tokens);
    assert_eq!(requests, 0);
    assert_eq!(ledger, (1, 1, 0, 0, 0, 0, 0));
}
