use super::{digest, protect::Slot, source::Snapshot};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde::Serialize;
use std::collections::HashMap;
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Heading {
    pub id: String,
    pub original_slug: String,
    pub title: String,
    pub start_utf16: usize,
}
#[derive(Debug, Clone, Serialize)]
pub struct Segment {
    pub id: String,
    pub order: usize,
    pub hash: String,
    pub slots: Vec<Slot>,
    #[serde(skip)]
    pub previous: Option<Previous>,
}
#[derive(Debug, Clone)]
pub struct Previous {
    pub hash: String,
    pub count: usize,
    pub indices: Vec<usize>,
}
#[derive(Debug, Default, Clone)]
pub struct Layout {
    pub headings: Vec<Heading>,
    pub segments: Vec<Segment>,
}
struct Builder<'a> {
    repo: &'a str,
    offsets: Vec<usize>,
    result: Layout,
    pending: Vec<Slot>,
    chars: usize,
}
impl Builder<'_> {
    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let order = self.result.segments.len() + 1;
        let slots = std::mem::take(&mut self.pending);
        // 不含绝对偏移和段号，改前文时不使未变段失效。
        let hash = digest(
            slots
                .iter()
                .map(|s| format!("{}:{}", s.original.len(), s.original))
                .collect::<String>(),
        );
        self.result.segments.push(Segment {
            id: format!("seg_{order:04}"),
            order,
            hash,
            slots,
            previous: None,
        });
        self.chars = 0;
    }
    // GFM 会把裸链接拆成独立节点。整枚地址及贴着它的标点留在原文，两侧散文各自对位。
    fn markdown_text(&mut self, raw: &str, base: usize) {
        if super::protect::command(raw.trim()) {
            return;
        }
        let mut from = 0;
        let mut at = 0;
        for token in raw.split_inclusive(char::is_whitespace) {
            let end = at + token.trim_end().len();
            let word = token.to_ascii_lowercase();
            if word.contains("https://")
                || word.contains("http://")
                || word.contains("www.")
                || word
                    .split_once('@')
                    .is_some_and(|(user, host)| !user.is_empty() && host.contains('.'))
            {
                self.text(&raw[from..at], base + from);
                from = end;
            }
            at += token.len();
        }
        self.text(&raw[from..], base + from);
    }
    fn text(&mut self, mut raw: &str, mut base: usize) {
        while !raw.is_empty() {
            let mut boundary = raw.len();
            let mut last_space = None;
            for (i, (idx, ch)) in raw.char_indices().enumerate() {
                if i == 3200 {
                    boundary = last_space.unwrap_or(idx);
                    break;
                }
                if i >= 2450 && ch.is_whitespace() {
                    last_space = Some(idx)
                }
            }
            let slice = &raw[..boundary];
            let trimmed = slice.trim();
            let start = base + slice.len() - slice.trim_start().len();
            if let Some(mut slot) = Slot::new(trimmed, start, self.offsets[start], self.repo) {
                let length = slot.text.chars().count().max(trimmed.chars().count());
                if self.chars + length > 3500 || self.pending.len() >= 96 {
                    self.flush()
                }
                if length <= 3500 {
                    self.chars += length;
                    slot.id = format!("s_{:04}", self.pending.len() + 1);
                    self.pending.push(slot);
                }
            }
            base += boundary;
            raw = &raw[boundary..];
        }
    }
}
pub fn parse(s: &Snapshot) -> Layout {
    let mut result = parse_layout(s, false);
    if s.source_kind == "readme"
        && s.original_markdown
            .lines()
            .any(|line| super::media::spaced_image(line).is_some())
    {
        // 旧版把图注与路径也作为文字发送。只投影同一原文中可逐字、逐位置确认的整段。
        let prior = parse_layout(s, true);
        let mut prior_segments = prior.segments.iter().peekable();
        for seg in &mut result.segments {
            let Some(first) = seg.slots.first() else {
                continue;
            };
            while prior_segments.peek().is_some_and(|s| {
                s.slots
                    .last()
                    .is_some_and(|v| v.end_byte <= first.start_byte)
            }) {
                prior_segments.next();
            }
            let Some(old) = prior_segments.peek() else {
                break;
            };
            if old.hash == seg.hash {
                continue;
            }
            let mut slots = old.slots.iter().enumerate();
            let positions: Option<Vec<_>> = seg
                .slots
                .iter()
                .map(|v| {
                    slots
                        .find(|(_, prev)| {
                            prev.start_byte == v.start_byte && prev.original == v.original
                        })
                        .map(|(i, _)| i)
                })
                .collect();
            if let Some(indices) = positions {
                seg.previous = Some(Previous {
                    hash: old.hash.clone(),
                    count: old.slots.len(),
                    indices,
                });
            }
        }
    }
    result
}
fn parse_layout(s: &Snapshot, legacy: bool) -> Layout {
    let source = &s.original_markdown;
    let mut utf16 = 0;
    let mut offsets = vec![0; source.len() + 1];
    for (idx, ch) in source.char_indices() {
        offsets[idx] = utf16;
        utf16 += ch.len_utf16()
    }
    offsets[source.len()] = utf16;
    let mut b = Builder {
        repo: s.full_name.rsplit('/').next().unwrap_or(""),
        offsets,
        result: Layout::default(),
        pending: vec![],
        chars: 0,
    };
    if s.source_kind == "description" {
        b.text(source, 0);
        b.flush();
        return b.result;
    }
    let mut headings = HashMap::<String, usize>::new();
    let mut heading = None;
    let mut protected = 0usize;
    let mut html = 0usize;
    let mut flags = Options::ENABLE_TABLES
        | Options::ENABLE_GFM
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    if !legacy {
        flags.insert(Options::ENABLE_STRIKETHROUGH)
    }
    let mut picture = false;
    let mut events = Parser::new_ext(source, flags).into_offset_iter().peekable();
    while let Some((ev, mut span)) = events.next() {
        match ev {
            Event::Start(Tag::Paragraph)
                if !legacy
                    && source
                        .get(span.clone())
                        .and_then(super::media::spaced_image)
                        .is_some() =>
            {
                picture = true
            }
            Event::End(TagEnd::Paragraph) if picture => picture = false,
            _ if picture => {}
            Event::Start(Tag::Heading { .. }) => {
                if b.chars >= 2500 {
                    b.flush()
                }
                heading = Some((b.offsets[span.start], String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((start_utf16, title)) = heading.take() {
                    let base = title
                        .to_lowercase()
                        .chars()
                        .filter(|c| {
                            c.is_alphanumeric() || c.is_whitespace() || matches!(c, '_' | '-')
                        })
                        .collect::<String>()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join("-");
                    let base = if base.is_empty() {
                        "section".into()
                    } else {
                        base
                    };
                    let count = headings.entry(base.clone()).or_default();
                    let id = if *count == 0 {
                        base
                    } else {
                        format!("{base}-{count}")
                    };
                    *count += 1;
                    b.result.headings.push(Heading {
                        id: id.clone(),
                        original_slug: id,
                        title,
                        start_utf16,
                    });
                }
            }
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. } | Tag::HtmlBlock) => protected += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Image | TagEnd::HtmlBlock) => {
                protected = protected.saturating_sub(1)
            }
            Event::InlineHtml(raw) => {
                let tag = raw
                    .split([' ', '>', '\t'])
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                match tag.as_str() {
                    "<code" | "<pre" | "<script" | "<style" | "<kbd" => html += 1,
                    "</code" | "</pre" | "</script" | "</style" | "</kbd" => {
                        html = html.saturating_sub(1)
                    }
                    _ => {}
                }
            }
            Event::Code(raw) => {
                if let Some((_, v)) = &mut heading {
                    v.push_str(&raw)
                }
            }
            Event::Text(raw) if protected == 0 && html == 0 => {
                let exact = source.get(span.clone()) == Some(raw.as_ref());
                if exact && !legacy {
                    // 下划线等字符会让裸地址跨多个文本事件。只合并与原文逐字一致的连续范围，保留转义和其他节点边界。
                    while let Some((Event::Text(next), range)) = events.peek() {
                        if range.start != span.end
                            || source.get(range.clone()) != Some(next.as_ref())
                        {
                            break;
                        }
                        span.end = range.end;
                        events.next();
                    }
                }
                let text = if exact {
                    &source[span.clone()]
                } else {
                    raw.as_ref()
                };
                if let Some((_, v)) = &mut heading {
                    v.push_str(text)
                }
                if exact {
                    if legacy {
                        b.text(text, span.start)
                    } else {
                        b.markdown_text(text, span.start)
                    }
                }
            }
            Event::End(TagEnd::Paragraph) if b.chars >= 2500 => b.flush(),
            _ => {}
        }
    }
    b.flush();
    b.result
}
#[cfg(test)]
pub(crate) mod tests;
