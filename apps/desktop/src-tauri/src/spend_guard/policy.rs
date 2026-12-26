use crate::jobs::QueueControl;

pub(crate) const GLOBAL: &str = "AI 额度：已开启「暂停全部付费 AI」，没有发出新请求。要恢复请到「设置 → 额度与自动整理」点「恢复付费 AI 权限」。";
pub(crate) const GLOBAL_PROBE: &str = "AI 额度：已开启「暂停全部付费 AI」，连接测试也已暂停。请先到「设置 → 额度与自动整理」恢复付费 AI 权限后再测试。";
pub(crate) const UNCERTAIN: &str = "AI 额度：当前无法确认额度与授权状态，为安全起见没有发出付费请求。请重新打开应用，或到「设置 → 额度与自动整理」检查设置。";
pub(super) const ZERO: &str = "AI 额度：按需 AI 额度当前为 0，本次未调用 AI，按本地结果展示。要开启请到「设置 → 额度与自动整理」设置「按需 AI 额度」。";

pub(super) fn cap(limit: u64) -> u64 {
    super::SOLVE_RERANK_DAILY_TOKENS.min(limit / 2)
}

pub(super) fn authorize(
    control: &QueueControl,
    scope: &str,
    used: u64,
    reserved: u64,
    rerank: u64,
    need: u64,
) -> Result<(), String> {
    if control.pause_all_paid_ai {
        return Err(if scope == "probe" {
            GLOBAL_PROBE
        } else {
            GLOBAL
        }
        .into());
    }
    if scope == "probe" {
        return Ok(());
    }
    if !matches!(scope, "solve-rerank" | "read" | "search") {
        return Err(UNCERTAIN.into());
    }
    let limit = control.on_demand_daily_budget_tokens;
    if limit == 0 {
        return Err(ZERO.into());
    }
    if control.confirmed_on_demand_budget() == 0 {
        if limit >= 20_000 {
            return Err(UNCERTAIN.into());
        }
        return Err(
            "AI 额度：旧按需额度不足 2 万 token，请到「设置 → 额度与自动整理」重新确认按需额度。"
                .into(),
        );
    }
    if need > limit.saturating_sub(used.saturating_add(reserved))
        || used.saturating_add(reserved) > limit
    {
        return Err(format!("AI 额度：最近 24 小时按需已用 {used}，已预留 {reserved}。本次需预留约 {need}，会超过 {limit} token 的上限，暂未发送。请稍后再试，或到「设置 → 额度与自动整理」调整按需额度。"));
    }
    let cap = cap(limit);
    let remaining = cap.saturating_sub(rerank);
    if scope == "solve-rerank" && (need > remaining || rerank > cap) {
        return Err(format!("AI 额度：本次需预留约 {need} token，超过精选剩余额度 {remaining} token，按本地排序展示。"));
    }
    Ok(())
}
