use super::*;

#[test]
fn the_new_star_step_reports_its_own_progress_and_the_old_step_keeps_the_old_events() {
    let harness = SyncHarness::new();
    standard_library(&harness);
    let (outcome, _) = run_recorded(&harness, &["new1", "new2"], OldRefresh::Normal, false);
    assert!(outcome.is_ok());
    let messages = harness.messages();
    assert_eq!(messages[0], "running|正在抓取新收藏的 README，共 2 个");
    assert!(
        messages[1].starts_with("running|正在抓取新收藏的 README：fox/new"),
        "{messages:?}"
    );
    let old_start = messages
        .iter()
        .position(|text| text == "running|开始检查哪些 README 需要更新")
        .expect("老 README 那一步照旧先报开始");
    assert_eq!(
        messages[old_start + 1],
        "running|正在检查 README，这次要重新抓取 2 个"
    );
    assert!(messages[old_start + 2].starts_with("running|正在抓取 README：fox/old"));
    assert!(
        messages
            .last()
            .unwrap()
            .starts_with("succeeded|README 跟进：看了 "),
        "{messages:?}"
    );
}

#[test]
fn the_new_star_step_fetches_at_most_150_of_the_most_recently_starred_first() {
    let harness = SyncHarness::new();
    let mut created = Vec::new();
    for index in 0..200u32 {
        let id = format!("n{index:03}");
        // 收藏的日子随编号变大（最大 28 日 + 时分用不到：用 index 当分钟拆开）
        let conn = harness.db.open();
        conn.execute(
            "INSERT INTO repositories(id, account_id, owner, name, full_name, html_url, starred_at, sync_status, topics_json)
                 VALUES (?1, 'acct', 'fox', ?1, 'fox/' || ?1, 'https://github.com/fox/' || ?1, ?2, 'active', '[]')",
            rusqlite::params![id, format!("2026-10-05T{:02}:{:02}:00Z", index / 60, index % 60)],
        )
        .expect("仓库应能写入");
        created.push(id);
    }
    let attempted = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
        flow.fetch_new_star_readmes(&created).attempted
    });
    assert_eq!(attempted.len(), 150);
    let mut sorted = attempted.clone();
    sorted.sort();
    assert_eq!(sorted.first().map(String::as_str), Some("n050"));
    assert_eq!(sorted.last().map(String::as_str), Some("n199"));
    assert_eq!(attempted[0], "n199", "最近收藏的最先抓");
}

#[test]
fn the_new_star_step_stops_after_its_own_short_budget_and_the_rest_are_queued_anyway() {
    // 每抓一个假时钟走 10 秒、一批 6 个：第一批做完已经 60 秒，超过新收藏那一步自己的 30 秒时限，不开第二批——
    // 排队不能等：剩下的 6 个没抓 README 就先排了队，README 由第四步补上
    let mut harness = SyncHarness::new();
    harness.fetch_cost_ms = 10_000;
    let ids: Vec<String> = (0..12).map(|index| format!("n{index:02}")).collect();
    for (index, id) in ids.iter().enumerate() {
        harness
            .db
            .repo(id, 1 + index as u32, "2026-10-01T00:00:00Z", None);
    }
    let created: Vec<&str> = ids.iter().map(String::as_str).collect();
    let (outcome, finished) = run_recorded(&harness, &created, OldRefresh::Normal, false);
    assert!(outcome.is_ok());
    // 收藏得最近的 6 个（n06–n11）在排队之前抓到了；别的还没有 README
    assert_eq!(
        harness.entry_starting_with("step3:enqueue"),
        "step3:enqueue (README 已在库里：n06,n07,n08,n09,n10,n11)"
    );
    assert_eq!(harness.db.queued_cards().len(), 12, "12 个新收藏都排上了队");
    // 第四步（老 README 的时限是新的 120 秒）把剩下的 6 个补上：两步合起来更新了 12 个
    assert_eq!(finished, Some((12, true)));
    assert_eq!(harness.db.cached_readmes().len(), 12);
    let step4 = harness.entry_starting_with("step4:refresh-old");
    assert!(
        step4.contains("n06") && step4.contains("n11") && !step4.contains("n05"),
        "第二步抓过的不再抓：{step4}"
    );
}

#[test]
fn the_old_refresh_stops_after_the_real_time_budget_and_leaves_the_rest_for_next_time() {
    // 一批 6 个，每个让假时钟走 50 秒：第一批做完已经 300 秒，超过 120 秒的总时限，不开第二批
    let mut harness = SyncHarness::new();
    harness.fetch_cost_ms = 50_000;
    for index in 0..12 {
        harness
            .db
            .repo(&format!("s{index:02}"), 1, "2026-10-01T00:00:00Z", None);
    }
    let refresh = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
        flow.refresh_other_readmes(&HashSet::new())
    });
    assert_eq!(refresh.attempted.len(), 6);
    assert_eq!(refresh.refreshed, 6);
    assert!(refresh.listed);
    assert_eq!(
        harness.db.cached_readmes().len(),
        6,
        "剩下 6 个留给下一次同步"
    );
    // 下一次同步（时钟重新开始）接着抓剩下的
    harness
        .clock_ms
        .store(0, std::sync::atomic::Ordering::SeqCst);
    let refresh = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
        flow.refresh_other_readmes(&HashSet::new())
    });
    assert_eq!(refresh.attempted.len(), 6);
    assert_eq!(harness.db.cached_readmes().len(), 12);
}

