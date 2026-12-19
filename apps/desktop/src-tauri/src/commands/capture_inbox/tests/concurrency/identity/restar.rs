//! B：PUT 前独立连接能看到待核对状态；确认事务失败后只凭重开库和只读 HTTP 恢复。
use super::review_rows::{Case, Initial};
use super::*;
use std::cell::RefCell;

fn op(c: &Case) -> Option<String> {
    c.db.connection().query_row(
        "SELECT op.state FROM inbox_items i LEFT JOIN capture_star_imports op ON op.account_id=i.account_id
         AND op.github_repository_id=i.star_github_repository_id AND op.github_repository_id='42'
         WHERE i.account_id='acct' AND i.id=?1", [&c.item], |r| r.get(0),
    ).unwrap()
}

fn seed_completed(c: &Case) {
    let other = c.db.capture("https://github.com/other/old");
    inbox_view::set_inbox_note(&c.db.path, &other, "其他已完成条目").unwrap();
    c.remote.reply_once("GET /star", 204, "");
    let result = c.db.run(&other, &c.remote);
    assert_eq!(result.repository_id.as_deref(), Some("acct:9"));
    assert_eq!(result.status, ImportStatus::Imported);
    // 既防误改同账号的其他完成项，也防只按数字 ID 更新另一账号的账本。
    migrations::insert_named_test_account(&c.db.path, "other", "synthetic-b");
    c.db.connection().execute(
        "INSERT INTO capture_star_imports(account_id,github_repository_id,state) VALUES('other','42','imported')", [],
    ).unwrap();
    assert_eq!(intact_controls(c), 2);
}

fn intact_controls(c: &Case) -> i64 {
    c.db.query(
        "SELECT (SELECT count(*) FROM capture_star_imports op JOIN inbox_items i
          ON op.account_id=i.account_id AND op.github_repository_id=i.star_github_repository_id
          WHERE i.account_id='acct' AND i.repository_id='acct:9' AND op.github_repository_id='9'
            AND op.state='imported' AND i.status='ready' AND i.star_import_error='' AND i.user_note='其他已完成条目')
         + (SELECT count(*) FROM capture_star_imports WHERE account_id='other' AND github_repository_id='42' AND state='imported')"
    )
}

// 观测点在真正发送 PUT 前，不在回执后推测。读的是另一个 SQLite 连接；所有网络调用仍交给同一个回环服务。
struct ObservedPut<'a> {
    c: &'a Case,
    seen: RefCell<Vec<(Option<String>, i64)>>,
}

impl StarRemote for ObservedPut<'_> {
    fn repository(
        &self,
        account: &str,
        lookup: RepositoryLookup<'_>,
    ) -> Result<github::StarredRepository, String> {
        self.c.remote.repository(account, lookup)
    }

    fn is_starred(&self, full_name: &str) -> Result<bool, String> {
        self.c.remote.is_starred(full_name)
    }

    fn star(&self, full_name: &str) -> Result<(), auth::PutError> {
        self.seen
            .borrow_mut()
            .push((op(self.c), intact_controls(self.c)));
        self.c.remote.star(full_name)
    }
}

