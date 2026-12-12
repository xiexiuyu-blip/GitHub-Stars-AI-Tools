use super::*;
use crate::durable_followups::item::{self, Action, Progress};
fn read(db: &Lab) -> Progress {
    item::read(db.0.database_path(), "1001", NEW).unwrap()
}
fn local(db: &Lab, step: Action, version: &str) -> Result<(), String> {
    item::retry(db.0.database_path(), "1001", NEW, step, version, |_, _| {
        panic!("不应联网")
    })
}
#[test]
fn recover_only_the_selected_step_after_reopening() {
    let db = new_lab();
    db.step(&incoming());
    resume(&db, &|_, _| Err("timeout private".into()));
    let p = read(&db);
    assert_eq!(
        (
            p.readme.state,
            p.classify.state,
            p.queue.state,
            p.card.state
        ),
        ("failed", "waiting", "done", "budget")
    );
    assert!(p.readme.retryable);
    assert!(local(&db, Action::Classify, &p.version).is_err());
    item::retry(
        db.0.database_path(),
        "1001",
        NEW,
        Action::Readme,
        &p.version,
        |id, name| {
            assert_eq!((id, name), (NEW, "owner/new"));
            assert!(local(&db, Action::Readme, &p.version).is_err());
            assert_eq!(read(&db).readme.state, "failed");
            Ok(Some(doc(id)))
        },
    )
    .unwrap();
    assert_eq!(counts(&db), (1, 1, 1, 0));
    assert!(local(&db, Action::Readme, &p.version).is_err());
    let now = read(&db);
    assert!(now.classify.retryable);
    local(&db, Action::Classify, &now.version).unwrap();
    assert_eq!(counts(&db), (1, 1, 1, 1));
    assert_eq!(read(&db).classify.state, "done");
}
#[test]
fn cancelled_switched_or_renamed_during_request() {
    for change in ["removed", "switch", "renamed"] {
        let db = new_lab();
        db.step(&incoming());
        let path = db.0.database_path();
        let p = read(&db);
        assert!(item::read(path, "2002", "2002:2").is_err());
        assert!(item::read(path, "1001", "2002:2").is_err());
        assert!(item::retry(
            path,
            "2002",
            NEW,
            Action::Queue,
            &p.version,
            |_, _| panic!()
        )
        .is_err());
        let result = item::retry(path, "1001", NEW, Action::Readme, &p.version, |id, _| {
            match change {
                "switch" => {
                    db.sql("UPDATE github_accounts SET updated_at='2031-01-01' WHERE id='2002'")
                }
                "removed" => {
                    db.step(&[repo(2, NAME)]);
                }
                _ => {
                    db.step(&[repo(2, NAME), repo(9, "owner/other")]);
                }
            }
            Ok(Some(doc(id)))
        });
        assert!(result.is_err());
        assert_eq!(counts(&db).1, 0);
        assert!(local(&db, Action::Queue, &p.version).is_err());
    }
}
#[test]
fn queue_and_failed_card_stay_single_and_budgeted() {
    let db = new_lab();
    db.step(&incoming());
    let p = read(&db);
    assert!(p.queue.retryable);
    local(&db, Action::Queue, &p.version).unwrap();
    assert!(local(&db, Action::Queue, &p.version).is_err());
    assert_eq!(counts(&db), (1, 0, 1, 0));
    db.sql("UPDATE ai_jobs SET status='failed',error_kind='timeout',error_message='private',input_tokens=110,finished_at=updated_at");
    let failed = read(&db);
    assert!(failed.card.retryable);
    assert!(!serde_json::to_string(&failed).unwrap().contains("private"));
    local(&db, Action::Card, &failed.version).unwrap();
    assert!(local(&db, Action::Card, &failed.version).is_err());
    assert_eq!(read(&db).card.state, "budget");
    assert_eq!(db.conn().query_row("SELECT count(*) FROM ai_jobs WHERE input_tokens=110 AND spend_authorized_until IS NULL AND status='queued'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    let ctl = crate::jobs::queue_control_path(db.0.database_path());
    std::fs::write(&ctl, r#"{"paused":true}"#).unwrap();
    assert_eq!(read(&db).card.state, "paused");
    std::fs::write(&ctl, r#"{"dailyBudgetTokens":50000}"#).unwrap();
    assert_eq!(read(&db).card.state, "queued");
    db.sql("UPDATE ai_jobs SET status='cancelled'");
    assert_eq!(read(&db).card.state, "cancelled");
    assert!(local(&db, Action::Card, &read(&db).version).is_err());
}
#[test]
fn no_invented_work_on_legacy_or_absent_readme() {
    let db = new_lab();
    let path = db.0.database_path();
    let old = item::read(path, "1001", OLD).unwrap();
    assert_eq!(old.card.state, "confirmed");
    db.sql("DELETE FROM repo_ai_documents; DELETE FROM repo_readmes");
    let empty = item::read(path, "1001", OLD).unwrap();
    assert_eq!(
        (empty.card.state, empty.readme.state, empty.queue.state),
        ("none", "none", "none")
    );
    for action in [
        Action::Card,
        Action::Queue,
        Action::Readme,
        Action::Classify,
    ] {
        assert!(item::retry(path, "1001", OLD, action, &empty.version, |_, _| panic!()).is_err());
    }
    db.step(&incoming());
    item::retry(
        path,
        "1001",
        NEW,
        Action::Readme,
        &read(&db).version,
        |_, _| Ok(None),
    )
    .unwrap();
    let p = read(&db);
    assert_eq!(p.readme.state, "skipped");
    assert!(!p.readme.retryable);
    assert!(p.classify.retryable);
    assert_eq!(counts(&db), (1, 0, 0, 0));
}
