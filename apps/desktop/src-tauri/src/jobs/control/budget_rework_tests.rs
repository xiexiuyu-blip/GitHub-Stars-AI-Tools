use super::*;
use crate::{
    jobs,
    spend_guard::{self, testing::Dir},
};

#[test]
fn new_budget_boundaries_preserve_the_old_file_on_rejection() {
    let dir = Dir::new();
    let path = jobs::queue_control_path(dir.path());
    dir.control(r#"{"dailyBudgetTokens":600000,"paused":true,"otherKey":"keep"}"#);
    for limit in [0, 20_000, 20_001, 100_000, 300_000, 1_000_000, 2_000_000] {
        set_on_demand_budget(&path, limit).unwrap();
        let before = fs::read(&path).unwrap();
        for invalid in [1, 3999, 4000, 19_999, 2_000_001, u64::MAX] {
            assert!(set_on_demand_budget(&path, invalid).is_err(), "{invalid}");
            assert_eq!(fs::read(&path).unwrap(), before);
        }
        let actual = with_paid_control(&path, |c| Ok(c.clone())).unwrap();
        assert_eq!(
            (
                actual.on_demand_daily_budget_tokens,
                actual.daily_budget_tokens,
                actual.paused
            ),
            (limit, 600_000, true)
        );
        assert_eq!(load_object(&path).unwrap()["otherKey"], "keep");
    }
}

#[test]
fn legacy_low_budget_needs_confirmation_but_does_not_disable_background_or_settings() {
    let dir = Dir::new();
    let _scope = dir.use_in_this_thread();
    let path = jobs::queue_control_path(dir.path());
    for old in [4_000, 19_999] {
        dir.control(&format!(
            r#"{{"onDemandDailyBudgetTokens":{old},"dailyBudgetTokens":100000}}"#
        ));
        let before = fs::read(&path).unwrap();
        assert!(spend_guard::solve_rerank(|| spend_guard::check_before_request("测")).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(
            spend_guard::ledger::snapshot(dir.path())
                .unwrap()
                .on_demand_limit,
            old
        );
        assert_eq!(
            with_paid_control(&path, |c| Ok(c.confirmed_on_demand_budget())).unwrap(),
            0
        );
        {
            let _background = spend_guard::check_before_request("后台替身").unwrap();
            spend_guard::before_send().unwrap();
            spend_guard::record_after_request("fixture", "fixture", "后台替身", "", Some((7, 3)))
                .unwrap();
        }
        jobs::set_daily_budget(&path, 200_000).unwrap();
        set_all_paid_paused(&path, true).unwrap();
        assert!(jobs::read_control(&path).pause_all_paid_ai);
        assert_eq!(jobs::read_control(&path).on_demand_daily_budget_tokens, old);
        set_on_demand_budget(&path, 0).unwrap();
        assert_eq!(jobs::read_control(&path).on_demand_daily_budget_tokens, 0);
        dir.control(&format!(
            r#"{{"onDemandDailyBudgetTokens":{old},"dailyBudgetTokens":200000}}"#
        ));
        set_on_demand_budget(&path, 20_000).unwrap();
        assert_eq!(
            with_paid_control(&path, |c| Ok(c.daily_budget_tokens)).unwrap(),
            200_000
        );
    }
}

#[test]
fn rerank_5904_input_sends_once_5905_and_6000_never_send_at_20000() {
    let dir = Dir::new();
    let _scope = dir.use_in_this_thread();
    let control = jobs::queue_control_path(dir.path());
    set_on_demand_budget(&control, 20_000).unwrap();
    jobs::set_paused(&control, true).unwrap();
    let mut sent = 0;
    for input in [5905, 6000, 5904] {
        let prompt = "测".repeat(input);
        assert_eq!(spend_guard::estimate_tokens(&prompt), input as u64);
        let call = spend_guard::solve_rerank(|| {
            let _permit = spend_guard::check_before_request(&prompt)?;
            spend_guard::before_send()?;
            sent += 1;
            spend_guard::record_after_request("fixture", "fixture", &prompt, "", Some((700, 300)))
        });
        assert_eq!(call.is_ok(), input == 5904);
    }
    assert_eq!(sent, 1);
    assert_eq!(
        spend_guard::ledger::snapshot(dir.path())
            .unwrap()
            .on_demand_used,
        1000
    );
}

#[test]
fn malformed_setting_is_not_repaired_by_saving_a_different_field() {
    let dir = Dir::new();
    let path = jobs::queue_control_path(dir.path());
    for invalid in ["null", "-1", "3999", "20000.1", "\"\"", "2000001"] {
        dir.control(&format!(
            r#"{{"onDemandDailyBudgetTokens":{invalid},"paused":false}}"#
        ));
        let original = fs::read(&path).unwrap();
        assert!(with_paid_control(&path, |_| Ok(())).is_err());
        assert!(jobs::set_daily_budget(&path, 0).is_err());
        assert!(set_on_demand_budget(&path, 100_000).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}
