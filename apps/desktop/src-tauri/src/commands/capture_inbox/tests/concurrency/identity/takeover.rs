//! A：名称空缺不是「全新链接」。列表、旧页面直接调用的两个动作及资料库出处分别验。
use super::review_rows::{Case, NOTE};
use super::*;

fn post_owner(c: &Case) -> Option<String> {
    c.db.connection()
        .query_row(
            "SELECT repository_id FROM capture_source_links WHERE source_id=?1 AND target_url=?2",
            params![c.post, CANONICAL_URL],
            |r| r.get(0),
        )
        .unwrap()
}

fn assert_blocked(c: &Case, action: Action) {
    let before = c.remote.state.calls.load(SeqCst);
    let owner = post_owner(c);
    let jobs = || c.db.query::<i64>("SELECT count(*) FROM ai_jobs");
    let previous_jobs = jobs();
    let result = reconcile(action, &c.db.path, "acct", &c.item, &c.remote, |_| Ok(()));
    let http = c.remote.received_since(before);
    let binding: (Option<String>, Option<String>, String, String) =
        c.db.connection()
            .query_row(
                "SELECT star_github_repository_id,repository_id,original_url,user_note
         FROM inbox_items WHERE account_id='acct' AND id=?1",
                [&c.item],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
    let has_old_note = library_view::get_library_detail(&c.db.path, "acct:43").is_ok_and(|d| {
        d.capture_sources
            .iter()
            .any(|s| s.id == c.item || s.user_note == NOTE)
    });
    let operations =
        c.db.query::<i64>("SELECT count(*) FROM capture_star_imports");
    eprintln!("takeover explicit={} http={http:?} result={result:?} binding={binding:?} original_post={:?} successor_has_note={has_old_note} bindings={operations} jobs={previous_jobs}->{}", action == Action::Star, post_owner(c), jobs());
    assert_eq!(
        c.remote.state.writes.load(SeqCst),
        0,
        "不得尝试给接手者 Star，包括被拒的 PUT"
    );
    assert!(http.iter().all(|(req, _)| req.starts_with("GET ")));
    assert_refused(result);
    assert_eq!(binding, (None, None, CANONICAL_URL.into(), NOTE.into()));
    assert_eq!(post_owner(c), owner);
    assert_eq!(
        (operations, jobs(), has_old_note),
        (0, previous_jobs, false)
    );
    assert_eq!(
        c.db.query::<i64>("SELECT count(*) FROM repositories WHERE id='acct:43'"),
        0
    );
}

#[test]
fn reopened_takeover_refuses_both_commands_without_moving_note_source_or_task() {
    let c = Case::new();
    c.original_sync();
    assert_eq!(c.listed().1.candidate_github_id.as_deref(), Some("42"));
    c.takeover();
    assert_eq!(c.db.query::<i64>("SELECT count(*) FROM repository_renames WHERE account_id='acct' AND repo_id='acct:42' AND old_name='fox/canonical'"), 1);
    assert_eq!(post_owner(&c).as_deref(), Some(REPO_ID));
    assert!(c.listed().1.candidate_github_id.is_none());
    assert_blocked(&c, Action::Reconcile);
    assert_blocked(&c, Action::Star);

    // 接手者日后自行进入收藏列表时，还要能打开它的真实详情，而不是因 43 不存在而误过。
    c.remote.reassign_original_name(true);
    c.sync();
    let sources = |id| {
        library_view::get_library_detail(&c.db.path, id)
            .unwrap()
            .capture_sources
    };
    assert!(sources(REPO_ID).iter().any(|s| s.id == c.post));
    assert!(!sources("acct:43")
        .iter()
        .any(|s| s.id == c.post || s.id == c.item || s.user_note == NOTE));
    assert_eq!(post_owner(&c).as_deref(), Some(REPO_ID));
}

#[test]
fn list_distinguishes_safe_candidate_from_conflict_even_without_a_successor_row() {
    let c = Case::new();
    c.original_sync();
    let (bucket, row) = c.listed();
    assert_eq!(bucket, "pending");
    assert_eq!(row.candidate_github_id.as_deref(), Some("42"));
    assert_ne!(json!(row)["identityConflict"], true);
    c.takeover();
    let (bucket, row) = c.listed();
    assert_eq!(bucket, "pending");
    assert_eq!(row.original_url, CANONICAL_URL);
    assert_eq!(row.user_note, NOTE);
    assert!(row.sources.iter().any(|s| s.id == c.post));
    assert!(row.candidate_github_id.is_none() && row.repository_id.is_none());
    assert_eq!(
        json!(row)["identityConflict"],
        true,
        "不能把有让名凭据的旧项目展示为全新链接"
    );
}

#[test]
fn historical_source_alone_prevents_star_when_rename_receipt_is_absent() {
    let c = Case::new();
    c.original_sync();
    c.takeover();
    // 模拟只留来源归属的旧库；42 仍在，已是新名称，不是当前 URL 的候选。
    assert_eq!(
        c.db.connection()
            .execute(
                "DELETE FROM repository_renames WHERE account_id='acct' AND repo_id='acct:42'",
                [],
            )
            .unwrap(),
        1
    );
    assert_eq!(post_owner(&c).as_deref(), Some(REPO_ID));
    c.reopen();
    assert_blocked(&c, Action::Star);
    assert_eq!(json!(c.listed().1)["identityConflict"], true);
}

#[test]
fn stale_candidate_cannot_authorize_explicit_star_on_new_owner_before_snapshot() {
    let c = Case::new();
    c.original_sync();
    assert_eq!(c.listed().1.candidate_github_id.as_deref(), Some("42"));
    c.remote.reassign_original_name(false);
    assert_blocked(&c, Action::Star);
}

#[test]
fn fresh_link_can_star_once_and_bound_rename_still_reconciles_by_id() {
    let c = Case::new();
    assert_ne!(json!(c.listed().1)["identityConflict"], true);
    let result = c.db.run(&c.item, &c.remote);
    assert_eq!(result.status, ImportStatus::Imported);
    assert_eq!(result.repository_id.as_deref(), Some(REPO_ID));
    assert_eq!(
        c.remote
            .received_since(0)
            .iter()
            .filter(|(req, _)| req == "PUT /star")
            .collect::<Vec<_>>(),
        [&("PUT /star".to_owned(), 204)]
    );
    c.remote.reassign_original_name(false);
    c.sync();
    c.reopen();
    let before = c.remote.state.calls.load(SeqCst);
    for _ in 0..2 {
        let result = c.review();
        assert!(result.error.is_none());
        assert_eq!(result.full_name.as_deref(), Some("fox/renamed"));
        assert_eq!(result.github_repository_id.as_deref(), Some("42"));
        let (bucket, row) = c.listed();
        assert_eq!(
            (bucket, row.repository_id.as_deref()),
            ("imported", Some(REPO_ID))
        );
        assert_ne!(json!(row)["identityConflict"], true);
    }
    let reads = c.remote.received_since(before);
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
    assert_eq!(post_owner(&c).as_deref(), Some(REPO_ID));
    assert_eq!(c.remote.state.writes.load(SeqCst), 1);
    check_zero_spend(&c.db);
}
