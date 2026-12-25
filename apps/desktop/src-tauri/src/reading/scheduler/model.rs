use super::*;
use crate::{
    ai::{self, AiRequestConfig},
    card_pipeline::{UNTRUSTED_BEGIN, UNTRUSTED_END},
    spend_guard::{self, Demand},
};
use serde_json::json;

pub trait Model {
    fn ask(
        &self,
        system: &str,
        user: &str,
        cap: u32,
        live: &dyn Fn() -> Result<(), String>,
    ) -> Result<String, String>;
}
impl Model for AiRequestConfig {
    fn ask(
        &self,
        system: &str,
        user: &str,
        cap: u32,
        live: &dyn Fn() -> Result<(), String>,
    ) -> Result<String, String> {
        ai::on_demand::ask(self, Demand::Read, system, user, cap, live).map_err(|e| {
            if spend_guard::is_refusal(&e) {
                BUDGET.into()
            } else if e == PAUSE || e == EXPIRED {
                e
            } else if e.contains("格式异常") {
                FORMAT.into()
            } else {
                NET.into()
            }
        })
    }
}
fn isolated(body: String) -> String {
    body.replace(UNTRUSTED_BEGIN, "（资料内分隔符）")
        .replace(UNTRUSTED_END, "（资料内分隔符）")
}
pub fn long(repo: &str, s: &Segment) -> String {
    let slots = s
        .slots
        .iter()
        .map(|v| json!({"id":v.id,"text":v.text}))
        .collect::<Vec<_>>();
    prompts::long(&isolated(
        json!({"repo":repo,"segmentId":s.id,"slots":slots}).to_string(),
    ))
}
pub(super) fn short(items: &[&Job]) -> String {
    let rows=items.iter().enumerate().map(|(i,j)|json!({"id":format!("b{i}"),"repo":j.doc.source.full_name,"text":j.segment.slots[0].text})).collect::<Vec<_>>();
    prompts::short(&isolated(serde_json::Value::Array(rows).to_string()))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    zh: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Short {
    items: Vec<Entry>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Long {
    slots: Vec<Entry>,
}
pub fn checked(segment: &Segment, values: &[String]) -> Option<BTreeMap<String, String>> {
    if segment.slots.len() != values.len() {
        return None;
    }
    segment
        .slots
        .iter()
        .zip(values)
        .map(|(s, v)| Some((s.id.clone(), s.restore(v)?)))
        .collect()
}
pub(super) fn parse(items: &[&Job], body: &str, short: bool) -> Result<Vec<Vec<String>>, String> {
    if body.len() > 256_000 {
        return Err(FORMAT.into());
    }
    if short {
        let rows = serde_json::from_str::<Short>(body)
            .map_err(|_| FORMAT)?
            .items;
        if rows.len() != items.len()
            || rows
                .iter()
                .enumerate()
                .any(|(i, row)| row.id != format!("b{i}"))
        {
            return Err(FORMAT.into());
        }
        Ok(rows.into_iter().map(|r| vec![r.zh]).collect())
    } else {
        let rows = serde_json::from_str::<Long>(body)
            .map_err(|_| FORMAT)?
            .slots;
        let seg = &items[0].segment;
        if rows.len() != seg.slots.len() || rows.iter().zip(&seg.slots).any(|(r, s)| r.id != s.id) {
            return Err(FORMAT.into());
        }
        Ok(vec![rows.into_iter().map(|r| r.zh).collect()])
    }
}
