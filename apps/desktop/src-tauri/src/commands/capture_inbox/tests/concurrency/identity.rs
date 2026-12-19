use super::*;

mod external_restar;
mod restar;
mod review_rows;
mod takeover;

fn snapshot(db: &TestDb, rows: &[github::StarredRepository]) {
    crate::repository_snapshot::commit_snapshot(
        &AppStorage::for_test(db.path.clone()),
        "acct",
        rows,
    )
    .unwrap();
}

fn recommendation(db: &TestDb, source_url: &str) -> String {
    let source = capture_source::save_source(
        &db.path,
        capture_source::SourceInput {
            source_url: Some(source_url.into()),
            text: format!("推荐 {CANONICAL_URL}"),
            ..Default::default()
        },
        "paste_batch",
    )
    .unwrap();
    let collected = capture_source::collect_candidates(
        &db.path,
        &source.source_id,
        &[CANONICAL_URL.to_owned()],
    )
    .unwrap();
    assert_eq!(collected.linked, 1);
    source.source_id
}

fn resume(db: &TestDb, item: &str, remote: &Local) -> Result<StarInboxRepositoryResult, String> {
    reconcile(
        Action::Reconcile,
        &db.path,
        "acct",
        item,
        remote,
        |_| Ok(()),
    )
}

fn assert_refused(outcome: Result<StarInboxRepositoryResult, String>) {
    if let Ok(result) = outcome {
        assert_eq!(result.status, ImportStatus::Failed);
        assert!(result.error.is_some());
    }
}

fn assert_unbound(db: &TestDb, item: &str) {
    let row: (String, String, String, Option<String>, Option<String>) = db.connection().query_row(
        "SELECT original_url,user_note,status,repository_id,star_github_repository_id FROM inbox_items WHERE id=?1 AND account_id='acct'",
        [item], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).unwrap();
    assert_eq!(
        row,
        (
            CANONICAL_URL.into(),
            "甲的备注".into(),
            "pending".into(),
            None,
            None
        )
    );
    assert_eq!(
        db.query::<i64>("SELECT count(*) FROM capture_star_imports"),
        0
    );
}

#[test]
fn displayed_candidate_is_rechecked_after_the_name_changes_hands() {
    for refreshed in [false, true] {
        let db = TestDb::new();
        let item = db.capture(CANONICAL_URL);
        inbox_view::set_inbox_note(&db.path, &item, "甲的备注").unwrap();
        let post = recommendation(&db, "https://example.org/old-post");
        snapshot(&db, &[repository(REPO_ID, "fox/canonical")]);
        let displayed = inbox_view::list_inbox(&db.path, Some("pending"), None, None).unwrap();
        let row = displayed.items.iter().find(|r| r.id == item).unwrap();
        assert_eq!(row.candidate_github_id.as_deref(), Some("42"));
        assert_eq!(row.repository_id.as_deref(), Some(REPO_ID));
        assert!(row.bound_full_name.is_none());
        assert_unbound(&db, &item);

        let remote = Local::new();
        remote.reassign_original_name(true);
        if refreshed {
            // 全量只看到了接手者，不依赖旧仓仍在收藏列表。
            snapshot(&db, &[repository("acct:43", "fox/canonical")]);
            let current = inbox_view::list_inbox(&db.path, Some("pending"), None, None).unwrap();
            assert_eq!(
                current
                    .items
                    .iter()
                    .find(|r| r.id == item)
                    .unwrap()
                    .candidate_github_id
                    .as_deref(),
                Some("43")
            );
        }
        let source_binding = || {
            db.connection().query_row(
            "SELECT repository_id FROM capture_source_links WHERE source_id=?1 AND target_url=?2",
            params![post, CANONICAL_URL], |r| r.get::<_, Option<String>>(0)
        ).unwrap()
        };
        let old_source = source_binding();
        assert_ne!(old_source.as_deref(), Some("acct:43"));
        let jobs = db.query::<i64>("SELECT count(*) FROM ai_jobs");
        let before = remote.state.calls.load(SeqCst);
        assert_refused(resume(&db, &item, &remote));
        let http = remote.received_since(before);
        if refreshed {
            assert!(http.is_empty(), "本机已有让名记录，不能尝试绑定新主");
        } else {
            assert_eq!(http, [(BY_NAME.to_owned(), 200)]);
        }
        assert_eq!(remote.state.writes.load(SeqCst), 0);
        assert_unbound(&db, &item);
        assert_eq!(source_binding(), old_source);
        assert_eq!(db.query::<i64>("SELECT count(*) FROM ai_jobs"), jobs);
        eprintln!("displayed_candidate=42 successor=43 refreshed={refreshed} http={http:?} PUT=0 bindings=0 sources_unchanged=true jobs_unchanged=true");
    }
}

