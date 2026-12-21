use crate::auth;
use url::Url;

/// 只有校验过的 API 地址才能进入带凭据的传输；该传输对 API 地址逐跳限同源，PUT 不跟随跳转。
pub(super) struct ApiUrl(Url);

impl ApiUrl {
    pub(super) fn parse(input: &str) -> Result<Self, String> {
        super::https_url_on(input, "api.github.com")
            .map(Self)
            .ok_or_else(|| "不允许向此地址发送 GitHub 认证信息。".to_owned())
    }

    pub(super) fn get(&self, token: &str, accept: &str) -> Result<String, String> {
        auth::github_api_get(token, self.0.as_str(), accept)
    }

    pub(super) fn get_optional(&self, token: &str, accept: &str) -> Result<Option<String>, String> {
        auth::github_api_get_optional(token, self.0.as_str(), accept)
    }

    pub(super) fn post(&self, token: &str, accept: &str, body: &str) -> Result<String, String> {
        auth::github_api_post(token, self.0.as_str(), accept, body)
    }

    pub(super) fn put_empty(&self, token: &str, accept: &str) -> Result<(), auth::PutError> {
        auth::github_api_put_empty(token, self.0.as_str(), accept)
    }
}
