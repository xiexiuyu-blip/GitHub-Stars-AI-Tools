//! P2 · 排队中的单张授权过期后，只有新的批次确认可以接手。
use super::*;
use crate::durable_followups::authorization;

fn redo() -> TempDb {
    let db = TempDb::new("expired-redo");
    seed_confirmed(&db.open(), "acct:1");
    jobs::set_daily_budget(&jobs::queue_control_path(db.path()), 0).unwrap();
    request_regenerate(db.path(), &configured_ai(), "acct:1", true).unwrap();
    db
}

#[test]
fn phase1_p2_expired_redo_requires_new_confirmation_and_uses_its_budget() {
    let db = redo();
    let c = db.open();
    let expired = jobs::shift_db_time(&jobs::now_db_time(), -60).unwrap();
    c.execute(
        "UPDATE ai_jobs SET spend_authorized_until=?1 WHERE target_id='acct:1'",
        [&expired],
    )
    .unwrap();
    assert!(claim(&db).is_none());
    let preview = launch(&db);
    assert_eq!(preview.count, 1);
    let job = claim(&db).expect("已确认的批次应能认领过期重做");
    assert_eq!(job.target_id, "acct:1");
    let ctl = jobs::read_control(&jobs::queue_control_path(db.path()));
    let start = &ctl.full_scan.as_ref().unwrap().started_at;
    assert!(authorization::in_batch(&c, &job.id, start).unwrap());
    authorization::before_request(db.path(), &job).unwrap();
    assert_eq!(authorization::scan_tokens(&c, start).unwrap(), job.reserved);
    assert_eq!(
        jobs::daily_tokens_used(&c, &ctl, &jobs::now_db_time()).unwrap(),
        0
    );
    assert!(jobs::reserve_card_retry(
        db.path(),
        &job.id,
        job.attempts,
        job.reserved,
        0,
        1,
        preview.stop_tokens as u64
    )
    .is_err());
    assert!(claim(&db).is_none());
}

#[test]
fn phase1_p2_live_redo_stays_separate_from_batch() {
    let db = redo();
    let c = db.open();
    insert_repo(&c, "acct:2", "active");
    launch(&db);
    let ctl = jobs::read_control(&jobs::queue_control_path(db.path()));
    let start = &ctl.full_scan.as_ref().unwrap().started_at;
    let id: String = c
        .query_row("SELECT id FROM ai_jobs WHERE target_id='acct:1'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(!authorization::in_batch(&c, &id, start).unwrap());
    let job = claim(&db).unwrap();
    assert_eq!(job.id, id);
    authorization::before_request(db.path(), &job).unwrap();
    assert_eq!(authorization::scan_tokens(&c, start).unwrap(), 0);
}
