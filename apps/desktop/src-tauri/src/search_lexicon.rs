//! 三入口共享的离线词组。词典只索引一次，匹配时不递归展开，也不把用户输入拼进 SQL。
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    sync::OnceLock,
};
mod legacy;
mod recall;
pub(crate) use recall::candidates;
#[cfg(test)]
mod tests;
const LIMIT: usize = 12;
const DATA: &str = include_str!("../assets/search_lexicon.v1.json");

#[derive(Deserialize)]
struct Cluster {
    id: String,
    domain: String,
    zh: Vec<String>,
    en: Vec<String>,
    bidirectional: bool,
}
#[derive(Deserialize, Default)]
struct Dictionary {
    clusters: Vec<Cluster>,
    strict_boundary_terms: HashSet<String>,
}
#[derive(Default)]
struct Index {
    cluster: HashMap<String, usize>,
    words: HashMap<String, Vec<&'static str>>,
    display: HashMap<String, &'static str>,
    strict: HashSet<String>,
}
pub(crate) fn fold(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            '　' => ' ',
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

fn build() -> Result<Index, String> {
    static NORMALIZED: OnceLock<Vec<Vec<String>>> = OnceLock::new();
    static DICT: OnceLock<Dictionary> = OnceLock::new();
    let d = DICT.get_or_init(|| serde_json::from_str(DATA).unwrap_or_default());
    let mut index = Index {
        strict: d.strict_boundary_terms.clone(),
        ..Default::default()
    };
    let mut ids = HashSet::new();
    let mut domains = HashMap::new();
    let terms = NORMALIZED.get_or_init(|| {
        d.clusters
            .iter()
            .map(|c| c.zh.iter().chain(&c.en).map(|s| fold(s.trim())).collect())
            .collect()
    });
    for (c, group) in d.clusters.iter().zip(terms) {
        if !c.bidirectional
            || c.zh.is_empty()
            || c.en.is_empty()
            || c.id.is_empty()
            || !ids.insert(&c.id)
        {
            return Err("本机词典编号或词组有误".into());
        }
        *domains.entry(c.domain.as_str()).or_insert(0) += 1;
        for (original, word) in c.zh.iter().chain(&c.en).zip(group) {
            if word.is_empty() || index.display.insert(word.clone(), original).is_some() {
                return Err(format!("本机词典存在重复或空词：{word}"));
            }
            // 先为对侧语言留足名额，再补同语种别名。当前最长一侧 11 项，尾部也可反搜。
            let mut variants: Vec<&str> = group
                .iter()
                .filter(|v| *v != word)
                .map(String::as_str)
                .collect();
            variants.sort_by_key(|v| v.is_ascii() == word.is_ascii());
            variants.truncate(LIMIT);
            index.cluster.insert(word.clone(), ids.len());
            index.words.insert(word.clone(), variants);
        }
    }
    if domains
        != HashMap::from([
            ("ai", 54),
            ("dev", 54),
            ("productivity", 42),
            ("creation", 42),
        ])
        || index.strict.len() != 111
        || !index.strict.iter().all(|t| index.words.contains_key(t))
    {
        return Err("本机词典校验失败".into());
    }
    // 旧任务词只补充同一个有界索引，不把它们的反向歧义扩散到其他组。
    for &(key, legacy) in legacy::SYNONYMS {
        let values = index.words.entry(key.into()).or_default();
        for &v in legacy {
            if values.len() < LIMIT && v != key && !values.contains(&v) {
                values.push(v);
            }
        }
    }
    Ok(index)
}
fn index() -> Result<&'static Index, String> {
    static LEX: OnceLock<Result<Index, String>> = OnceLock::new();
    LEX.get_or_init(build).as_ref().map_err(Clone::clone)
}
pub(crate) fn synonym_list(s: &str) -> Option<&'static [&'static str]> {
    index().ok()?.words.get(s).map(Vec::as_slice)
}
pub(crate) fn registered(s: &str) -> bool {
    index().is_ok_and(|i| i.display.contains_key(s))
}
fn strict(s: &str) -> bool {
    s.len() <= 3 || index().is_ok_and(|i| i.strict.contains(s))
}
fn bounded(h: &str, word: &str, endings: bool) -> usize {
    if word.is_empty() {
        return 0;
    }
    let bytes = h.as_bytes();
    let boundary = |i| bytes.get(i).is_none_or(|b: &u8| !b.is_ascii_alphanumeric());
    h.match_indices(word)
        .filter(|(start, _)| {
            let end = *start + word.len();
            (*start == 0 || boundary(start - 1))
                && (boundary(end)
                    || endings
                        && ["ing", "es", "ed", "s", "d"]
                            .iter()
                            .any(|s| h[end..].starts_with(s) && boundary(end + s.len())))
        })
        .count()
}
pub(crate) fn count_whole_word(h: &str, w: &str) -> usize {
    bounded(h, w, false)
}
pub(crate) fn count_word_with_endings(h: &str, w: &str) -> usize {
    bounded(h, w, true)
}
#[cfg(test)]
pub(crate) fn contains_word(h: &str, w: &str) -> bool {
    count_whole_word(h, w) > 0
}
pub(crate) fn occurrences(h: &str, w: &str) -> usize {
    if w.is_empty() || !h.contains(w) {
        return 0;
    }
    if !w.is_ascii() {
        h.matches(w).count()
    } else if strict(w) {
        count_whole_word(h, w)
    } else {
        count_word_with_endings(h, w)
    }
}
pub(crate) fn field_has_synonym(field: &str, w: &str) -> bool {
    occurrences(field, w) > 0
}
pub(crate) fn direct(field: &str, w: &str) -> bool {
    if w.is_ascii() && (registered(w) || strict(w) && w.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        field_has_synonym(field, w)
    } else {
        !w.is_empty() && field.contains(w)
    }
}

