use super::{
    cache, generation,
    network::PublicApi,
    prompts,
    segments::{Heading, Segment},
    source::{self, Document, EXPIRED},
};
use crate::{spend_guard, v2_ops::open_db};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, sync::Arc};
mod flights;
pub(crate) mod model;
pub use flights::cancel;
use flights::Ticket;
const PAUSE: &str = "翻译已暂停";
const NET: &str = "翻译请求超时或网络中断";
const FORMAT: &str = "模型返回格式异常，为保护代码与命令准确已回退原文";
const BUDGET: &str = "按需 AI 额度不足";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    uncached_segments: usize,
    estimated_tokens: u64,
    refresh_tokens: u64,
    available_tokens: u64,
    needs_confirmation: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentView {
    #[serde(flatten)]
    pub segment: Segment,
    pub state: &'static str,
    pub cached_text_by_slot: Option<BTreeMap<String, String>>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingView {
    #[serde(flatten)]
    pub doc: Document,
    headings: Vec<Heading>,
    pub segments: Vec<SegmentView>,
    estimate: Estimate,
}
fn restored(s: &Segment, json: &str) -> Option<BTreeMap<String, String>> {
    let data = serde_json::from_str::<Vec<String>>(json).ok()?;
    model::checked(s, &data)
}
fn cached_segment(
    db: &rusqlite::Connection,
    doc: &Document,
    seg: &Segment,
) -> Result<Option<String>, String> {
    if let Some(raw) = cache::get(db, &doc.source, &seg.hash)? {
        return Ok(Some(raw));
    }
    let Some(prior) = &seg.previous else {
        return Ok(None);
    };
    let Some(raw) = cache::get(db, &doc.source, &prior.hash)? else {
        return Ok(None);
    };
    let Some(words) = serde_json::from_str::<Vec<String>>(&raw)
        .ok()
        .filter(|v| v.len() == prior.count)
    else {
        return Ok(None);
    };
    let selected: Option<Vec<_>> = prior.indices.iter().map(|&i| words.get(i)).collect();
    Ok(selected.and_then(|v| serde_json::to_string(&v).ok()))
}
pub fn view(path: &Path, doc: &Document) -> Result<ReadingView, String> {
    let db = open_db(path)?;
    let mut estimate = Estimate {
        uncached_segments: 0,
        estimated_tokens: 0,
        refresh_tokens: 0,
        available_tokens: spend_guard::ledger::snapshot(path)
            .map(|s| s.on_demand_remaining)
            .unwrap_or_default(),
        needs_confirmation: false,
    };
    let mut segments = vec![];
    for seg in &doc.layout.segments {
        let cached = cached_segment(&db, doc, seg)?.and_then(|v| restored(seg, &v));
        let count = spend_guard::estimate_tokens(prompts::SEGMENT_SLOT_SYSTEM_PROMPT)
            + spend_guard::estimate_tokens(&model::long(&doc.source.full_name, seg))
            + seg
                .slots
                .iter()
                .map(|s| s.text.chars().count() as u64 + 18)
                .sum::<u64>();
        estimate.refresh_tokens += count;
        if cached.is_none() {
            estimate.uncached_segments += 1;
            estimate.estimated_tokens += count
        }
        segments.push(SegmentView {
            segment: seg.clone(),
            state: if cached.is_some() {
                "cached"
            } else {
                "original"
            },
            cached_text_by_slot: cached,
        });
    }
    estimate.needs_confirmation = estimate.uncached_segments > 0;
    Ok(ReadingView {
        doc: doc.clone(),
        headings: doc.layout.headings.clone(),
        segments,
        estimate,
    })
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    document_id: String,
    revision: String,
    segment_id: String,
}
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadRequest {
    items: Vec<Target>,
    confirmed: bool,
    #[serde(default)]
    refresh: bool,
    #[serde(default)]
    confirm_refresh: bool,
    lang: String,
    request_id: String,
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    document_id: String,
    id: String,
    hash: String,
    state: &'static str,
    text_by_slot: Option<BTreeMap<String, String>>,
    retryable: bool,
    reason: Option<String>,
}
struct Job {
    doc: Arc<Document>,
    segment: Segment,
    ticket: Ticket,
}
impl Job {
    fn valid(&self, path: &Path) -> bool {
        self.ticket.active()
            && self.doc.generation == generation()
            && source::require(path, &self.doc.document_id, &self.doc.source.revision).is_ok()
    }
    fn reply(&self, path: &Path) -> Reply {
        let value = self
            .ticket
            .wait()
            .and_then(|raw| restored(&self.segment, &raw).ok_or_else(|| FORMAT.to_owned()));
        let value = if value.is_err() || self.valid(path) {
            value
        } else {
            Err(PAUSE.into())
        };
        Reply {
            document_id: self.doc.document_id.clone(),
            id: self.segment.id.clone(),
            hash: self.segment.hash.clone(),
            state: if value.is_ok() {
                "translated"
            } else {
                "failed"
            },
            retryable: value.is_err(),
            reason: value.as_ref().err().cloned(),
            text_by_slot: value.ok(),
        }
    }
}

impl ReadRequest {
    pub fn validate(&self) -> Result<(), String> {
        if !self.confirmed
            || self.refresh && !self.confirm_refresh
            || self.lang != "zh"
            || self.request_id.is_empty()
            || self.request_id.len() > 128
            || !(1..=8).contains(&self.items.len())
        {
            return Err("请先确认本次翻译。".into());
        }
        Ok(())
    }
}

pub fn read(
    path: &Path,
    request: ReadRequest,
    api: &dyn PublicApi,
    model: &dyn model::Model,
) -> Result<Vec<Reply>, String> {
    request.validate()?;
    let mut jobs = vec![];
    let mut short = true;
    for item in &request.items {
        let doc = source::require(path, &item.document_id, &item.revision)?;
        short &= doc.source.source_kind == "description";
        if !short && request.items.len() != 1 {
            return Err("请按阅读进度一次翻译一段。".into());
        }
        let seg = doc
            .layout
            .segments
            .iter()
            .find(|s| s.id == item.segment_id)
            .ok_or(EXPIRED)?
            .clone();
        let key = format!(
            "{:?}:{}:{}:{}:{}",
            path, doc.generation, doc.source.revision, seg.hash, request.refresh
        );
        let ticket = Ticket::join(key, request.request_id.clone())?;
        jobs.push(Job {
            doc,
            segment: seg,
            ticket,
        });
    }
    let mut pending = Vec::new();
    let db = open_db(path)?;
    for job in jobs.iter().filter(|j| j.ticket.lead) {
        let s = &job.doc.source;
        if !request.refresh {
            if let Some(data) = cached_segment(&db, &job.doc, &job.segment)?
                .filter(|v| restored(&job.segment, v).is_some())
            {
                job.ticket.finish(Ok(data));
                continue;
            }
        }
        if job.doc.offline || !job.valid(path) {
            job.ticket.finish(Err(PAUSE.into()));
            continue;
        }
        // 付款前重验当前公开性与原文版本，不接受客户端证明。
        match cache::recheck(path, api, &job.doc) {
            Ok(new) if !new.offline && new.source.revision == s.revision => pending.push(job),
            Ok(new) if new.offline => job.ticket.finish(Err(NET.into())),
            Err(reason) => job.ticket.finish(Err(reason)),
            _ => job.ticket.finish(Err(source::PRIVATE.into())),
        }
    }
    if !pending.is_empty() {
        let live = || {
            // 最后一次检查位于账本写事务内，只读内存。库、账号和版本在预检与提交分别复核。
            if pending.iter().all(|j| {
                j.ticket.active() && j.doc.generation == generation() && source::active(&j.doc)
            }) {
                Ok(())
            } else {
                Err(PAUSE.into())
            }
        };
        let (system, user, cap) = if short {
            (
                prompts::SHORT_DESC_SYSTEM_PROMPT,
                model::short(&pending),
                5000,
            )
        } else {
            (
                prompts::SEGMENT_SLOT_SYSTEM_PROMPT,
                model::long(&pending[0].doc.source.full_name, &pending[0].segment),
                7000,
            )
        };
        let result = pending
            .iter()
            .all(|job| job.valid(path))
            .then_some(())
            .ok_or_else(|| PAUSE.to_owned())
            .and_then(|_| live())
            .and_then(|_| model.ask(system, &user, cap, &live))
            .and_then(|raw| model::parse(&pending, &raw, short));
        for (i, job) in pending.iter().enumerate() {
            let data = result.as_ref().map_err(Clone::clone).and_then(|rows| {
                let row = rows.get(i).ok_or(FORMAT)?;
                model::checked(&job.segment, row).ok_or(FORMAT)?;
                let json = serde_json::to_string(row).map_err(|_| FORMAT)?;
                // 页面关闭仅撤销订阅。已发送的有效译文仍可缓存，订阅者返回时另验自己的资格。
                cache::save(path, &job.doc, &job.segment.hash, &json)?;
                Ok(json)
            });
            job.ticket.finish(data);
        }
    }
    Ok(jobs.iter().map(|j| j.reply(path)).collect())
}
pub(crate) mod legacy;
#[cfg(test)]
pub(crate) mod tests;
