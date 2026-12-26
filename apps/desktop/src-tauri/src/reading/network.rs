//! 按身份和资源共享 GitHub 预算。请求头只存在于当前调用，连接池不存账号。
use super::{digest, now, transport};
use crate::web_fetch::{FetchError, FetchErrorKind, HttpFetcher, HttpResponse};
use std::{
    collections::HashMap,
    path::Path,
    sync::{LazyLock, Mutex},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Resource {
    Core,
    Search,
}
#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct Budget {
    pub remaining: Option<u32>,
    pub reset: i64,
    pub blocked: i64,
    failures: u8,
}

impl Budget {
    fn update(&mut self, res: &HttpResponse, at: i64) {
        let get = |key: &str| {
            res.headers
                .iter()
                .rev()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v.trim())
        };
        let retry = get("retry-after")
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|t| *t >= 0);
        let reset = get("x-ratelimit-reset")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or_default();
        let left = get("x-ratelimit-remaining").and_then(|v| v.parse::<u32>().ok());
        let limited = res.status == 429
            || (res.status == 403
                && (retry.is_some()
                    || left == Some(0)
                    || res.body.to_ascii_lowercase().contains("rate limit")));
        // 同一时间窗的晚回包不能增加余量。旧窗的响应也不能覆盖已开始的新窗。
        if self.reset > at && reset > 0 && reset < self.reset {
            return;
        }
        self.remaining = if reset > at && reset == self.reset {
            match (self.remaining, left) {
                (Some(n), Some(m)) => Some(n.min(m)),
                _ => left,
            }
        } else {
            left
        };
        self.reset = reset;
        if limited || left == Some(0) {
            let fallback = 60i64 << self.failures.min(4);
            let next = if left == Some(0) { reset } else { 0 }
                .max(at.saturating_add(retry.unwrap_or_default()));
            self.blocked = self.blocked.max(if next > at {
                next
            } else {
                at.saturating_add(fallback)
            });
            self.failures = self.failures.saturating_add(1);
        } else if (200..400).contains(&res.status) {
            self.failures = 0;
        }
    }

    fn admit(&mut self, at: i64) -> Result<(), String> {
        if self.blocked > at {
            return Err(format!(
                "GitHub 暂时限制了请求，请在 {} 秒后再试。",
                self.blocked.saturating_sub(at)
            ));
        }
        if self.reset > 0 && self.reset <= at || self.blocked > 0 && self.blocked <= at {
            self.remaining = None;
            self.blocked = 0;
        }
        self.remaining = self.remaining.map(|n| n.saturating_sub(1));
        Ok(())
    }
}

type Limits = HashMap<(String, Resource), Budget>;
static LIMITS: LazyLock<Mutex<Limits>> = LazyLock::new(Default::default);
pub(crate) struct Github {
    key: String,
    token: Option<String>,
}
impl Github {
    pub fn current(path: &Path) -> Result<Self, String> {
        let account = super::account(path)?;
        let token = account
            .as_ref()
            .map(|_| crate::auth::require_github_token())
            .transpose()?;
        Ok(Self::new(token))
    }
    pub(crate) fn new(token: Option<String>) -> Self {
        Self {
            key: token
                .as_deref()
                .map(digest)
                .unwrap_or_else(|| "anonymous".to_owned()),
            token,
        }
    }
    pub(crate) fn identity(&self) -> &str {
        &self.key
    }
    pub(crate) fn authenticated(&self) -> bool {
        self.token.is_some()
    }
    pub(crate) fn remaining(&self, kind: Resource) -> Option<u32> {
        let entry = LIMITS
            .lock()
            .ok()?
            .get(&(self.key.clone(), kind))
            .copied()?;
        if !self.authenticated() || entry.blocked > now() || entry.reset > 0 && entry.reset <= now()
        {
            None
        } else {
            entry.remaining
        }
    }
    pub(crate) fn get(&self, path: &str, etag: Option<&str>) -> Result<HttpResponse, Failure> {
        self.with_floor(path, etag, 0)
    }
    pub(crate) fn with_floor(
        &self,
        path: &str,
        etag: Option<&str>,
        floor: u32,
    ) -> Result<HttpResponse, Failure> {
        if !path.starts_with('/') || path.starts_with("//") || path.len() > 4096 {
            return Err(Failure::Invalid);
        }
        let resource = if path.starts_with("/search/") {
            Resource::Search
        } else {
            Resource::Core
        };
        let url = url::Url::parse(&format!("https://api.github.com{path}"))
            .map_err(|_| Failure::Invalid)?;
        if url.host_str() != Some("api.github.com") || url.fragment().is_some() {
            return Err(Failure::Invalid);
        }
        {
            let mut limits = LIMITS.lock().map_err(|_| Failure::Invalid)?;
            let state = limits.entry((self.key.clone(), resource)).or_default();
            if floor > 0
                && (!self.authenticated()
                    || state.remaining.unwrap_or(0) <= floor
                    || state.reset > 0 && state.reset <= now())
            {
                return Err(Failure::Wait(crate::discover_nl_search::remote::LOW.into()));
            }
            state.admit(now()).map_err(Failure::Wait)?;
        }
        let res = transport::api(url, self.token.as_deref(), etag)?;
        let actual = match header(&res, "x-ratelimit-resource") {
            Some("search") => Resource::Search,
            Some("core") => Resource::Core,
            _ => resource,
        };
        let mut limits = LIMITS.lock().map_err(|_| Failure::Invalid)?;
        let state = limits.entry((self.key.clone(), actual)).or_default();
        state.update(&res, now());
        if matches!(res.status, 403 | 429) && state.blocked > now() {
            return Err(Failure::Wait(format!(
                "GitHub 暂时限制了请求，请在 {} 秒后再试。",
                state.blocked.saturating_sub(now())
            )));
        }
        Ok(res)
    }
}

