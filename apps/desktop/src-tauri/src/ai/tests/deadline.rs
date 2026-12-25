use super::*;

#[test]
fn slow_body_timeout_sends_and_settles_once_independently_of_wall_time() {
    let dir = crate::spend_guard::testing::Dir::new();
    dir.control(SPEND_BUDGET);
    let _scope = dir.use_in_this_thread();
    let server = CountingServer::start(vec![Reply::SlowStall(750, r#"{"choices":["#)]);
    let db = rusqlite::Connection::open(dir.path()).unwrap();
    db.execute_batch(
        "CREATE TABLE settlement_count(n INTEGER);
        CREATE TRIGGER settle AFTER UPDATE OF status ON ai_spend_requests
        WHEN OLD.status='sent' AND NEW.status='cancelled' BEGIN
        INSERT INTO settlement_count VALUES(1); END",
    )
    .unwrap();
    let result = complete_solve_rerank_with(
        &loopback_config(server.url.clone()),
        &prompt_of_1000_tokens(),
        &one_second_wait(),
    );
    assert!(result.is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM settlement_count", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(server.finish().len(), 1);
    assert_eq!(rerank_ledger(&dir), ("cancelled".to_owned(), 10_000, 0));
    assert_eq!(
        dir.row("SELECT 'ledger',count(*),sum(input_tokens+output_tokens) FROM ai_spend_requests WHERE usage_scope='solve-rerank'"),
        ("ledger".into(), 1, 10_000)
    );
}
