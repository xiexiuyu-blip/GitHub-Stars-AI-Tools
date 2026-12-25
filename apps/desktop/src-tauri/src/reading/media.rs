use super::{
    source::{Document, Snapshot, EXPIRED},
    transport,
};
use image::{ImageFormat, ImageReader, Limits};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use serde::Serialize;
use std::{
    io::Cursor,
    sync::{Condvar, LazyLock, Mutex},
    time::Duration,
};
use url::Url;

pub(super) const MAX_BYTES: u64 = 4 * 1024 * 1024;
const INVALID: &str = "图片暂时不可用。";
static LOADS: LazyLock<(Mutex<usize>, Condvar)> = LazyLock::new(Default::default);

#[derive(Serialize, Debug, Clone)]
pub(crate) struct ImageRef {
    pub raw: String,
    #[serde(skip)]
    pub url: Url,
}
pub(super) fn allowed(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    if url.query().is_some()
        || path.contains("%2f")
        || path.contains("%5c")
        || path.contains("%25")
        || path.contains("%00")
        || ![".png", ".jpg", ".jpeg", ".webp"]
            .iter()
            .any(|ext| path.ends_with(ext))
    {
        return false;
    }
    let parts: Vec<_> = path.trim_start_matches('/').split('/').collect();
    match url.domain() {
        Some("raw.githubusercontent.com") => {
            parts.len() >= 4 && parts.iter().all(|part| !part.is_empty())
        }
        Some("user-images.githubusercontent.com") => {
            parts.len() == 2 && parts[0].parse::<u64>().is_ok()
        }
        _ => false,
    }
}

fn resolve(s: &Snapshot, raw: &str) -> Option<Url> {
    if raw.is_empty()
        || raw.len() > 1536
        || raw.starts_with("//")
        || raw.contains(['\\', '?', '#'])
        || raw.chars().any(char::is_control)
    {
        return None;
    }
    let root = format!(
        "https://raw.githubusercontent.com/{}/{}/",
        s.full_name, s.git_ref
    );
    let base = Url::parse(&root).ok()?;
    let url = if let Some(relative) = raw.strip_prefix('/') {
        base.join(relative).ok()?
    } else {
        base.join(&s.source_path).ok()?.join(raw).ok()?
    };
    if url.domain() == Some("raw.githubusercontent.com") && !url.as_str().starts_with(base.as_str())
    {
        return None;
    }
    (url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && crate::capture::url_is_safe(url.as_str()).is_ok()
        && allowed(&url))
    .then_some(url)
}

// HTML 块只提取引号内图片属性。浏览器永远拿不到可直接联合加载的 srcset。
fn html(raw: &str, code: &mut bool, add: &mut impl FnMut(&str)) {
    for tag in raw.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or_default();
        let mut tokens = tag.splitn(2, char::is_whitespace);
        let name = tokens.next().unwrap_or_default().to_ascii_lowercase();
        match name.as_str() {
            "pre" | "code" | "script" | "style" => *code = true,
            "/pre" | "/code" | "/script" | "/style" => *code = false,
            "img" | "source" if !*code => {
                let mut rest = tokens.next().unwrap_or_default().trim_start();
                while let Some((key, body)) = rest.split_once('=') {
                    let body = body.trim_start();
                    let Some(quote) = body.chars().next().filter(|c| matches!(c, '"' | '\''))
                    else {
                        break;
                    };
                    let Some((value, next)) = body[1..].split_once(quote) else {
                        break;
                    };
                    if key.trim().eq_ignore_ascii_case("src") {
                        add(value);
                    }
                    if key.trim().eq_ignore_ascii_case("srcset") {
                        for item in value.split(',') {
                            if let Some(url) = item.split_whitespace().next() {
                                add(url);
                            }
                        }
                    }
                    rest = next.trim_start();
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn images(s: &Snapshot) -> Vec<ImageRef> {
    if s.source_kind != "readme" {
        return Vec::new();
    }
    let mut result = Vec::new();
    let mut add = |raw: &str| {
        if result.len() < 80 {
            if let Some(url) = resolve(s, raw) {
                if !result.iter().any(|img: &ImageRef| img.url == url) {
                    result.push(ImageRef {
                        url,
                        raw: raw.to_owned(),
                    });
                }
            }
        }
    };
    let mut code = false;
    let mut fenced = false;
    for (event, span) in Parser::new(&s.original_markdown).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_)) => fenced = true,
            Event::End(TagEnd::CodeBlock) => fenced = false,
            Event::Start(Tag::Image { dest_url, .. }) if !code && !fenced => add(&dest_url),
            Event::Html(text) | Event::InlineHtml(text) if !fenced => {
                html(&text, &mut code, &mut add)
            }
            Event::Start(Tag::Paragraph) if !code && !fenced => {
                // 解析器把含空格的图链拆成多个文本事件。只接受完整的单行独立图片。
                if let Some((alt, raw)) = s
                    .original_markdown
                    .get(span)
                    .map(str::trim)
                    .filter(|line| !line.contains(['\n', '\r', '`']))
                    .and_then(|v| v.strip_prefix("!["))
                    .and_then(|v| v.strip_suffix(')'))
                    .and_then(|v| v.split_once("]("))
                {
                    if !alt.contains(']') && raw.contains(' ') && !raw.contains("](") {
                        add(raw);
                    }
                }
            }
            _ => {}
        }
    }
    result
}

fn decode(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() as u64 > MAX_BYTES {
        return Err(INVALID.into());
    }
    let format = image::guess_format(data).map_err(|_| INVALID)?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return Err(INVALID.into());
    }
    let (width, height) = ImageReader::with_format(Cursor::new(data), format)
        .into_dimensions()
        .map_err(|_| INVALID)?;
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || u64::from(width) * u64::from(height) > 8_000_000
    {
        return Err(INVALID.into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    reader.limits(limits);
    let img = reader.decode().map_err(|_| INVALID)?;
    let mut output = Cursor::new(Vec::new());
    img.thumbnail(2048, 2048)
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|_| INVALID)?;
    if output.get_ref().len() as u64 > MAX_BYTES {
        return Err(INVALID.into());
    }
    Ok(output.into_inner())
}

struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        if let Ok(mut count) = LOADS.0.lock() {
            *count = count.saturating_sub(1);
            LOADS.1.notify_one();
        }
    }
}
fn acquire() -> Result<Permit, String> {
    let count = LOADS.0.lock().map_err(|_| INVALID)?;
    let (mut count, _) = LOADS
        .1
        .wait_timeout_while(count, Duration::from_secs(8), |n| *n >= 3)
        .map_err(|_| INVALID)?;
    if *count >= 3 {
        return Err(INVALID.into());
    }
    *count += 1;
    Ok(Permit)
}

pub(crate) fn load(doc: &Document, index: usize) -> Result<Vec<u8>, String> {
    let image = doc.images.get(index).ok_or(INVALID)?;
    let _guard = acquire()?;
    if doc.offline || doc.generation != super::generation() {
        return Err(EXPIRED.into());
    }
    let data = transport::image(image.url.clone()).map_err(|_| INVALID)?;
    let output = decode(&data)?;
    if doc.generation != super::generation() {
        return Err(EXPIRED.into());
    }
    Ok(output)
}

#[cfg(test)]
mod tests;
