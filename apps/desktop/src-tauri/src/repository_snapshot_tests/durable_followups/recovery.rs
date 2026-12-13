use super::*;
use crate::durable_followups::{startup::recover, Phase};
use std::{
    sync::{mpsc, Mutex},
    time::Duration,
};

pub(super) const OTHER: &str = "1001:10";
pub(super) fn pair() -> [StarredRepository; 3] {
    [repo(2, NAME), repo(9, "owner/new"), repo(10, "owner/d")]
}

pub(super) fn complete(db: &Lab, id: &str) {
    let w = work(db, id);
    assert_eq!(
        (&w.readme, &w.queue, &w.classify),
        (&Step::Done, &Step::Done, &Step::Done)
    );
    let counts:(i64,i64,i64)=db.conn().query_row("SELECT
        (SELECT count(*) FROM repo_readmes WHERE repo_id=?1 AND content_hash='fixed'),
        (SELECT count(*) FROM ai_jobs WHERE target_id=?1 AND job_type='repo_card' AND spend_authorized_until IS NULL),
        (SELECT count(*) FROM entity_scenarios WHERE entity_id=?1 AND scenario_id='scn-img')",
        [id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
    assert_eq!(counts, (1, 1, 1), "{id}");
}

#[test]
fn slow_readme_does_not_block_other_repo_library_writer_or_second_consumer() {
    let db = new_lab();
    db.step(&pair());
    let (send, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let timeout = Duration::from_secs(12);
    let hits = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            recover(
                &db.0,
                |_| Ok("stub".into()),
                |_, id, _| {
                    hits.fetch_add(1, Ordering::SeqCst);
                    if id == NEW {
                        send.send("blocked").unwrap();
                        wait.lock().unwrap().recv_timeout(timeout).unwrap();
                        Err("timeout private-response".into())
                    } else {
                        Ok(Some(doc(id)))
                    }
                },
                &|id, phase| {
                    if id == OTHER && phase == Phase::Classify {
                        send.send("done").unwrap()
                    }
                },
            )
            .unwrap()
        });
        let mut signals = [
            ready.recv_timeout(timeout).unwrap(),
            ready.recv_timeout(timeout).unwrap(),
        ];
        signals.sort();
        assert_eq!(signals, ["blocked", "done"]);
        db.check(&[(OTHER, "owner/d"), (OLD, NAME), (NEW, "owner/new")]);
        db.sql("PRAGMA busy_timeout=200; BEGIN IMMEDIATE; UPDATE annotations SET rating=5 WHERE repo_id='1001:2'; COMMIT;");
        complete(&db, OTHER);
        assert_eq!(counts(&db), (1, 0, 0, 0));
        resume(&db, &|_, _| {
            hits.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        });
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        release.send(()).unwrap();
        worker.join().unwrap();
    });
    let w = work(&db, NEW);
    assert!(matches!(w.readme,Step::Retry(reason) if !reason.contains("private-response")));
    assert_eq!(w.classify, Step::Pending);
    assert_eq!(w.queue, Step::Done);
    assert_eq!(counts(&db), (1, 0, 1, 0));
    let calls = Mutex::new(Vec::new());
    resume(&db, &|id, _| {
        calls.lock().unwrap().push(id.to_owned());
        Ok(Some(doc(id)))
    });
    assert_eq!(*calls.lock().unwrap(), [NEW]);
    complete(&db, NEW);
    complete(&db, OTHER);
}

#[test]
fn failed_progress_write_rolls_back_just_that_step() {
    for (step, expected) in [
        ("readme", (1, 0, 1, 0)),
        ("queue", (1, 1, 0, 1)),
        ("classify", (1, 1, 1, 0)),
    ] {
        let db = new_lab();
        db.step(&incoming());
        db.sql(&format!(
            "CREATE TRIGGER refuse BEFORE UPDATE ON jobs
            WHEN OLD.idempotency_key='stars-follow:v1:1001:9'
              AND json_extract(NEW.payload_json,'$.{step}')='done'
              AND json_extract(OLD.payload_json,'$.{step}')='pending'
            BEGIN SELECT RAISE(ABORT,'progress unavailable'); END;"
        ));
        let calls = AtomicUsize::new(0);
        let fetch = |id: &str, _: &str| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(Some(doc(id)))
        };
        resume(&db, &fetch);
        assert_eq!(counts(&db), expected, "{step}");
        let w = work(&db, NEW);
        let failed = match step {
            "readme" => w.readme,
            "queue" => w.queue,
            _ => w.classify,
        };
        assert!(matches!(failed, Step::Retry(reason) if !reason.is_empty()));
        db.sql("DROP TRIGGER refuse");
        resume(&db, &fetch);
        complete(&db, NEW);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            if step == "readme" { 2 } else { 1 }
        );
    }
}

