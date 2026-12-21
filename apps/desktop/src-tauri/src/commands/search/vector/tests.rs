use super::*;

#[test]
fn partial_or_unreadable_vector_index_requires_restore() {
    assert!(!vector_index_needs_restore(
        false,
        Some(12),
        12,
        Some("current"),
        "current"
    ));
    assert!(vector_index_needs_restore(
        false,
        Some(3),
        12,
        Some("current"),
        "current"
    ));
    assert!(vector_index_needs_restore(
        false,
        Some(12),
        12,
        Some("stale"),
        "current"
    ));
    assert!(vector_index_needs_restore(
        false,
        Some(12),
        12,
        None,
        "current"
    ));
    assert!(vector_index_needs_restore(
        true,
        Some(12),
        12,
        Some("current"),
        "current"
    ));
}

#[test]
fn ai_search_uses_broad_vector_candidates_before_strict_fallback() {
    let broad_local = vector_candidate_min_score(true, 0.72, true);
    let strict_local = vector_candidate_min_score(true, 0.72, false);
    let broad_remote = vector_candidate_min_score(false, 0.72, true);
    let strict_remote = vector_candidate_min_score(false, 0.72, false);

    assert!((broad_local - 0.70).abs() < f32::EPSILON);
    assert!((strict_local - 0.916).abs() < f32::EPSILON);
    assert_eq!(broad_remote, 0.0);
    assert_eq!(strict_remote, 0.72);
}
