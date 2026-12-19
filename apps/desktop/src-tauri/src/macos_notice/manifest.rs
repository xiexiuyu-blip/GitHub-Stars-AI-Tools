use super::{NoticeResult, INVALID_MANIFEST};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
pub(super) struct Release {
    pub(super) version: String,
    pub(super) date: String,
    pub(super) summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tag: Option<String>,
}

// 默认的 struct 解码器还接受位置数组。flatten 包装要求外层为对象，
// 保留内层对必填字段、重复键及类型的检查，不先转成会覆盖重复键的 Value。
#[derive(Deserialize)]
struct JsonObject<T> {
    #[serde(flatten)]
    fields: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    schema_version: u32,
    product: String,
    channel: String,
    version: String,
    date: String,
    summary: String,
    published: bool,
    packages: Vec<JsonObject<Package>>,
}

#[derive(Deserialize)]
struct Package {
    platform: String,
    arch: String,
    available: bool,
}

// 同一核心版本的正式版排在 fox.N 之后。只接受这两类版本，不把其他候选当正式版。
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Revision {
    Fox(u64),
    Stable,
}

fn number(s: &str) -> Option<u64> {
    if s.is_empty()
        || (s.starts_with('0') && s.len() != 1)
        || !s.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    s.parse().ok()
}

pub(super) fn version(s: &str) -> Option<([u64; 3], Revision)> {
    if s.len() > 64 {
        return None;
    }
    let (core, revision) = match s.split_once("-fox.") {
        Some((base, n)) => (base, Revision::Fox(number(n)?)),
        None => (s, Revision::Stable),
    };
    let mut parts = core.split('.');
    let core = [
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
    ];
    parts.next().is_none().then_some((core, revision))
}

pub(super) fn calendar_date(s: &str) -> Option<time::Date> {
    if s.len() != 10
        || !s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 4 | 7) {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return None;
    }
    let year = s[..4].parse().ok()?;
    if year == 0 {
        return None;
    }
    let month = time::Month::try_from(s[5..7].parse::<u8>().ok()?).ok()?;
    time::Date::from_calendar_date(year, month, s[8..].parse().ok()?).ok()
}

fn short_chinese_text(s: &str) -> bool {
    let mut has_han = false;
    for (i, c) in s.chars().enumerate() {
        if i >= 280
            || c.is_control()
            || matches!(c, '<' | '>' | '\u{061c}' | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        {
            return false;
        }
        has_han |= matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{2ebef}' | '\u{30000}'..='\u{323af}');
    }
    has_han
}

pub(super) fn eligible_release(
    bytes: &[u8],
    current: &str,
    arch: &str,
) -> NoticeResult<Option<Release>> {
    let JsonObject { fields: doc }: JsonObject<Manifest> =
        serde_json::from_slice(bytes).map_err(|_| INVALID_MANIFEST)?;
    if doc.schema_version != 1
        || calendar_date(&doc.date).is_none()
        || !short_chinese_text(&doc.summary)
    {
        return Err(INVALID_MANIFEST);
    }
    let candidate = version(&doc.version).ok_or(INVALID_MANIFEST)?;
    let installed = version(current).ok_or("无法识别当前应用版本。")?;
    if doc.product != "fox-stars-lab"
        || doc.channel != "friends-macos"
        || !doc.published
        || candidate <= installed
        || !doc
            .packages
            .iter()
            .any(|JsonObject { fields: p }| p.platform == "macos" && p.arch == arch && p.available)
    {
        return Ok(None);
    }
    Ok(Some(Release {
        version: doc.version,
        tag: None,
        date: doc.date,
        summary: doc.summary.trim().to_owned(),
    }))
}