pub(crate) fn header<'a>(res: &'a HttpResponse, key: &str) -> Option<&'a str> {
    res.headers
        .iter()
        .rev()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

#[derive(Debug)]
pub(crate) enum Failure {
    Offline,
    Invalid,
    Missing,
    Revoked,
    Wait(String),
}
impl Failure {
    pub fn message(self) -> String {
        match self {
            Self::Wait(s) => s,
            Self::Offline => "无法连接 GitHub，请检查网络后再试。".into(),
            Self::Invalid => super::source::PRIVATE.into(),
            Self::Revoked => format!("项目公开身份已失效。{}", super::source::PRIVATE),
            Self::Missing => "该项目暂时没有这份公开说明。".into(),
        }
    }
}

pub(crate) trait PublicApi {
    fn fetch(&self, path: &str, etag: Option<&str>) -> Result<HttpResponse, Failure>;
}
impl PublicApi for Github {
    fn fetch(&self, path: &str, etag: Option<&str>) -> Result<HttpResponse, Failure> {
        self.get(path, etag)
    }
}

// 旧榜单仍可读取网站，GitHub API 与详情、搜索使用同一身份和余量。
impl HttpFetcher for Github {
    fn get(&self, raw: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, FetchError> {
        if let Some(path) = raw.strip_prefix("https://api.github.com/") {
            if self.authenticated()
                && !headers
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case("authorization"))
            {
                return Err(FetchError {
                    kind: FetchErrorKind::Other,
                    message: "GitHub 身份已失效，请重新连接。".into(),
                });
            }
            let etag = headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("if-none-match"))
                .map(|(_, v)| *v);
            return self.get(&format!("/{path}"), etag).map_err(|e| FetchError {
                kind: FetchErrorKind::Other,
                message: e.message(),
            });
        }
        crate::web_fetch::ReqwestFetcher.get(raw, headers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_ip_does_not_gain_remaining_from_older_out_of_order_headers() {
        let mut budget = Budget::default();
        for (n, r) in [("101", "200"), ("98", "200"), ("99", "200"), ("125", "175")] {
            budget.update(
                &HttpResponse {
                    status: 200,
                    headers: vec![
                        ("x-ratelimit-reset".into(), r.into()),
                        ("x-ratelimit-remaining".into(), n.into()),
                    ],
                    body: String::new(),
                },
                100,
            );
        }
        assert_eq!(budget.remaining, Some(98));
        budget.admit(101).unwrap();
        assert_eq!(budget.remaining, Some(97));
    }
    #[test]
    fn separate_quotas_do_not_reset_or_refund_and_seconds_use_the_later_header() {
        let response = |status, remaining: &str, retry: &str| HttpResponse {
            status,
            headers: vec![
                ("X-RateLimit-Remaining".into(), remaining.into()),
                ("Retry-After".into(), retry.into()),
                ("x-ratelimit-reset".into(), "150".into()),
            ],
            body: String::new(),
        };
        let mut s = Budget::default();
        s.update(&response(200, "110", ""), 100);
        s.admit(101).unwrap();
        assert_eq!(s.remaining, Some(109));
        s.update(&response(403, "109", "25"), 102);
        assert!(s.admit(126).is_err());
        s.admit(127).unwrap();
        for code in [200, 403, 429] {
            s.update(&response(code, "0", "40"), 130);
            assert!(s.admit(169).is_err());
            s.admit(170).unwrap();
        }
        s.update(&response(429, "", ""), 200);
        assert!(s.admit(259).is_err());
        for code in [401, 403, 422] {
            let mut normal = Budget::default();
            normal.update(&response(code, "20", ""), 200);
            normal.admit(200).unwrap();
        }
        let a = Github::new(Some("synthetic-a".into()));
        let b = Github::new(Some("synthetic-b".into()));
        LIMITS.lock().unwrap().insert(
            (a.key.clone(), Resource::Search),
            Budget {
                remaining: Some(3),
                ..Default::default()
            },
        );
        assert_eq!(a.remaining(Resource::Search), Some(3));
        assert_eq!(a.remaining(Resource::Core), None);
        assert_eq!(b.remaining(Resource::Search), None);
        assert_eq!(Github::new(None).key, Github::new(None).key);
    }
}