#[test]
fn failed_identity_or_star_reads_never_bind_the_item_or_its_sources() {
    let db = TestDb::new();
    let item = db.capture(CANONICAL_URL);
    inbox_view::set_inbox_note(&db.path, &item, "甲的备注").unwrap();
    let post = recommendation(&db, "https://x.com/synthetic/status/1");
    snapshot(&db, &[repository(REPO_ID, "fox/canonical")]);
    assert_unbound(&db, &item);
    let mut unobserved = Vec::new();
    for (request, code, body) in [
        (BY_NAME, 404, ""),
        (BY_NAME, 503, ""),
        (BY_NAME, 200, r#"["acct","acct:43","fox/canonical"]"#),
        (BY_NAME, 200, r#"["acct","acct:42","fox/renamed"]"#),
        (BY_NAME, 200, r#"["other","other:42","fox/canonical"]"#),
        (BY_NAME, 200, r#"["acct","acct:0","fox/canonical"]"#),
        ("GET /star", 503, ""),
        // 收藏查询只接受全名；读前读后名称或身份不同，不能把 204/404 算给原仓库。
        (BY_ID, 200, r#"["acct","acct:42","fox/renamed"]"#),
        (BY_ID, 404, ""),
    ] {
        // 每个故障独占回环服务，上一项未请求不能消耗下一项的回执。
        let remote = Local::new();
        remote.state.starred.store(true, SeqCst);
        remote.reply_once(request, code, body);
        let before = remote.state.calls.load(SeqCst);
        assert_refused(resume(&db, &item, &remote));
        let received = remote.received_since(before);
        if !received
            .iter()
            .any(|(path, s)| path == request && *s == code)
        {
            unobserved.push((request, code, body));
        }
        assert_eq!(remote.state.writes.load(SeqCst), 0);
        assert_unbound(&db, &item);
        assert_eq!(db.connection().query_row(
            "SELECT count(*) FROM capture_source_links WHERE source_id=?1 AND target_url=?2 AND repository_id IS NULL",
            params![post,CANONICAL_URL], |r| r.get::<_,i64>(0)).unwrap(), 1);
        assert_eq!(
            db.query::<i64>("SELECT github_starred FROM repositories WHERE id='acct:42'"),
            1
        );
        eprintln!("unverified request={request} code={code} body={body:?} http={received:?} persisted_bindings=0");
    }
    assert!(unobserved.is_empty(), "未命中故障回执：{unobserved:?}");
}

#[test]
fn name_hint_requires_one_local_stable_identity_in_this_account() {
    let db = TestDb::new();
    let item = db.capture(CANONICAL_URL);
    inbox_view::set_inbox_note(&db.path, &item, "甲的备注").unwrap();
    let remote = Local::new();
    migrations::insert_named_test_account(&db.path, "other", "synthetic-b");
    let mut other = repository("other:42", "fox/canonical");
    other.account_id = "other".into();
    crate::repository_snapshot::commit_snapshot(
        &AppStorage::for_test(db.path.clone()),
        "other",
        &[other],
    )
    .unwrap();
    let conn = db.connection();
    for change in [
        "", // 只有另一账号有相同全名和数字 ID。
        "INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at) VALUES('imported:legacy','acct','fox','canonical','fox/canonical','','2026-01-01')",
        "INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at) VALUES('acct:42','acct','Fox','Canonical','Fox/Canonical','','2026-01-01')",
        "DELETE FROM repositories WHERE id='imported:legacy'; UPDATE repositories SET sync_status='removed',github_starred=0 WHERE id='acct:42'",
    ] {
        conn.execute_batch(change).unwrap();
        assert_refused(resume(&db,&item,&remote));
        assert_unbound(&db, &item);
    }
    assert_eq!(remote.state.calls.load(SeqCst), 0);
    assert_eq!(
        db.query::<i64>("SELECT github_starred FROM repositories WHERE id='other:42'"),
        1
    );
}

#[test]
fn takeover_does_not_transfer_an_unbound_note_old_posts_or_another_accounts_source() {
    let db = TestDb::new();
    let item = db.capture(CANONICAL_URL);
    inbox_view::set_inbox_note(&db.path, &item, "甲的备注").unwrap();
    let old = recommendation(&db, "https://x.com/synthetic/status/1");
    snapshot(&db, &[repository(REPO_ID, "fox/canonical")]);
    snapshot(
        &db,
        &[
            repository(REPO_ID, "fox/renamed"),
            repository("acct:43", "fox/canonical"),
        ],
    );
    let new_post = recommendation(&db, "https://x.com/synthetic/status/2");

    migrations::insert_named_test_account(&db.path, "other", "synthetic-b");
    let mut other = repository("other:42", "fox/canonical");
    other.account_id = "other".into();
    crate::repository_snapshot::commit_snapshot(
        &AppStorage::for_test(db.path.clone()),
        "other",
        &[other],
    )
    .unwrap();
    db.connection()
        .execute(
            "UPDATE github_accounts SET updated_at='2999-01-01' WHERE id='other'",
            [],
        )
        .unwrap();
    let other_post = recommendation(&db, "https://example.org/other");
    let remote = Local::new();
    remote.reassign_original_name(true);
    // 本地和远端现在都指向 43，不能因为两端恰好同名而误把旧备注给接手者。
    let successor = remote
        .repository("acct", RepositoryLookup::Name("fox/canonical"))
        .unwrap();
    assert_eq!(successor.github_repository_id(), Some("43"));
    assert!(remote.is_starred("fox/canonical").unwrap());
    let before = remote.state.calls.load(SeqCst);
    assert!(resume(&db, &item, &remote).is_err());
    assert!(reconcile(
        Action::Reconcile,
        &db.path,
        "other",
        &item,
        &remote,
        |_| Ok(())
    )
    .is_err());
    assert!(
        remote.received_since(before).is_empty(),
        "错账号请求应在本机被拒"
    );
    assert_eq!(
        library_view::get_library_detail(&db.path, "other:42")
            .unwrap()
            .capture_sources
            .iter()
            .map(|s| &s.id)
            .collect::<Vec<_>>(),
        [&other_post]
    );
    db.connection()
        .execute(
            "UPDATE github_accounts SET updated_at='2000-01-01' WHERE id='other'",
            [],
        )
        .unwrap();
    let page = inbox_view::list_inbox(&db.path, Some("pending"), None, None).unwrap();
    assert_eq!(
        page.items
            .iter()
            .find(|i| i.id == item)
            .unwrap()
            .repository_id
            .as_deref(),
        Some("acct:43")
    );
    assert_refused(resume(&db, &item, &remote));
    assert_eq!(remote.state.writes.load(SeqCst), 0);
    assert_unbound(&db, &item);
    for (id, expected) in [(REPO_ID, &old), ("acct:43", &new_post)] {
        let sources = library_view::get_library_detail(&db.path, id)
            .unwrap()
            .capture_sources;
        assert_eq!(
            sources.iter().map(|s| &s.id).collect::<Vec<_>>(),
            [expected]
        );
    }
    assert_eq!(db.query::<i64>("SELECT count(*) FROM capture_source_links WHERE target_url='https://github.com/fox/canonical' AND repository_id IS NOT NULL"),3);
    eprintln!("takeover: acct:42=old post, acct:43=new post, other:42=other post; old note remains unbound");
}

#[test]
fn inferred_item_keeps_two_sources_note_and_only_a_reachable_detail_on_cancel() {
    let mut rejected = Vec::new();
    for (cancelled, retained) in [(false, false), (true, false), (true, true)] {
        let db = TestDb::new();
        let item = db.capture(CANONICAL_URL);
        inbox_view::set_inbox_note(&db.path, &item, "甲的备注").unwrap();
        let post = recommendation(&db, "https://x.com/synthetic/status/1");
        let article = recommendation(&db, "https://example.org/article");
        snapshot(&db, &[repository(REPO_ID, "fox/canonical")]);
        db.connection()
            .execute(
                "UPDATE repositories SET retained_locally=?1 WHERE id='acct:42'",
                [retained],
            )
            .unwrap();
        let initial = inbox_view::list_inbox(&db.path, Some("pending"), None, None).unwrap();
        let source_ids: std::collections::BTreeSet<_> = initial
            .items
            .iter()
            .find(|r| r.id == item)
            .unwrap()
            .sources
            .iter()
            .map(|s| &s.id)
            .collect();
        assert_eq!(source_ids, [&post, &article].into_iter().collect());
        let remote = Local::new();
        remote.state.starred.store(!cancelled, SeqCst);
        for pass in 1..=2 {
            let result = match resume(&db, &item, &remote) {
                Ok(result) => result,
                Err(error) => {
                    rejected.push((cancelled, retained, pass, error));
                    break;
                }
            };
            assert!(result.error.is_none(), "{result:?}");
            assert_eq!(
                result.status,
                if cancelled {
                    ImportStatus::Unstarred
                } else {
                    ImportStatus::Imported
                }
            );
            let reachable = !cancelled || retained;
            assert_eq!(
                (
                    result.github_starred,
                    result.retained_locally,
                    result.repository_id.as_deref()
                ),
                (!cancelled, reachable, reachable.then_some(REPO_ID))
            );
            assert_eq!(db.query::<String>("SELECT star_github_repository_id FROM inbox_items WHERE item_type='github_repository'"),"42");
            let page = inbox_view::list_inbox(
                &db.path,
                Some(if reachable { "imported" } else { "pending" }),
                None,
                None,
            )
            .unwrap();
            let row = page.items.iter().find(|i| i.id == item).unwrap();
            assert_eq!(
                (
                    row.original_url.as_str(),
                    row.user_note.as_str(),
                    row.sources.len()
                ),
                (CANONICAL_URL, "甲的备注", 2)
            );
            if reachable {
                let sources = library_view::get_library_detail(&db.path, REPO_ID)
                    .unwrap()
                    .capture_sources;
                assert_eq!(sources.len(), 3);
                for id in [&post, &article, &item] {
                    assert!(sources.iter().any(|s| s.id == *id));
                }
            }
        }
        assert_eq!(remote.state.writes.load(SeqCst), 0);
        eprintln!(
            "unbound repeat cancelled={cancelled} retained_before={retained} http={:?}",
            remote.received_since(0)
        );
    }
    assert!(rejected.is_empty(), "合法补同步被拒：{rejected:?}");
}

#[test]
fn explicit_restar_refuses_a_bound_name_change_before_put() {
    const ORIGINAL: &str = "https://github.com/fox/renamed";
    for prior in ["imported", "unstarred"] {
        let db = TestDb::new();
        let item = db.capture(ORIGINAL);
        let initial = Local::new();
        initial.reassign_original_name(false);
        initial.state.starred.store(true, SeqCst);
        assert_eq!(db.run(&item, &initial).status, ImportStatus::Imported);

        // 42 曾换名。确认依据是行上显示的全名，不是恰与最新远端名称相同的原始 URL。
        snapshot(&db, &[repository(REPO_ID, "fox/canonical")]);
        let remote = Local::new();
        if prior == "unstarred" {
            assert_eq!(
                resume(&db, &item, &remote).unwrap().status,
                ImportStatus::Unstarred
            );
        } else {
            snapshot(&db, &[]); // 全量已看到取消，单仓回执仍是 imported。
        }
        let page = inbox_view::list_inbox(&db.path, Some("imported"), None, None).unwrap();
        let row = page.items.iter().find(|r| r.id == item).unwrap();
        assert_eq!(row.original_url, ORIGINAL);
        assert_eq!(row.bound_full_name.as_deref(), Some("fox/canonical"));
        assert_eq!(row.repository_id.as_deref(), Some(REPO_ID));
        assert_eq!(row.star_import_state.as_deref(), Some(prior));
        assert!(!row.github_starred);

        // 查 42 返回新名；查新名的 Star 才会得到 404，误查旧名接手者会得到 204。
        remote.reassign_original_name(true);
        remote.reply_once(BY_ID, 200, r#"["acct","acct:42","fox/renamed"]"#);
        let before = remote.state.calls.load(SeqCst);
        assert_refused(reconcile(
            Action::Star,
            &db.path,
            "acct",
            &item,
            &remote,
            |_| Ok(()),
        ));
        let http = remote.received_since(before);
        assert_eq!(http.first(), Some(&(BY_ID.to_owned(), 200)));
        assert!(http.contains(&("GET /star".to_owned(), 404)));
        assert!(http.iter().all(|(request, _)| request.starts_with("GET ")));
        assert_eq!(remote.state.writes.load(SeqCst), 0);
        assert_eq!(db.query::<String>("SELECT state FROM capture_star_imports WHERE account_id='acct' AND github_repository_id='42'"), prior);
        eprintln!("explicit Star prior={prior} displayed=fox/canonical remote=fox/renamed http={http:?} PUT=0");
    }
}

#[test]
fn legacy_delivery_subpaths_collapsed_to_root_do_not_authorize_remote_actions() {
    for suffix in ["blob/main/docs/guide.md", "blob/main/skills/demo/SKILL.md"] {
        let db = TestDb::new();
        let original = format!("{CANONICAL_URL}/{suffix}");
        let capture = v2_ops::commit_capture_with(
            &db.path,
            &original,
            "旧版投递",
            &v2_ops::CaptureSource {
                platform: "github",
                via: "local_api",
                original_text: None,
            },
        )
        .unwrap();
        assert_eq!(capture.created, 1);
        snapshot(&db, &[repository(REPO_ID, "fox/canonical")]);
        let page = inbox_view::list_inbox(&db.path, Some("pending"), None, None).unwrap();
        assert_eq!(page.items.len(), 1);
        let row = &page.items[0];
        assert_eq!(row.item_type, "github_repository");
        assert_eq!(row.normalized_url, CANONICAL_URL);
        assert_eq!(row.original_url, original);

        let remote = Local::new();
        for action in [Action::Star, Action::Reconcile] {
            assert_refused(reconcile(
                action,
                &db.path,
                "acct",
                &row.id,
                &remote,
                |_| Ok(()),
            ));
        }
        let http = remote.received_since(0);
        assert!(http.is_empty(), "旧投递子路径触发了远端请求：{http:?}");
        assert_eq!(db.query::<i64>("SELECT count(*) FROM inbox_items WHERE star_github_repository_id IS NOT NULL OR repository_id IS NOT NULL"), 0);
        assert_eq!(
            db.query::<i64>("SELECT count(*) FROM capture_star_imports"),
            0
        );
        eprintln!(
            "legacy original={original} normalized={} Star+Reconcile http={http:?}",
            row.normalized_url
        );
    }
}

#[test]
fn bound_rename_uses_the_stable_id_not_the_reclaimed_original_url() {
    let db = TestDb::new();
    let item = db.capture(CANONICAL_URL);
    let remote = Local::new();
    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
    inbox_view::set_inbox_note(&db.path, &item, "保留旧地址").unwrap();
    snapshot(
        &db,
        &[
            repository(REPO_ID, "fox/renamed"),
            repository("acct:43", "fox/canonical"),
        ],
    );
    // 新主 43 未收藏，老仓 42 仍收藏，查错名字必然得到不同的 GET /star 回执。
    remote.reassign_original_name(false);
    assert!(!remote.is_starred("fox/canonical").unwrap());
    let before = remote.state.calls.load(SeqCst);
    let result = resume(&db, &item, &remote).unwrap();
    assert_eq!(
        (
            result.status,
            result.full_name.as_deref(),
            result.repository_id.as_deref()
        ),
        (ImportStatus::Imported, Some("fox/renamed"), Some(REPO_ID))
    );
    let received = remote.received_since(before);
    assert!(received.iter().any(|r| r.0 == BY_ID));
    assert!(received.contains(&("GET /star".to_owned(), 204)));
    assert!(received.iter().all(|r| r.0 == BY_ID || r.0 == "GET /star"));
    let detail = library_view::get_library_detail(&db.path, REPO_ID).unwrap();
    assert!(detail
        .capture_sources
        .iter()
        .any(|s| s.id == item && s.user_note == "保留旧地址" && s.original_url == CANONICAL_URL));
    assert!(library_view::get_library_detail(&db.path, "acct:43")
        .unwrap()
        .capture_sources
        .is_empty());
}
