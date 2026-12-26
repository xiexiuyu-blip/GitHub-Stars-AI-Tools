use super::*;
use crate::discover_nl_search::conditions::{clean_text, term};
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub keywords: Vec<String>,
    pub language: String,
    pub target_os: String,
    pub form_hint: String,
    pub pushed_within_days: u32,
    pub exclude_keywords: Vec<String>,
}
impl Rules {
    pub(super) fn validate(&self) -> Result<(), String> {
        if self.keywords.is_empty()
            && self.language.is_empty()
            && self.target_os.is_empty()
            && self.form_hint.is_empty()
            && self.pushed_within_days == 0
            && self.exclude_keywords.is_empty()
        {
            return Err("请至少填写一个关键词或筛选条件".into());
        }
        if self.keywords.len() > 4
            || !self.keywords.iter().all(|v| term(v) && v.len() <= 40)
            || !matches!(
                self.language.as_str(),
                "" | "python" | "typescript" | "rust" | "go" | "swift"
            )
            || !matches!(
                self.target_os.as_str(),
                "" | "macos" | "windows" | "linux" | "web"
            )
            || !matches!(
                self.form_hint.as_str(),
                "" | "app" | "cli" | "skill" | "mcp" | "library"
            )
            || !matches!(self.pushed_within_days, 0 | 7 | 30 | 90 | 180 | 365)
            || self.exclude_keywords.len() > 5
            || !self
                .exclude_keywords
                .iter()
                .all(|v| term(v) && v.len() <= 24 && v.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }
    pub fn query(&self, at: i64) -> Result<String, String> {
        self.validate()?;
        let mut q = self.keywords.join(" ");
        for item in [&self.target_os, &self.form_hint] {
            if !item.is_empty() {
                q.push(' ');
                q.push_str(item)
            }
        }
        if !self.language.is_empty() {
            q.push_str(&format!(" language:{}", self.language))
        }
        if self.pushed_within_days > 0 {
            q.push_str(&format!(
                " pushed:>={}",
                crate::web_fetch::since_date(at, self.pushed_within_days as i64)?
            ))
        }
        if q.trim().is_empty() {
            q.push_str("stars:>0")
        }
        Ok(format!("{} is:public archived:false fork:false", q.trim()))
    }
    pub fn matches(&self, p: &Project, at: i64, feed: bool) -> bool {
        let text = format!(
            "{} {} {}",
            p.full_name,
            p.description.as_deref().unwrap_or(""),
            p.topics.join(" ")
        )
        .to_lowercase();
        !self
            .exclude_keywords
            .iter()
            .any(|v| text.contains(&v.to_ascii_lowercase()))
            && (self.language.is_empty()
                || p.language
                    .as_ref()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&self.language)))
            && (self.pushed_within_days == 0
                || p.pushed_at
                    .as_deref()
                    .and_then(|s| {
                        time::OffsetDateTime::parse(
                            s,
                            &time::format_description::well_known::Rfc3339,
                        )
                        .ok()
                    })
                    .is_some_and(|d| {
                        d.unix_timestamp() >= at - i64::from(self.pushed_within_days) * 86400
                    }))
            && (!feed
                || self
                    .keywords
                    .iter()
                    .chain([&self.target_os, &self.form_hint])
                    .all(|s| text.contains(&s.to_lowercase())))
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    suggested_name: String,
    keywords: Vec<String>,
    language: String,
    target_os: String,
    form_hint: String,
    pushed_within_days: u32,
    exclude_keywords: Vec<String>,
    unsupported_clauses: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub name: String,
    pub rules: Rules,
    pub notes: Vec<String>,
}
pub(super) fn parse(reply: &str) -> Result<Suggestion, String> {
    let d: Draft = serde_json::from_str(reply).map_err(|_| DRAFT_ERROR)?;
    if !clean_text(&d.suggested_name)
        || d.suggested_name.chars().count() > 12
        || d.unsupported_clauses.len() > 6
        || d.unsupported_clauses
            .iter()
            .any(|s| !clean_text(s) || s.chars().count() > 60)
    {
        return Err(DRAFT_ERROR.into());
    }
    let rules = Rules {
        keywords: d.keywords,
        target_os: d.target_os,
        language: d.language,
        form_hint: d.form_hint,
        pushed_within_days: d.pushed_within_days,
        exclude_keywords: d.exclude_keywords,
    };
    rules.validate().map_err(|_| DRAFT_ERROR)?;
    Ok(Suggestion {
        name: d.suggested_name,
        rules,
        notes: d.unsupported_clauses,
    })
}
pub fn draft(
    config: &crate::ai::AiRequestConfig,
    text: &str,
    epoch: u64,
) -> Result<Suggestion, String> {
    use crate::{
        card_pipeline::{UNTRUSTED_BEGIN, UNTRUSTED_END},
        discover_nl_search::prompts::CHANNEL_DRAFT_SYSTEM_PROMPT,
        spend_guard::Demand,
    };
    if !clean_text(text) {
        return Err(INVALID.into());
    }
    let sent = std::cell::Cell::new(false);
    let result = crate::ai::on_demand::tracked(
        config,
        Demand::Search,
        CHANNEL_DRAFT_SYSTEM_PROMPT,
        &format!("{UNTRUSTED_BEGIN}\n{text}\n{UNTRUSTED_END}"),
        750,
        &|| check_epoch(epoch),
        &|| sent.set(true),
    )
    .map_err(|_| {
        if sent.get() {
            DRAFT_ERROR
        } else {
            "本次没有调用 AI，请检查按需额度和模型设置。"
        }
    })?;
    check_epoch(epoch)?;
    parse(&result)
}
