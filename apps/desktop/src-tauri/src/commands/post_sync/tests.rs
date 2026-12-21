mod fixture;
mod refresh;

use super::*;
use fixture::*;

#[test]
fn sync_scenario_change_is_visible_before_old_readmes_and_only_notified_on_membership_change() {
    let harness = SyncHarness::new();
    harness.db.repo("new", 1, "2026-10-01T00:00:00Z", None);
    let db = harness.db.open();
    db.execute("UPDATE repositories SET description = '小红书'", [])
        .unwrap();
    let (outcome, _) = run_recorded(&harness, &["new"], OldRefresh::Normal, false);
    assert!(outcome.is_ok());
    let count = || {
        db.query_row(
            "SELECT count(*) FROM entity_scenarios WHERE entity_id = 'new'",
            [],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
    };
    let notifications = || {
        harness
            .timeline()
            .iter()
            .filter(|line| line.as_str() == "sync-scenarios-changed")
            .count()
    };
    assert_eq!(count(), 1);
    assert_eq!(notifications(), 1);
    let change = harness.position("sync-scenarios-changed");
    assert!(harness.position("step3:classify") < change);
    assert!(change < harness.position(&harness.entry_starting_with("step4:refresh-old")));
    harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
        let ids = ["new".to_owned()];
        flow.classify_new_stars(&[]);
        flow.classify_new_stars(&ids);
        db.execute("UPDATE entity_scenarios SET confidence = 0.1", [])
            .unwrap();
        flow.classify_new_stars(&ids);
        assert_eq!(notifications(), 1, "重复命中或只改置信度不刷新");
        db.execute("UPDATE repositories SET description = ''", [])
            .unwrap();
        flow.classify_new_stars(&ids);
        assert_eq!(count(), 0);
        assert_eq!(notifications(), 2, "归类被移除也要刷新");
        db.execute_batch(
            "UPDATE repositories SET description = '小红书';
                 CREATE TRIGGER reject_link BEFORE INSERT ON entity_scenarios
                 BEGIN SELECT RAISE(ABORT, '测试回滚'); END;",
        )
        .unwrap();
        flow.classify_new_stars(&ids);
        assert_eq!(count(), 0);
        assert_eq!(notifications(), 2, "事务未提交不刷新");
    });
}

#[test]
fn new_stars_get_their_readme_first_then_are_queued_and_the_old_readmes_are_refreshed_last() {
    let harness = SyncHarness::new();
    standard_library(&harness);
    let (outcome, finished) = run_recorded(&harness, &["new1", "new2"], OldRefresh::Normal, false);
    assert!(outcome.is_ok());
    let step2 = harness.position("step2:fetch-new-star-readmes");
    // 排队的那一刻库里有：原来就缓存着的（fresh、old-stale）和刚抓到的 new1、new2；还没抓的 old-nocache 不在
    let enqueue = harness.position("step3:enqueue (README 已在库里：fresh,new1,new2,old-stale)");
    let classify = harness.position("step3:classify");
    let step4 = harness.position("step4:refresh-old (跳过 [\"new1\", \"new2\"])");
    let finish = harness.position("step5:finish");
    // 五步的顺序
    assert!(step2 < enqueue && enqueue < classify && classify < step4 && step4 < finish);
    assert_eq!(finish, harness.timeline().len() - 1, "收尾最后做");
    // 新收藏的 README 在入队之前抓到、存进了库（排队那一步看到它们已经在库里）
    for id in ["new1", "new2"] {
        let at = harness.position(&format!("fetch:{id}"));
        assert!(step2 < at && at < enqueue, "{id} 的 README 要在入队之前抓");
    }
    // 老 README 的刷新在入队、归类之后；老的抓的是过期的和没缓存的，不含新鲜的和已经抓过的新收藏
    for id in ["old-stale", "old-nocache"] {
        assert!(harness.position(&format!("fetch:{id}")) > classify, "{id}");
    }
    let fetched: Vec<String> = harness
        .timeline()
        .into_iter()
        .filter(|line| line.starts_with("fetch:"))
        .collect();
    assert_eq!(fetched.len(), 4, "{fetched:?}：每个只抓一次，新鲜的不抓");
    assert!(!fetched.contains(&"fetch:fresh".to_owned()));
    // 新收藏已经排了队（优先级 3），而且是带着 README 排的
    assert_eq!(
        harness.db.queued_cards(),
        vec![("new1".to_owned(), 3), ("new2".to_owned(), 3)]
    );
    // 两次抓取的更新数合起来给收尾：2 个新的 + 2 个老的
    assert_eq!(finished, Some((4, true)));
    let check = jobs::read_control(&jobs::queue_control_path(&harness.db.path))
        .last_readme_check
        .expect("收尾要记下这次检查");
    assert_eq!(check.refreshed, 4);
}

#[test]
fn what_the_new_star_step_already_tried_is_not_fetched_again_even_when_github_had_no_readme() {
    // new2 在 GitHub 上没有 README（404）：它仍然「没有缓存」，不排除的话第四步会把它排在最前面再抓一遍
    let harness = SyncHarness::new().reply("new2", FetchReply::Missing);
    standard_library(&harness);
    let (outcome, finished) = run_recorded(&harness, &["new1", "new2"], OldRefresh::Normal, false);
    assert!(outcome.is_ok());
    let fetched = harness.timeline();
    assert_eq!(
        fetched.iter().filter(|line| *line == "fetch:new2").count(),
        1,
        "{fetched:?}"
    );
    assert_eq!(
        fetched.iter().filter(|line| *line == "fetch:new1").count(),
        1
    );
    assert_eq!(
        harness.db.cached_readmes(),
        vec!["fresh", "new1", "old-nocache", "old-stale"]
    );
    assert_eq!(finished, Some((3, true)), "new2 没有 README，不算更新");
    // 没有 README 的新收藏照样排了队
    assert_eq!(harness.db.queued_cards().len(), 2);
}