fn exercise(initial: Initial, cancelled: bool) -> Vec<Option<String>> {
    let c = Case::new();
    seed_completed(&c);
    c.prepare(initial);
    let previous_jobs = c.target_jobs();
    let before = c.remote.state.calls.load(SeqCst);
    assert_eq!(c.remote.state.writes.load(SeqCst), 0);
    let observed = ObservedPut {
        c: &c,
        seen: RefCell::default(),
    };
    let interrupted = c.interrupt_confirmation(&observed).unwrap();
    let sent = c.remote.received_since(before);
    let puts: Vec<_> = sent
        .iter()
        .filter(|(req, _)| req == "PUT /star")
        .map(|r| r.1)
        .collect();
    assert_eq!(puts, [204]);
    assert!(c.remote.state.starred.load(SeqCst));
    assert_eq!(interrupted.status, ImportStatus::StarredPendingSync);
    assert_eq!(interrupted.github_repository_id.as_deref(), Some("42"));
    assert!(interrupted.github_starred && interrupted.error.is_some());
    let seen = observed.seen.into_inner();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].1, 2, "写前不能动其他已完成记录");
    let (bucket, reopened) = c.listed();
    assert!(!reopened.star_import_error.is_empty());
    let mut states = vec![seen[0].0.clone(), op(&c), reopened.star_import_state];
    assert_eq!((intact_controls(&c), c.target_jobs()), (2, previous_jobs));
    eprintln!("initial={initial:?} cancelled={cancelled} put_http={sent:?} pre_put/reopened_op/list={states:?} bucket={bucket}");

    // 重开后的第一次核对遇到真实 503；错误必须仍可恢复，不能抹掉待核对事实、完成别的记录或增加任务。
    c.remote.state.starred.store(!cancelled, SeqCst);
    let before_reviews = c.remote.state.calls.load(SeqCst);
    c.remote.reply_once("GET /star", 503, "");
    let failed = c.review();
    assert!(failed.error.is_some());
    c.reopen();
    let failed_row = c.listed().1;
    assert!(!failed_row.star_import_error.is_empty());
    states.extend([op(&c), failed_row.star_import_state]);
    assert_eq!((intact_controls(&c), c.target_jobs()), (2, previous_jobs));
    let kept_after_cancel = matches!(initial, Initial::Imported | Initial::UnstarredKept);

    for _ in 0..2 {
        c.reopen();
        let res = c.review();
        let kept = !cancelled || kept_after_cancel;
        assert_eq!(
            res.status,
            if cancelled {
                ImportStatus::Unstarred
            } else {
                ImportStatus::Imported
            }
        );
        assert_eq!(res.github_repository_id.as_deref(), Some("42"));
        assert_eq!(res.repository_id.as_deref(), kept.then_some(REPO_ID));
        assert!(res.error.is_none());
        c.assert_settled(!cancelled, kept);
        assert_eq!(
            (intact_controls(&c), c.remote.state.writes.load(SeqCst)),
            (2, 1)
        );
        assert_eq!(
            c.target_jobs(),
            previous_jobs + i64::from(initial == Initial::First && !cancelled)
        );
    }
    let reads = c.remote.received_since(before_reviews);
    assert!(reads
        .iter()
        .all(|(req, _)| req == BY_ID || req == "GET /star"));
    assert!(reads.iter().any(|(req, code)| req == BY_ID && *code == 200));
    let checks: Vec<_> = reads
        .iter()
        .filter(|(req, _)| req == "GET /star")
        .map(|r| r.1)
        .collect();
    let status = if cancelled { 404 } else { 204 };
    assert_eq!(checks, [503, status, status]);
    eprintln!("initial={initial:?} cancelled={cancelled} recovery_http={reads:?} extra_puts=0 target_jobs={} controls={} pending_history={states:?}", c.target_jobs(), intact_controls(&c));
    if cancelled {
        // 只有两次只读核对都明确了取消，随后一次新的用户动作才应产生第二个 PUT。
        let mark = c.remote.state.calls.load(SeqCst);
        let res = c.db.run(&c.item, &c.remote);
        assert_eq!(res.status, ImportStatus::Imported);
        assert_eq!(res.repository_id.as_deref(), Some(REPO_ID));
        let http = c.remote.received_since(mark);
        let puts: Vec<_> = http
            .iter()
            .filter(|(req, _)| req == "PUT /star")
            .map(|r| r.1)
            .collect();
        assert_eq!(puts, [204]);
        assert_eq!(c.remote.state.writes.load(SeqCst), 2);
        c.assert_settled(true, true);
        assert_eq!(intact_controls(&c), 2);
        assert_eq!(
            c.target_jobs(),
            previous_jobs + i64::from(initial == Initial::First)
        );
        eprintln!("initial={initial:?} after_cancel_explicit_http={http:?}");
    }
    states
}

fn check(initial: Initial) {
    // 两个远端结局各自建库。最后才检查旧版会失败的快照，红灯日志也能分清「入口错」和「重复写」。
    for states in [exercise(initial, false), exercise(initial, true)] {
        assert_eq!(
            states,
            vec![Some("pending".to_owned()); 5],
            "写前、重开和读取失败后都必须持久待核对"
        );
    }
}

#[test]
fn uncertain_put_reopens_read_only_even_for_a_stale_star_command() {
    for starred in [false, true] {
        let c = Case::new();
        c.prepare(Initial::UnstarredKept);
        let start = c.remote.state.calls.load(SeqCst);
        c.remote.reply_once("PUT /star", 503, "");
        let first = import_inbox_repository(&c.db.path, "acct", &c.item, &c.remote, |_| Ok(()));
        assert!(first.map_or(true, |r| r.error.is_some()));
        c.reopen();
        let (bucket, row) = c.listed();
        c.remote.state.starred.store(starred, SeqCst);
        let recovered = c.db.run(&c.item, &c.remote);
        let second = c.review();
        let requests = c.remote.received_since(start);
        eprintln!("uncertain PUT starred={starred} bucket={bucket} http={requests:?}");
        assert_eq!(requests.iter().filter(|r| r.0 == "PUT /star").count(), 1);
        assert_eq!(bucket, "pending");
        assert_eq!(row.star_import_state.as_deref(), Some("pending"));
        assert_eq!(
            recovered.status,
            if starred {
                ImportStatus::Imported
            } else {
                ImportStatus::Unstarred
            }
        );
        assert_eq!(second.status, recovered.status);
        c.assert_settled(starred, true);
    }
}

