use super::*;

#[test]
fn the_batch_stops_after_five_failures_before_anything_has_worked() {
    // 还没成功过：连内容问题也按 5 个算——配置错了（比如模型名写错、网关回 400）不能把几百个仓库一个个试完
    let mut breaker = BatchBreaker::default();
    let own = "OpenAI 接口请求失败（HTTP 400）：Content Exists Risk";
    for _ in 0..4 {
        assert_eq!(breaker.failed(own, false), None);
    }
    assert_eq!(breaker.failed(own, false), Some(BATCH_STOP_AFTER_FAILURES));
}

#[test]
fn once_a_repository_worked_its_own_problems_need_twenty_in_a_row() {
    let mut breaker = BatchBreaker::default();
    let own = "OpenAI 接口请求失败（HTTP 400）：Content Exists Risk";
    for _ in 0..19 {
        assert_eq!(breaker.failed(own, true), None);
    }
    assert_eq!(
        breaker.failed(own, true),
        Some(BATCH_STOP_AFTER_OWN_FAILURES)
    );
    // 成功一次就全部清零
    let mut breaker = BatchBreaker::default();
    for _ in 0..19 {
        assert_eq!(breaker.failed(own, true), None);
    }
    breaker.succeeded();
    for _ in 0..19 {
        assert_eq!(breaker.failed(own, true), None);
    }
}

#[test]
fn engine_failures_still_stop_the_batch_after_a_success() {
    // 成功过之后密钥被撤销 / 额度没了 / 断网：连着 5 个就停
    let mut breaker = BatchBreaker::default();
    let engine = "OpenAI 接口请求失败（HTTP 401）：API Key 无效或权限不足";
    for _ in 0..4 {
        assert_eq!(breaker.failed(engine, true), None);
    }
    assert_eq!(
        breaker.failed(engine, true),
        Some(BATCH_STOP_AFTER_FAILURES)
    );
    // 夹着零星的内容问题不影响计数，也不会把引擎故障的计数清零
    let mut breaker = BatchBreaker::default();
    let own = "OpenAI 接口请求失败（HTTP 400）：Content Exists Risk";
    for _ in 0..4 {
        assert_eq!(breaker.failed(engine, true), None);
        assert_eq!(breaker.failed(own, true), None);
    }
    assert_eq!(
        breaker.failed(engine, true),
        Some(BATCH_STOP_AFTER_FAILURES)
    );
}