#[test]
fn old_data_and_rename_receipts_do_not_start_or_fund_work() {
    let db = new_lab();
    db.sql("DELETE FROM repo_ai_documents; DELETE FROM repo_readmes");
    db.step(&[repo(2, "owner/moved")]);
    let receipts = || {
        db.conn()
            .query_row(
                "SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'stars-rename:v1:*'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
    };
    assert_eq!(receipts(), 1);
    recover(
        &db.0,
        |_| panic!("旧数据不应要求凭据"),
        |_, _, _| panic!(),
        &|_, _| panic!(),
    )
    .unwrap();
    run(&db.0, &[repo(2, "owner/moved")], "sync", &|id, _| {
        Ok(Some(doc(id)))
    });
    assert_eq!(receipts(), 1);
    assert_eq!(
        db.conn()
            .query_row("SELECT count(*) FROM ai_jobs", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert!(progress(&db.conn(), "1001", OLD).unwrap().is_none());
}

#[test]
fn verification_failure_and_switch_during_request_keep_work_scoped() {
    let db = new_lab();
    db.step(&incoming());
    let w = work(&db, NEW);
    assert!(recover(
        &db.0,
        |_| Err("账号不匹配".into()),
        |_, _, _| panic!(),
        &|_, _| panic!()
    )
    .is_err());
    resume(&db, &|id, _| {
        db.sql("UPDATE github_accounts SET updated_at='2031' WHERE id='2002'");
        Ok(Some(doc(id)))
    });
    assert_eq!(work(&db, NEW), w);
    assert_eq!(counts(&db), (1, 0, 0, 0));
    recover(&db.0, |_| panic!(), |_, _, _| panic!(), &|_, _| panic!()).unwrap();
    db.sql("UPDATE github_accounts SET updated_at='2032' WHERE id='1001'");
    resume(&db, &|id, _| Ok(Some(doc(id))));
    complete(&db, NEW);
}

#[test]
fn rename_then_name_transfer_then_unstar_never_retargets_slow_response() {
    let db = new_lab();
    db.step(&incoming());
    resume(&db, &|id, _| {
        db.step(&[repo(2, NAME), repo(9, "owner/moved"), repo(10, "owner/new")]);
        Ok(Some(doc(id)))
    });
    assert_eq!(counts(&db), (1, 0, 0, 0));
    assert_eq!(work(&db, NEW).readme, Step::Pending);
    assert_eq!(work(&db, OTHER).readme, Step::Pending);
    let names = Mutex::new(Vec::new());
    resume(&db, &|id, name| {
        names.lock().unwrap().push((id.to_owned(), name.to_owned()));
        if id == NEW {
            Err("timeout".into())
        } else {
            Ok(Some(doc(id)))
        }
    });
    let mut seen = names.into_inner().unwrap();
    seen.sort();
    assert_eq!(
        seen,
        [
            (OTHER.into(), "owner/new".into()),
            (NEW.into(), "owner/moved".into())
        ]
    );
    complete(&db, OTHER);
    resume(&db, &|id, _| {
        db.step(&[repo(2, NAME), repo(10, "owner/new")]);
        Ok(Some(doc(id)))
    });
    assert_eq!(counts(&db), (0, 0, 1, 0));
    assert!(matches!(work(&db, NEW).readme, Step::Skipped(_)));
    assert_eq!(
        db.conn()
            .query_row(
                "SELECT status FROM ai_jobs WHERE target_id='1001:9'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "cancelled"
    );
    complete(&db, OTHER);
}

#[test]
fn local_work_after_readme_needs_neither_network_nor_credentials() {
    let db = new_lab();
    db.step(&incoming());
    db.sql("CREATE TRIGGER fail_queue BEFORE INSERT ON ai_jobs BEGIN SELECT RAISE(IGNORE); END;");
    resume(&db, &|id, _| Ok(Some(doc(id))));
    assert!(matches!(work(&db, NEW).queue, Step::Retry(_)));
    db.sql("DROP TRIGGER fail_queue");
    recover(
        &db.0,
        |_| panic!("本地补排不应取凭据"),
        |_, _, _| panic!(),
        &|_, _| {},
    )
    .unwrap();
    complete(&db, NEW);
}

#[test]
fn absent_readme_is_final_until_repository_changes() {
    let db = new_lab();
    db.step(&incoming());
    let count = AtomicUsize::new(0);
    let fetch = |id: &str, _: &str| {
        if id == NEW {
            count.fetch_add(1, Ordering::SeqCst);
        }
        Ok(None)
    };
    run(&db.0, &incoming(), "sync", &fetch);
    assert!(matches!(work(&db, NEW).readme, Step::Skipped(_)));
    assert_eq!(work(&db, NEW).classify, Step::Done);
    run(&db.0, &incoming(), "sync", &fetch);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let mut changed = incoming();
    changed[1].pushed_at = Some("2099-12-01T00:00:00Z".into());
    run(&db.0, &changed, "sync", &fetch);
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert_eq!(counts(&db).2, 1);
}