#[test]
fn first_star_is_a_recoverable_control() {
    check(Initial::First);
}

#[test]
fn interrupted_restar_without_local_retention() {
    check(Initial::Unstarred);
}

#[test]
fn interrupted_restar_with_local_retention() {
    check(Initial::UnstarredKept);
}

#[test]
fn interrupted_restar_after_full_sync_confirms_cancellation() {
    check(Initial::Imported);
}

#[test]
fn pending_retry_from_an_old_page_cannot_issue_a_second_put() {
    let c = Case::new();
    c.prepare(Initial::UnstarredKept);
    assert!(c.interrupt_confirmation(&c.remote).unwrap().error.is_some());
    c.remote.state.starred.store(false, SeqCst);
    let before = c.remote.state.calls.load(SeqCst);
    let _stale = reconcile(Action::Star, &c.db.path, "acct", &c.item, &c.remote, |_| {
        Ok(())
    });
    let received = c.remote.received_since(before);
    assert!(
        received.iter().all(|(req, _)| req.starts_with("GET ")),
        "{received:?}"
    );
    assert_eq!(c.remote.state.writes.load(SeqCst), 1);
    assert_eq!(c.review().status, ImportStatus::Unstarred);
    c.assert_settled(false, true);
    assert_eq!(c.db.run(&c.item, &c.remote).status, ImportStatus::Imported);
    assert_eq!(c.remote.state.writes.load(SeqCst), 2);
}

#[test]
fn interrupted_attempt_does_not_hide_another_completed_link_to_the_same_id() {
    let c = Case::new();
    c.remote.state.starred.store(true, SeqCst);
    assert_eq!(c.db.run(&c.item, &c.remote).status, ImportStatus::Imported);
    c.remote.reassign_original_name(false);
    let alias = c.db.capture("https://github.com/fox/renamed");
    c.sync();
    assert_ne!(alias, c.item);
    assert_eq!(
        resume(&c.db, &alias, &c.remote).unwrap().status,
        ImportStatus::Imported
    );
    c.remote.state.starred.store(false, SeqCst);
    c.sync();
    assert!(c.interrupt_confirmation(&c.remote).unwrap().error.is_some());
    let imported = inbox_view::list_inbox(&c.db.path, Some("imported"), None, None).unwrap();
    let sibling = imported
        .items
        .iter()
        .find(|r| r.id == alias)
        .expect("另一条已入库链接必须保持可达");
    assert_eq!(sibling.repository_id.as_deref(), Some(REPO_ID));
    assert_ne!(sibling.star_import_state.as_deref(), Some("pending"));
    assert!(sibling.star_import_error.is_empty());
    assert_eq!(c.listed().1.star_import_state.as_deref(), Some("pending"));
    assert_eq!(c.remote.state.writes.load(SeqCst), 1);
}

#[test]
fn metadata_or_star_read_failure_before_a_put_does_not_demote_a_completed_import() {
    let c = Case::new();
    c.remote.state.starred.store(true, SeqCst);
    assert_eq!(c.db.run(&c.item, &c.remote).status, ImportStatus::Imported);
    for request in [BY_ID, "GET /star"] {
        let mark = c.remote.state.calls.load(SeqCst);
        c.remote.reply_once(request, 503, "");
        let result = c.db.run(&c.item, &c.remote);
        assert!(result.error.is_some());
        let received = c.remote.received_since(mark);
        assert!(received
            .iter()
            .any(|(req, code)| req == request && *code == 503));
        assert!(received.iter().all(|(req, _)| req.starts_with("GET ")));
        c.reopen();
        let (bucket, row) = c.listed();
        assert_eq!(op(&c).as_deref(), Some("imported"));
        assert_eq!(
            (bucket, row.repository_id.as_deref()),
            ("imported", Some(REPO_ID))
        );
        assert_eq!(row.star_import_state.as_deref(), Some("imported"));
        assert!(!row.star_import_error.is_empty());
    }
    assert_eq!(c.review().status, ImportStatus::Imported);
    c.assert_settled(true, true);
    assert_eq!(
        (c.remote.state.writes.load(SeqCst), c.target_jobs()),
        (0, 1)
    );
}
