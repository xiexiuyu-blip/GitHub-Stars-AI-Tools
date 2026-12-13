use super::*;
use std::sync::Mutex;
#[test]
fn three_reopens_give_unattempted_repos_a_turn_after_breaker() {
    let db = new_lab();
    let rows = (91..=98)
        .map(|n| repo(n, &format!("org/name{n}")))
        .collect::<Vec<_>>();
    db.step(&rows);
    let requests = Mutex::new(Vec::new());
    let mut rounds = Vec::new();
    for _ in 0..3 {
        let opened = AppStorage::for_test(db.0.database_path().to_owned());
        crate::durable_followups::startup::recover(
            &opened,
            |_| Ok("stub".into()),
            |_, id, _| {
                requests.lock().unwrap().push(id.to_owned());
                if id < "1001:97" {
                    return Err("GitHub API HTTP 403".into());
                }
                Ok(Some(doc(id)))
            },
            &|_, _| {},
        )
        .unwrap();
        let mut calls = std::mem::take(&mut *requests.lock().unwrap());
        calls.sort();
        rounds.push(calls);
        assert_eq!(
            db.conn()
                .query_row(
                    "SELECT count(*) FROM ai_jobs WHERE job_type='repo_card'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            8
        );
    }
    assert_eq!(
        rounds[0],
        rows[..6].iter().map(|r| r.id.clone()).collect::<Vec<_>>()
    );
    for id in ["1001:97", "1001:98"] {
        assert!(rounds[1].iter().any(|v| v == id), "{rounds:?}");
        assert!(!rounds[2].iter().any(|v| v == id));
        recovery::complete(&db, id);
    }
    assert_eq!(rounds[2].len(), 6);
    for r in &rows[..6] {
        assert!(matches!(work(&db, &r.id).readme, Step::Retry(_)));
    }
    resume(&db, &|id, _| Ok(Some(doc(id))));
    for r in rows {
        recovery::complete(&db, &r.id);
    }
}

#[test]
fn expired_round_preserves_unattempted_steps_and_never_duplicates_queue() {
    use crate::durable_followups::Runner;
    let db = new_lab();
    db.step(&incoming());
    let calls = AtomicUsize::new(0);
    let mut limits = FetchLimits::for_new_stars();
    limits.time_budget = std::time::Duration::ZERO;
    let runner = Runner {
        storage: &db.0,
        account: "1001",
        fetch: Some(&|_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        }),
        now: &std::time::Instant::now,
        limits,
        committed: &|_, _| {},
    };
    runner.resume().unwrap();
    runner.resume().unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(counts(&db), (1, 0, 1, 0));
    assert_eq!(work(&db, NEW).readme, Step::Pending);
    resume(&db, &|id, _| Ok(Some(doc(id))));
    recovery::complete(&db, NEW);
}