#[test]
fn the_old_step_keeps_its_own_longer_budget_of_two_minutes() {
    // 每抓一个假时钟走 10 秒、一批 6 个：第一批做完是 60 秒——超过新收藏那一步的 30 秒，但没到老 README 的 120 秒：
    // 老 README 这一步还要接着开第二批（要是误用了新收藏的时限，这里就会在 6 个处停下）
    let mut harness = SyncHarness::new();
    harness.fetch_cost_ms = 10_000;
    for index in 0..12 {
        harness
            .db
            .repo(&format!("s{index:02}"), 1, "2026-10-01T00:00:00Z", None);
    }
    let refresh = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
        flow.refresh_other_readmes(&HashSet::new())
    });
    assert_eq!(refresh.attempted.len(), 12);
    assert_eq!(refresh.refreshed, 12);
    assert_eq!(harness.db.cached_readmes().len(), 12);
}

#[test]
fn the_old_refresh_stops_after_five_failures_in_a_row() {
    let mut harness = SyncHarness::new();
    for index in 0..30 {
        let id = format!("s{index:02}");
        harness.db.repo(&id, 1, "2026-10-01T00:00:00Z", None);
        harness.replies.insert(id, FetchReply::Failure);
    }
    let refresh = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
        flow.refresh_other_readmes(&HashSet::new())
    });
    assert_eq!(
        refresh.attempted.len(),
        6,
        "第一批 6 个都失败：连续失败够 5 个，不开第二批"
    );
    assert_eq!(refresh.refreshed, 0);
    assert!(refresh.listed);
    assert!(harness.db.cached_readmes().is_empty());
}

#[test]
fn a_fetched_readme_with_the_same_hash_only_moves_the_check_time_and_a_changed_one_is_saved() {
    let harness = SyncHarness::new();
    harness.db.repo(
        "same",
        1,
        "2026-10-01T00:00:00Z",
        Some(("原来的内容", "hash-same", "2026-01-01T00:00:00Z")),
    );
    harness.db.repo(
        "changed",
        1,
        "2026-10-01T00:00:00Z",
        Some(("原来的内容", "hash-before", "2026-01-01T00:00:00Z")),
    );
    let refresh = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
        flow.refresh_other_readmes(&HashSet::new())
    });
    assert_eq!(refresh.refreshed, 2);
    let raw = |id: &str| {
        harness.db.text(&format!(
            "SELECT raw_markdown FROM repo_readmes WHERE repo_id = '{id}'"
        ))
    };
    let fetched_at = |id: &str| {
        harness.db.text(&format!(
            "SELECT fetched_at FROM repo_readmes WHERE repo_id = '{id}'"
        ))
    };
    assert_eq!(
        raw("same").as_deref(),
        Some("原来的内容"),
        "内容没变：不整份重写"
    );
    assert_eq!(fetched_at("same").as_deref(), Some("2026-10-05T08:00:00Z"));
    assert_eq!(raw("changed").as_deref(), Some("# changed 的新 README"));
    assert_eq!(
        harness
            .db
            .text("SELECT content_hash FROM repo_readmes WHERE repo_id = 'changed'")
            .as_deref(),
        Some("hash-changed")
    );
}

#[test]
fn if_the_repositories_cannot_be_listed_the_old_step_reports_it_and_asks_for_no_follow_up() {
    let harness = SyncHarness::new();
    let unavailable = tempfile::tempdir_in(&harness.db.dir).unwrap();
    let storage = AppStorage::for_test(unavailable.path().join("x.sqlite3"));
    unavailable.close().unwrap();
    let emit = |event: TaskProgressEvent| harness.events.lock().unwrap().push(event);
    let fetch = |repo_id: &str, full_name: &str| harness.fetch(repo_id, full_name);
    let now = || harness.now();
    let flow = PostSyncFlow {
        on_scenarios_changed: &mut || {},
        storage: &storage,
        account_id: "acct",
        emit: &emit,
        fetch: &fetch,
        now: &now,
        new_star_limits: readme_follow::FetchLimits::for_new_stars(),
        limits: readme_follow::FetchLimits::for_sync(),
    };
    let refresh = flow.refresh_stale_readmes(ReadmeScope::Stale {
        skip: &HashSet::new(),
    });
    assert!(!refresh.listed);
    assert_eq!(refresh.refreshed, 0);
    assert_eq!(
        harness.messages(),
        vec![
            "running|开始检查哪些 README 需要更新".to_owned(),
            "running|README 跟进没能列出要检查的仓库".to_owned()
        ]
    );
    // 新收藏那一步列不出来：当作没有要抓的，不报错、不发事件（排队不受影响）
    let refresh = flow.refresh_stale_readmes(ReadmeScope::NewStars(&["x".to_owned()]));
    assert!(refresh.attempted.is_empty() && refresh.listed);
    assert_eq!(harness.messages().len(), 2);
}

#[test]
fn two_refreshes_are_merged_for_the_follow_up() {
    let merged = ReadmeRefresh {
        refreshed: 2,
        listed: true,
        attempted: vec!["a".to_owned(), "b".to_owned()],
    }
    .then(ReadmeRefresh {
        refreshed: 3,
        listed: false,
        attempted: vec!["c".to_owned()],
    });
    assert_eq!(merged.refreshed, 5);
    assert!(
        !merged.listed,
        "有没有列出仓库看后一次（第四步列的是全部仓库）"
    );
    assert_eq!(merged.attempted, vec!["a", "b", "c"]);
    let nothing = ReadmeRefresh::nothing();
    assert!(nothing.listed && nothing.refreshed == 0 && nothing.attempted.is_empty());
}

#[test]
fn held_back_repos_are_mentioned_in_the_log_and_nothing_is_said_when_there_are_none() {
    let mut report = readme_follow::FollowReport::default();
    assert_eq!(held_back_log_line(&report), None);
    report.held_back = 3;
    let line = held_back_log_line(&report).expect("有被拦下的就该说一声");
    assert!(line.contains('3') && line.contains("24 小时"), "{line}");
}
