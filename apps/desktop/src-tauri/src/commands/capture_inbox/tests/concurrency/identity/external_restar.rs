use super::review_rows::{Case, Initial};
use super::*;

#[test]
fn external_restar_does_not_attach_a_siblings_inbox_entry() {
    let c = Case::new();
    let alias = c.prepare_retained_sibling();
    let (bucket, row) = c.listed();
    let detail = library_view::get_library_detail(&c.db.path, REPO_ID).unwrap();
    assert!(row.github_starred && row.retained_locally);
    assert_eq!(row.star_import_state.as_deref(), Some("unstarred"));
    assert_eq!((bucket, row.repository_id), ("pending", None));
    assert!(detail.capture_sources.iter().any(|s| s.id == alias));
    assert!(!detail.capture_sources.iter().any(|s| s.id == c.item));
    assert_eq!(c.review().status, ImportStatus::Imported);
    c.assert_settled(true, true);
    assert_eq!(c.remote.state.writes.load(SeqCst), 0);
}

#[test]
fn external_restar_full_sync_and_real_cancellation_by_stable_id() {
    for (initial, kept) in [(Initial::Unstarred, false), (Initial::UnstarredKept, true)] {
        let c = Case::new();
        c.prepare(initial);
        let jobs = c.target_jobs();
        let mark = c.remote.state.calls.load(SeqCst);
        for _ in 0..2 {
            c.reopen();
            assert_eq!(c.review().status, ImportStatus::Unstarred);
            c.assert_settled(false, kept);
        }
        let reads = c.remote.received_since(mark);
        assert_eq!(
            reads
                .iter()
                .filter(|(req, code)| req == "GET /star" && *code == 404)
                .count(),
            2
        );
        let mark = c.remote.state.calls.load(SeqCst);
        c.original_sync();
        c.reopen();
        let pages = c.remote.received_since(mark);
        assert_eq!(
            pages,
            (1..=3)
                .map(|p| (format!("GET /stars?page={p}"), 200))
                .collect::<Vec<_>>()
        );
        let (bucket, row) = c.listed();
        assert_eq!((row.github_starred, row.retained_locally), (true, kept));
        assert_eq!(row.bound_full_name.as_deref(), Some("fox/canonical"));
        assert_eq!(
            c.db.query::<i64>(
                "SELECT count(*) FROM repositories WHERE account_id='acct' AND id='acct:42'
            AND github_repository_id='42' AND github_starred=1 AND sync_status='active'"
            ),
            1
        );
        if kept {
            // 已有本机关联可按同一 ID 直达。没有关联的行则走下面的只读补齐。
            let detail =
                library_view::get_library_detail(&c.db.path, row.repository_id.as_deref().unwrap())
                    .unwrap();
            assert_eq!(detail.item.id, REPO_ID);
            assert!(detail.github_starred && detail.capture_sources.iter().any(|s| s.id == c.item));
        }
        eprintln!("external-restar-kept-{kept} bucket={bucket} list_starred={} list_state={:?} full_http={pages:?}", row.github_starred, row.star_import_state);
        let mark = c.remote.state.calls.load(SeqCst);
        for _ in 0..2 {
            let repaired = c.review();
            assert_eq!(repaired.status, ImportStatus::Imported);
            assert_eq!(repaired.github_repository_id.as_deref(), Some("42"));
            c.assert_settled(true, true);
            assert_eq!(c.target_jobs(), jobs);
        }
        let reads = c.remote.received_since(mark);
        assert!(reads
            .iter()
            .all(|(req, _)| req == BY_ID || req == "GET /star"));
        assert_eq!(
            reads
                .iter()
                .filter(|(req, code)| req == "GET /star" && *code == 204)
                .count(),
            2
        );
        assert_eq!(c.remote.state.writes.load(SeqCst), 0);
        eprintln!("external-restar-kept-{kept} read_only_repair={reads:?} puts=0");
    }
}
