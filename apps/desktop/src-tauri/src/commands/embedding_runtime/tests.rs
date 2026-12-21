use super::*;

#[test]
fn embedding_runtime_only_reports_complete_snapshot_as_ready() {
    assert!(embedding_snapshot_is_ready(
        12,
        12,
        12,
        Some("current"),
        "current"
    ));
    assert!(!embedding_snapshot_is_ready(
        12,
        11,
        11,
        Some("partial"),
        "partial"
    ));
    assert!(!embedding_snapshot_is_ready(
        12,
        12,
        12,
        Some("stale"),
        "current"
    ));
}
