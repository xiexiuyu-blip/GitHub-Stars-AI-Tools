use super::*;

mod reconciliation;
mod restore_reporting;
mod switch_rework;

#[test]
fn failed_revocation_preserves_original_database_and_blocks_new_spending() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("fixture.db");
    crate::db::migrations::migrate_database(&path).unwrap();
    let control = crate::jobs::queue_control_path(&path);
    std::fs::create_dir(&control).unwrap();
    let old = std::fs::read(&path).unwrap();
    assert!(clear_after_revocation(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), old);
    assert!(crate::jobs::with_paid_control(&control, |_| Ok(())).is_err());
    std::fs::remove_dir(&control).unwrap();
    clear_after_revocation(&path).unwrap();
    assert!(!path.exists());
    let ctl = crate::jobs::read_control(&control);
    assert_eq!(
        (ctl.daily_budget_tokens, ctl.on_demand_daily_budget_tokens),
        (0, 0)
    );
}

#[test]
fn clear_waits_for_sent_request_without_losing_its_receipt() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("fixture.db");
    crate::db::migrations::migrate_database(&path).unwrap();
    let control = crate::jobs::queue_control_path(&path);
    crate::jobs::set_on_demand_budget(&control, 50000).unwrap();
    let c = Connection::open(&path).unwrap();
    c.execute("INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,reserved_at,sent_at)
        VALUES('test','solve-rerank','sent',10000,'2026-12-01','2026-12-01')",[]).unwrap();
    assert!(clear_after_revocation(&path).is_err());
    assert!(path.exists());
    assert_eq!(
        crate::jobs::read_control(&control).on_demand_daily_budget_tokens,
        0
    );
    c.execute("UPDATE ai_spend_requests SET status='succeeded',settled_at='2026-12-01',input_tokens=700,output_tokens=300 WHERE request_id='test'",[]).unwrap();
    drop(c);
    clear_after_revocation(&path).unwrap();
    assert!(!path.exists());
}
