use super::*;
#[test]
fn cost_contract_exposes_raw_preview_without_authorizing() {
    let db = TempDb::new("preview");
    prepare_many_runnable(&db, 10);
    let status =
        serde_json::to_value(automation_status(db.path(), &fs_settings()).unwrap()).unwrap();
    assert_eq!(open_jobs(&db), 0);
    assert_eq!(status["spendPreview"]["estimateTokens"], 90000);
    assert_eq!(status["spendPreview"]["stopTokens"], 360000);
}
#[test]
fn cost_contract_daily_zero_does_not_fund_rerank() {
    let dir = crate::spend_guard::testing::Dir::new();
    let _scope = dir.use_in_this_thread();
    jobs::begin_full_scan(
        &jobs::queue_control_path(dir.path()),
        &jobs::now_db_time(),
        10,
    )
    .unwrap();
    assert!(
        crate::spend_guard::solve_rerank(|| crate::spend_guard::check_before_request("测试"))
            .is_err()
    );
}
#[test]
fn cost_contract_cancelled_rerank_reconciles_same_request() {
    let dir = crate::spend_guard::testing::Dir::new();
    dir.control(r#"{"dailyBudgetTokens":50000}"#);
    let _scope = dir.use_in_this_thread();
    let _permit =
        crate::spend_guard::solve_rerank(|| crate::spend_guard::check_before_request("测试"))
            .unwrap();
    let c = open_db(dir.path()).unwrap();
    c.execute(
        "UPDATE ai_jobs SET status='cancelled',finished_at=updated_at",
        [],
    )
    .unwrap();
    crate::spend_guard::record_after_request("fake", "test", "p", "c", Some((700, 300)));
    let result: (i64, String, i64) = c
        .query_row(
            "SELECT count(*),status,sum(input_tokens+output_tokens) FROM ai_jobs",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(result, (1, "cancelled".into(), 1000));
}
