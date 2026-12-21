//! 发行页只需标签、带引号或不带引号的属性、以及已知容器的边界。
//! 游标只前进，不构造 DOM，不将脚本、注释或属性值里的标记当作标签。
use super::{NoticeResult, ERROR};

#[derive(Clone, Copy)]
pub(super) struct Tag<'a> {
    name: &'a str,
    fields: &'a str,
    pub(super) closing: bool,
}
impl<'a> Tag<'a> {
    pub(super) fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    pub(super) fn attr(&self, key: &str) -> Option<&'a str> {
        let mut fields = self.fields.trim_ascii_start();
        while !fields.is_empty() {
            let n = fields
                .bytes()
                .take_while(|b| !b.is_ascii_whitespace() && !matches!(b, b'=' | b'/'))
                .count();
            if n == 0 {
                return None;
            }
            let name = &fields[..n];
            fields = fields[n..].trim_ascii_start();
            let mut value = "";
            if let Some(v) = fields.strip_prefix('=') {
                let v = v.trim_ascii_start();
                if let Some(&q @ (b'\'' | b'"')) = v.as_bytes().first() {
                    (value, fields) = v[1..].split_once(char::from(q))?;
                } else {
                    let n = v.bytes().take_while(|b| !b.is_ascii_whitespace()).count();
                    (value, fields) = v.split_at(n);
                }
            }
            if name.eq_ignore_ascii_case(key) {
                return Some(value);
            }
            fields = fields.trim_ascii_start();
        }
        None
    }

    pub(super) fn skip_contents(&self, input: &mut &'a str) -> NoticeResult<()> {
        let mut depth = 1;
        while let Some(t) = next(input)? {
            if t.is(self.name) {
                if t.closing {
                    depth -= 1;
                } else {
                    depth += 1;
                }
                if depth == 0 {
                    return Ok(());
                }
            }
        }
        Err(ERROR)
    }
}

fn tag_end(s: &str) -> NoticeResult<(&str, &str)> {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            None if matches!(b, b'\'' | b'"') => quote = Some(b),
            None if b == b'>' => return Ok((&s[..i], &s[i + 1..])),
            None if b == b'<' => return Err(ERROR),
            _ => {}
        }
    }
    Err(ERROR)
}

pub(super) fn next<'a>(input: &mut &'a str) -> NoticeResult<Option<Tag<'a>>> {
    while let Some((_, tail)) = input.split_once('<') {
        if let Some(comment) = tail.strip_prefix("!--") {
            *input = comment.split_once("-->").ok_or(ERROR)?.1;
            continue;
        }
        if tail.starts_with(['!', '?']) {
            *input = tag_end(tail)?.1;
            continue;
        }
        let closing = tail.starts_with('/');
        let fields = tail.strip_prefix('/').unwrap_or(tail);
        if !fields
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        {
            *input = tail;
            continue;
        }
        let (tag, rest) = tag_end(fields)?;
        *input = rest;
        let n = tag
            .bytes()
            .take_while(|b| !b.is_ascii_whitespace() && *b != b'/')
            .count();
        let (name, fields) = tag.split_at(n);
        let el = Tag {
            name,
            fields,
            closing,
        };
        if !closing
            && [
                "script", "style", "textarea", "title", "noscript", "xmp", "iframe", "noembed",
                "noframes",
            ]
            .iter()
            .any(|name| el.is(name))
        {
            // 原始文本里的 <section> 不构成正文。只接受完整的同名结束标签。
            loop {
                let (_, close) = input.split_once("</").ok_or(ERROR)?;
                if close.get(..name.len()).is_some_and(|s| el.is(s))
                    && close
                        .as_bytes()
                        .get(name.len())
                        .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
                {
                    *input = tag_end(close)?.1;
                    break;
                }
                *input = close;
            }
            continue;
        }
        return Ok(Some(el));
    }
    Ok(None)
}