pub(crate) struct Group {
    pub original: String,
    variants: &'static [&'static str],
}
pub(crate) fn expand_query_groups(terms: &[String]) -> Result<Vec<Group>, String> {
    index()?;
    Ok(terms
        .iter()
        .map(|term| {
            let original = fold(term);
            Group {
                variants: synonym_list(&original).unwrap_or_default(),
                original,
            }
        })
        .collect())
}
pub(crate) fn phrases(query: &str) -> Vec<String> {
    let words: Vec<_> = query.split_whitespace().take(12).collect();
    let mut groups = Vec::new();
    let mut seen = HashSet::new();
    let mut clusters = HashSet::new();
    let mut pos = 0;
    while pos < words.len() && groups.len() < 4 {
        let length = (2..=3.min(words.len() - pos))
            .rev()
            .find(|len| registered(&fold(&words[pos..pos + len].join(" "))))
            .unwrap_or(1);
        let phrase = words[pos..pos + length].join(" ");
        pos += length;
        let term = fold(&phrase);
        // 在四个条件的上限之前合并同一词典组；旧单向补词不能反过来合并两个意图。
        if let Some(id) = index().ok().and_then(|i| i.cluster.get(&term)) {
            if !clusters.insert(*id) {
                continue;
            }
        } else if !seen.insert(term) {
            continue;
        }
        groups.push(phrase);
    }
    groups
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Proof {
    pub expanded: usize,
    pub reason: Option<String>,
}
pub(crate) fn match_item(groups: &[Group], fields: &str) -> Option<Proof> {
    let mut proof = Proof::default();
    for g in groups {
        if direct(fields, &g.original) {
            continue;
        }
        let term = *g.variants.iter().find(|w| field_has_synonym(fields, w))?;
        proof.expanded += 1;
        if proof.reason.is_none() {
            let lang = match (term.is_ascii(), g.original.is_ascii()) {
                (true, _) => "英文",
                (false, true) => "中文",
                _ => "相关词",
            };
            let spelling = index().ok()?.display.get(term).copied().unwrap_or(term);
            proof.reason = Some(format!("匹配{lang}：{spelling}"));
        }
    }
    Some(proof)
}
