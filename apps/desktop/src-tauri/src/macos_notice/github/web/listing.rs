//! 只识别匿名 Releases 列表的发布卡片。标签链接、说明里的版本号和附件地址均不能单独作证。
use super::{stable, version, NoticeResult, ERROR, LIMIT, RECENT, ROOT};
use std::cmp::Reverse;
mod html;
use html::{next, Tag};

fn repository_tag<'a>(link: &'a str, prefix: &str) -> Option<&'a str> {
    let path = ROOT.strip_prefix("https://github.com")?;
    let tag = link
        .strip_prefix(ROOT)
        .or_else(|| link.strip_prefix(path))?
        .strip_prefix(prefix)?;
    (!tag.is_empty() && tag.len() <= 128 && !tag.contains(['/', '?', '#'])).then_some(tag)
}

#[derive(Default)]
struct Card<'a> {
    heading_id: &'a str,
    heading: bool,
    tag: Option<&'a str>,
    assets: Option<&'a str>,
    excluded: bool,
}

impl<'a> Card<'a> {
    fn observe(&mut self, el: Tag<'a>, rest: &str) {
        if el.is("h2") && el.attr("id") == Some(self.heading_id) {
            self.heading = true;
        }
        let link = if el.is("a") {
            el.attr("href")
                .and_then(|s| repository_tag(s, "/tag/"))
                .map(|v| (&mut self.tag, v))
        } else if el.is("include-fragment") {
            el.attr("src")
                .and_then(|s| repository_tag(s, "/expanded_assets/"))
                .map(|v| (&mut self.assets, v))
        } else {
            None
        };
        if let Some((slot, value)) = link {
            if slot.replace(value).is_some_and(|other| other != value) {
                self.excluded = true;
            }
        }

        let (text, after) = rest.split_once('<').unwrap_or((rest, ""));
        let text = text.trim();
        if [Some(text), el.attr("aria-label"), el.attr("title")]
            .into_iter()
            .flatten()
            .any(|label| {
                ["Pre-release", "Prerelease", "Draft"]
                    .iter()
                    .any(|s| label.trim().eq_ignore_ascii_case(s))
            })
        {
            self.excluded = true;
        }
        if el
            .attr("class")
            .unwrap_or("")
            .split_ascii_whitespace()
            .any(|s| s == "Label" || s.starts_with("Label--"))
        {
            // 英文页面中普通历史正式版无状态徽章。遇到新徽章或复杂内容宁可不推荐。
            let plain = after
                .strip_prefix('/')
                .and_then(|s| s.split_once('>'))
                .is_some_and(|(name, _)| el.is(name.trim()));
            if !plain
                || !["", "Latest", "Verified"]
                    .iter()
                    .any(|s| text.eq_ignore_ascii_case(s))
            {
                self.excluded = true;
            }
        }
    }
}

pub(super) fn scan(body: &[u8]) -> NoticeResult<(Vec<&str>, bool)> {
    if body.len() > LIMIT {
        return Err(ERROR);
    }
    let mut rest = std::str::from_utf8(body).map_err(|_| ERROR)?;
    let mut result = Vec::new();
    let mut main = false;
    let mut card: Option<Card<'_>> = None;
    let mut seen = 0;
    let mut recognized = false;
    while let Some(el) = next(&mut rest)? {
        if el.is("main") {
            if card.is_some() {
                return Err(ERROR);
            }
            main = !el.closing;
            continue;
        }
        if !el.closing
            && (el.is("template")
                || el
                    .attr("class")
                    .unwrap_or("")
                    .split_ascii_whitespace()
                    .any(|s| s == "markdown-body"))
        {
            el.skip_contents(&mut rest)?;
            continue;
        }
        if !main {
            continue;
        }
        if el.is("section") {
            if el.closing {
                if let Some(c) = card.take() {
                    if c.heading {
                        seen += 1;
                        let linked = c.tag.is_some() && c.tag == c.assets;
                        recognized |= linked;
                        if linked && !c.excluded {
                            if let Some(tag) = c.tag.filter(|tag| stable(tag).is_some()) {
                                result.push(tag);
                            }
                        }
                        if seen == RECENT {
                            break;
                        }
                    }
                }
            } else if let Some(c) = &mut card {
                // 不把嵌套的 section 与外层的标签、徽章或附件拼成一个发布。
                c.excluded = true;
                el.skip_contents(&mut rest)?;
            } else if let Some(id) = el
                .attr("aria-labelledby")
                .filter(|s| s.starts_with("hd-") && s.len() <= 128)
            {
                card = Some(Card {
                    heading_id: id,
                    ..Default::default()
                });
            }
        } else if !el.closing {
            if let Some(c) = &mut card {
                c.observe(el, rest);
            }
        }
    }
    if !recognized || card.is_some() {
        return Err(ERROR);
    }
    result.sort_unstable_by_key(|tag| Reverse(stable(tag).and_then(version)));
    result.dedup();
    Ok((result, seen == RECENT))
}
