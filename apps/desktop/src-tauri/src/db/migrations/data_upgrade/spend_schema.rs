use super::*;

#[test]
fn spend_schema_044_preserves_history_and_rejects_partial_or_future_snapshots() {
    let lab = Lab::old("043");
    lab.seed("043");
    assert!(validate_restore(&lab.conn()).is_ok());
    let applied = migrate_database(&lab.path()).unwrap();
    assert_eq!(
        applied.applied,
        [
            "044 spend_scope_ledger",
            "045 reading_translation_cache",
            "046 discover_saved_channels"
        ]
    );
    let conn = lab.conn();
    assert_eq!(
        int(&conn, "SELECT reserved_tokens FROM ai_jobs WHERE id='used'"),
        0
    );
    assert_eq!(
        int(
            &conn,
            "SELECT input_tokens+output_tokens FROM ai_jobs WHERE id='used'"
        ),
        1000
    );
    assert_eq!(int(&conn, "SELECT count(*) FROM ai_spend_requests"), 0);
    assert!(validate_restore(&conn).is_ok());
    for ddl in [
        "DELETE FROM schema_migrations WHERE version='040'",
        "INSERT INTO schema_migrations(version,name) VALUES ('047','future')",
        "ALTER TABLE reading_sources RENAME COLUMN etag TO unknown_column",
        "ALTER TABLE reading_translations RENAME COLUMN saved_at TO unknown_column",
        "ALTER TABLE discover_channels RENAME COLUMN revision TO unknown_column",
        "ALTER TABLE discover_channel_snapshots RENAME COLUMN items_json TO unknown_column",
        "DROP TABLE ai_spend_requests",
        "ALTER TABLE ai_spend_requests RENAME COLUMN output_tokens TO unknown_amount",
        "ALTER TABLE ai_jobs RENAME COLUMN reserved_tokens TO unknown_reservation",
    ] {
        conn.execute_batch("SAVEPOINT invalid").unwrap();
        conn.execute_batch(ddl).unwrap();
        assert!(validate_restore(&conn).is_err(), "{ddl}");
        conn.execute_batch("ROLLBACK TO invalid; RELEASE invalid")
            .unwrap();
    }
}
