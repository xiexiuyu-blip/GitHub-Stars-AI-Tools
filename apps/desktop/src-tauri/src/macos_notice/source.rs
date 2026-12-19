use super::NoticeResult;
use sha2::{Digest, Sha256};
use url::Url;

const BAD_SOURCE: &str = "更新来源配置无效，请联系发布者。";

#[derive(Clone, Copy, Default)]
pub(super) struct Publisher<'a> {
    pub(super) origin: Option<&'a str>,
    pub(super) url: Option<&'a str>,
}

// Rust 会跟踪 option_env! 的构建输入。启动时不读进程环境，也不从窗口接收地址。
pub(super) const BUILD: Publisher<'static> = Publisher {
    origin: option_env!("FSL_MACOS_NOTICE_ORIGIN"),
    url: option_env!("FSL_MACOS_NOTICE_URL"),
};

impl Publisher<'_> {
    pub(super) fn endpoint(self) -> NoticeResult<Option<Url>> {
        let pair = (
            self.origin.filter(|s| !s.is_empty()),
            self.url.filter(|s| !s.is_empty()),
        );
        match pair {
            (None, None) => Ok(None),
            (Some(origin), Some(endpoint)) => {
                let approved = fixed_https(origin, true)?;
                let url = fixed_https(endpoint, false)?;
                if url.origin() != approved.origin() {
                    return Err(BAD_SOURCE);
                }
                Ok(Some(url))
            }
            _ => Err(BAD_SOURCE),
        }
    }
}

// 此处只校验字面值，绝不解析 DNS。真正联网前要再校验并固定该域名的全部解析结果。
fn fixed_https(raw: &str, origin_only: bool) -> NoticeResult<Url> {
    if raw.len() > 2048
        || raw.contains(['?', '#', '\\'])
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(BAD_SOURCE);
    }
    let rest = raw.strip_prefix("https://").ok_or(BAD_SOURCE)?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty() || authority.contains('@') || (origin_only && !path.is_empty()) {
        return Err(BAD_SOURCE);
    }
    let url = Url::parse(raw).map_err(|_| BAD_SOURCE)?;
    let host = url.domain().ok_or(BAD_SOURCE)?;
    if url.port_or_known_default() != Some(443)
        || (!origin_only && url.path().ends_with('/'))
        || host.len() > 253
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(BAD_SOURCE);
    }
    crate::capture::url_is_safe(url.as_str()).map_err(|_| BAD_SOURCE)?;
    Ok(url)
}

pub(super) fn key(url: &Url) -> String {
    // 地址或路径变化即隔离旧跳过/稍后记录；不把源地址传给窗口或写进偏好。
    format!(
        "friends-macos-v1:{:x}",
        Sha256::digest(url.as_str().as_bytes())
    )
}
