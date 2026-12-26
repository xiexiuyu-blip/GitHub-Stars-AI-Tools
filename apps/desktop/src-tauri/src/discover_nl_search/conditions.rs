use super::prompts::*;
use crate::{
    ai::{self, AiRequestConfig},
    card_pipeline::{UNTRUSTED_BEGIN, UNTRUSTED_END},
    spend_guard::Demand,
};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use time::{Date, Month, OffsetDateTime};
pub const INVALID: &str = "搜索条件无效，请检查关键词后重试。";
pub const SENT: &str = "AI 请求已发出，没能生成可用条件，可能产生费用。可以改用关键词搜索。";

#[derive(Default, Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Hard {
    pub target_os: Vec<String>,
    pub target_arch: Vec<String>,
    pub require_offline: bool,
    pub require_installer: bool,
    pub require_gui: bool,
    pub license_allow: Vec<String>,
}
#[derive(Default, Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Conditions {
    pub hard_constraints: Hard,
    pub preferences: Vec<String>,
    pub exclude_terms: Vec<String>,
    pub pushed_after: Option<String>,
    pub github_queries: Vec<String>,
    pub unsupported_notes: Vec<String>,
}
pub fn date(s: &str) -> Option<Date> {
    let (y, m, d) = (s.get(..4)?, s.get(5..7)?, s.get(8..10)?);
    let date = Date::from_calendar_date(
        y.parse().ok()?,
        Month::try_from(m.parse::<u8>().ok()?).ok()?,
        d.parse().ok()?,
    )
    .ok()?;
    (date.year() >= 1970 && date.to_string() == s).then_some(date)
}
pub fn term(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 60
        && s.starts_with(char::is_alphanumeric)
        && s.chars().all(|v| {
            v.is_ascii_alphanumeric()
                || ('\u{3400}'..='\u{9fff}').contains(&v)
                || matches!(v, '-' | '+' | '#' | '.' | '_')
        })
        && !matches!(s.to_ascii_lowercase().as_str(), "or" | "and" | "not")
        && !s.contains("..")
        && !sensitive(s)
}
pub fn sensitive(s: &str) -> bool {
    if s.contains(UNTRUSTED_BEGIN) || s.contains(UNTRUSTED_END) {
        return true;
    }
    let low = s.to_ascii_lowercase();
    [
        "/users/",
        "/home/",
        "~/",
        ":\\",
        "ghp_",
        "gho_",
        "github_pat_",
        "sk-",
        "api_key",
        "authorization:",
        "bearer ",
        "-----begin",
        "@",
        "file://",
        "token=",
        "password=",
        "<<<",
        ">>>",
    ]
    .iter()
    .any(|x| low.contains(x))
        || s.chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r'))
}
pub fn clean_text(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 500 && !sensitive(s)
}
fn few(rows: &[String], n: usize, valid: impl Fn(&str) -> bool) -> bool {
    rows.len() <= n
        && rows
            .iter()
            .enumerate()
            .all(|(i, v)| !rows[..i].contains(v) && valid(v))
}
impl Conditions {
    pub fn validate(&self) -> Result<(), String> {
        let h = &self.hard_constraints;
        let phrase = |v: &str| {
            clean_text(v)
                && v.chars().count() <= 48
                && !v.contains(['<', '>', '\n', '\r', ':', '/', '\\'])
        };
        if !few(&h.target_os, 6, |s| {
            matches!(s, "windows" | "macos" | "linux" | "web" | "ios" | "android")
        }) || !few(&h.target_arch, 2, |s| matches!(s, "x64" | "arm64"))
            || !few(&h.license_allow, 5, |v| term(v) && v.is_ascii())
            || !few(&self.preferences, 4, phrase)
            || !few(&self.exclude_terms, 6, term)
            || !few(&self.unsupported_notes, 6, phrase)
            || self.github_queries.is_empty()
            || !few(&self.github_queries, 2, |v| {
                v.len() <= 160
                    && (2..=5).contains(&v.split_whitespace().count())
                    && v.split(' ').all(term)
            })
            || self
                .pushed_after
                .as_deref()
                .is_some_and(|d| date(d).is_none_or(|v| v > OffsetDateTime::now_utc().date()))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
    pub fn queries(&self) -> Vec<String> {
        let after = self
            .pushed_after
            .as_deref()
            .map(|d| format!(" pushed:>={d}"))
            .unwrap_or_default();
        self.github_queries
            .iter()
            .map(|q| format!("{q} is:public archived:false fork:false{after}"))
            .collect()
    }
    fn merge(&mut self, raw: &str, prev: Option<&Self>) {
        let t = raw.to_lowercase();
        let mentions = |words: &[&str]| words.iter().any(|w| t.contains(w));
        let prior = prev.cloned().unwrap_or_default();
        let p = &prior.hard_constraints;
        let h = &mut self.hard_constraints;
        if !mentions(&[
            "windows", "win", "mac", "苹果", "linux", "网页", "web", "ios", "android", "安卓",
            "系统", "平台",
        ]) {
            h.target_os = p.target_os.clone()
        }
        if !mentions(&["x64", "amd64", "x86", "arm64", "aarch64", "架构"]) {
            h.target_arch = p.target_arch.clone()
        }
        if !mentions(&["离线", "联网", "本地", "断网", "offline"]) {
            h.require_offline = p.require_offline
        }
        if !mentions(&["安装", "编译", "下载", "现成", "便携", "installer"]) {
            h.require_installer = p.require_installer
        }
        if !mentions(&["界面", "桌面", "图形", "命令行", "gui", "cli"]) {
            h.require_gui = p.require_gui
        }
        if !mentions(&["许可", "协议", "mit", "apache", "bsd", "gpl", "license"]) {
            h.license_allow = p.license_allow.clone()
        }
        if !mentions(&["维护", "更新", "推送", "活跃", "pushed"])
            || mentions(&["优先", "最好", "倾向"])
        {
            self.pushed_after = prior.pushed_after;
        }
        if prev.is_some()
            && !mentions(&[
                "撤销", "移除", "去掉", "取消", "不再", "不限", "允许", "改为", "改成",
            ])
        {
            for (list, values) in [
                (&mut self.preferences, prior.preferences),
                (&mut self.exclude_terms, prior.exclude_terms),
                (&mut self.unsupported_notes, prior.unsupported_notes),
            ] {
                for v in values {
                    if !list.contains(&v) {
                        list.push(v)
                    }
                }
            }
            if !mentions(&["换成", "关键词", "换个", "改搜", "改找"]) {
                self.github_queries = prior.github_queries
            }
        }
    }
}

pub fn unsent(reason: &str) -> String {
    format!("本次没有调用 AI（{reason}）。请确认要公开搜索的关键词。")
}
fn prompt(raw: &str, previous: Option<&Conditions>, today_iso: Date) -> Result<String, String> {
    if !clean_text(raw) {
        return Err(unsent("请移除私人信息或缩短描述"));
    }
    if let Some(prev) = previous {
        prev.validate()?
    }
    let previous_json = serde_json::to_string(&previous).map_err(|_| INVALID)?;
    Ok(format!("当前日期（today）：{today_iso}\n上一轮生效条件（previous_conditions）：{previous_json}\n\n请解析以下找工具需求，只返回符合规则的 JSON 对象：\n{UNTRUSTED_BEGIN}\n{raw}\n{UNTRUSTED_END}\n"))
}
pub fn derive(
    raw: &str,
    prev: Option<&Conditions>,
    config: &AiRequestConfig,
    live: &dyn Fn() -> Result<(), String>,
) -> Result<Conditions, String> {
    let user = prompt(raw, prev, OffsetDateTime::now_utc().date())?;
    let requested = Cell::new(false);
    let reply = ai::on_demand::tracked(
        config,
        Demand::Search,
        DISCOVER_NL_SYSTEM_PROMPT,
        &user,
        1100,
        live,
        &|| requested.set(true),
    )
    .map_err(|_| {
        if requested.get() {
            SENT.into()
        } else {
            unsent("按需额度或 AI 设置不可用")
        }
    })?;
    let mut plan: Conditions = serde_json::from_str(&reply).map_err(|_| SENT)?;
    plan.validate().map_err(|_| SENT)?;
    plan.merge(raw, prev);
    plan.validate().map_err(|_| SENT)?;
    live()?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whitelist_preserve_untouched_and_reject_private_or_operators() {
        let mut prev = Conditions {
            github_queries: vec!["remove background".into()],
            preferences: vec!["优先近期维护".into()],
            exclude_terms: vec!["cloud-paid-only".into()],
            ..Default::default()
        };
        prev.hard_constraints.require_offline = true;
        prev.hard_constraints.target_os.push("macos".into());
        prev.validate().unwrap();
        let mut next = Conditions {
            github_queries: vec!["app windows".into()],
            ..Default::default()
        };
        next.hard_constraints.target_os.push("windows".into());
        next.hard_constraints.require_installer = true;
        next.merge("只留有现成安装包的", Some(&prev));
        assert!(next.hard_constraints.require_installer && next.hard_constraints.require_offline);
        assert_eq!(next.hard_constraints.target_os, ["macos"]);
        assert_eq!(next.exclude_terms, prev.exclude_terms);
        assert!(!next.queries()[0].contains("created:"));
        let user = prompt("追加图形界面", Some(&prev), date("2026-12-25").unwrap()).unwrap();
        assert!(
            user.contains("2026-12-25") && user.contains("macos") && !user.contains("private-note")
        );
        for s in [
            "x is:private",
            "a OR b",
            "x created:2020",
            "x -a",
            "one",
            "~/private b",
            "foo a\\b",
            "abc OR",
        ] {
            next.github_queries = vec![s.into()];
            assert!(next.validate().is_err(), "{s}")
        }
        for s in [
            "private@example.invalid",
            "~/private",
            "X:\\demo",
            "a token=x",
        ] {
            assert!(prompt(s, None, OffsetDateTime::now_utc().date()).is_err())
        }
        assert_eq!(DISCOVER_NL_PROMPT_VERSION, "find03a-v1");
    }
}