#[test]
fn a_failure_while_fetching_new_readmes_does_not_keep_the_new_stars_out_of_the_queue() {
    // 新收藏的 README 全抓不到（断网）：照样排队、归类，之后老 README 的刷新也因为连续失败很快停下
    let mut harness = SyncHarness::new();
    for id in ["new1", "new2", "old-stale", "old-nocache"] {
        harness = harness.reply(id, FetchReply::Failure);
    }
    standard_library(&harness);
    let (outcome, finished) = run_recorded(&harness, &["new1", "new2"], OldRefresh::Normal, false);
    assert!(outcome.is_ok());
    assert_eq!(
        harness.db.queued_cards(),
        vec![("new1".to_owned(), 3), ("new2".to_owned(), 3)]
    );
    assert_eq!(finished, Some((0, true)));
    assert!(
        harness.position("step5:finish")
            > harness.position("step4:refresh-old (跳过 [\"new1\", \"new2\"])")
    );
}

#[test]
fn if_refreshing_the_old_readmes_blows_up_the_new_stars_are_already_queued() {
    let harness = SyncHarness::new();
    standard_library(&harness);
    let (outcome, finished) = run_recorded(&harness, &["new1", "new2"], OldRefresh::Panics, false);
    // 第四步 panic 一路传出来（不吞），但新收藏已经排上队了，规则归类也做完了
    assert!(outcome.is_err());
    assert_eq!(finished, None);
    assert_eq!(
        harness.db.queued_cards(),
        vec![("new1".to_owned(), 3), ("new2".to_owned(), 3)],
        "同步到一半出事，新收藏也不会丢"
    );
    assert!(harness.timeline().contains(&"step3:classify".to_owned()));
    assert!(!harness.timeline().contains(&"step5:finish".to_owned()));
}

#[test]
fn if_the_old_refresh_returns_early_the_new_stars_are_queued_and_the_check_is_reported_unfinished()
{
    let harness = SyncHarness::new();
    standard_library(&harness);
    let (outcome, finished) = run_recorded(
        &harness,
        &["new1", "new2"],
        OldRefresh::ReturnsIncomplete,
        false,
    );
    assert!(outcome.is_ok());
    assert_eq!(harness.db.queued_cards().len(), 2);
    // 两次抓取合起来：更新数是新收藏那一步的 2 个，「有没有列出」看后一步
    assert_eq!(finished, Some((2, false)));
    assert_eq!(
        harness.messages().last().map(String::as_str),
        Some("failed|README 跟进：这次检查没完成")
    );
}

#[test]
fn a_panic_while_fetching_new_readmes_does_not_stop_the_queueing_or_the_rest() {
    let harness = SyncHarness::new();
    standard_library(&harness);
    let (outcome, finished) = run_recorded(&harness, &["new1", "new2"], OldRefresh::Normal, true);
    assert!(outcome.is_ok(), "第二步的意外被拦在里面，不影响后面");
    assert_eq!(
        harness.db.queued_cards(),
        vec![("new1".to_owned(), 3), ("new2".to_owned(), 3)]
    );
    assert!(harness.timeline().contains(&"step3:classify".to_owned()));
    // 第二步没抓成，第四步不知道它们抓过没有（没有排除名单）：新收藏当「没有缓存」的老仓库一起抓
    assert_eq!(finished.map(|(_, listed)| listed), Some(true));
    assert!(harness.db.cached_readmes().contains(&"new1".to_owned()));
}

#[test]
fn with_no_new_stars_only_the_old_readmes_are_refreshed() {
    let harness = SyncHarness::new();
    standard_library(&harness);
    let (outcome, finished) = run_recorded(&harness, &[], OldRefresh::Normal, false);
    assert!(outcome.is_ok());
    assert_eq!(
        finished,
        Some((4, true)),
        "过期的、没缓存的，加上没有被排除的 new1 / new2（它们这次不算新收藏）"
    );
    let fetched: Vec<String> = harness
        .timeline()
        .into_iter()
        .filter(|line| line.starts_with("fetch:"))
        .collect();
    assert_eq!(fetched.len(), 4);
    assert!(
        harness.db.queued_cards().is_empty(),
        "没有新收藏就什么也不排"
    );
    // 第二步没有任何事件，第四步的事件和以前一模一样
    let messages = harness.messages();
    assert!(
        !messages.iter().any(|text| text.contains("新收藏")),
        "{messages:?}"
    );
    assert_eq!(messages[0], "running|开始检查哪些 README 需要更新");
    assert_eq!(messages[1], "running|正在检查 README，这次要重新抓取 4 个");
}

#[test]
fn the_orchestration_is_fetch_new_then_enqueue_then_classify_then_refresh_old_then_finish() {
    let mut steps = OrderOnly::default();
    run_post_sync_steps(&mut steps, &["a".to_owned(), "b".to_owned()]);
    assert_eq!(
        steps.calls,
        vec![
            r#"fetch-new ["a", "b"]"#,
            r#"enqueue ["a", "b"]"#,
            r#"classify ["a", "b"]"#,
            "refresh-old",
            "finish"
        ]
    );
    assert_eq!(steps.skip_seen, vec!["x", "y"], "第二步抓过的传给第四步");
    assert_eq!(
        steps.finished_with,
        Some((
            7,
            true,
            vec!["x".to_owned(), "y".to_owned(), "z".to_owned()]
        )),
        "两次抓取合起来给收尾"
    );
}
