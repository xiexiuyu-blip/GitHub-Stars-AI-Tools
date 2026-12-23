use reqwest::blocking::{Client, ClientBuilder, RequestBuilder, Response};
use std::io::Read;
use std::time::Duration;

const RAW_HOST: &str = "gist.githubusercontent.com";
const MAX_BYTES: usize = 16 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(45);

// 原文路径可能标识非公开 Gist。使用独立的匿名 GET，不回显 URL 或响应体，不跟随跳转。
pub(super) fn read(url: &str) -> Result<String, String> {
    let response = raw_request(url)?.send().map_err(|error| {
        if error.is_timeout() {
            "GitHub Gist 原文读取超时。"
        } else {
            "GitHub Gist 原文请求失败。"
        }
        .to_owned()
    })?;
    read_response(response)
}

fn raw_request(input: &str) -> Result<RequestBuilder, String> {
    let url = super::https_url_on(input, RAW_HOST)
        .filter(|url| url.query().is_none() && url.fragment().is_none())
        .ok_or_else(|| "GitHub Gist 原文地址无效。".to_owned())?;
    Ok(raw_client(Client::builder())?.get(url).timeout(TIMEOUT))
}

fn raw_client(builder: ClientBuilder) -> Result<Client, String> {
    builder
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Fox-Stars-Lab")
        .connect_timeout(Duration::from_secs(12))
        .timeout(TIMEOUT)
        .build()
        .map_err(|_| "GitHub Gist 原文请求初始化失败。".to_owned())
}

fn read_response(response: Response) -> Result<String, String> {
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!(
            "GitHub Gist 原文读取失败（HTTP {}）。",
            response.status().as_u16()
        ));
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_BYTES as u64)
    {
        return Err("GitHub Gist 原文超过大小限制。".to_owned());
    }
    read_text(response, MAX_BYTES)
}

fn read_text(reader: impl Read, limit: usize) -> Result<String, String> {
    let mut bytes = Vec::new();
    reader
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "GitHub Gist 原文读取失败。".to_owned())?;
    if bytes.len() > limit {
        return Err("GitHub Gist 原文超过大小限制。".to_owned());
    }
    String::from_utf8(bytes).map_err(|_| "GitHub Gist 原文不是有效 UTF-8 文本。".to_owned())
}

#[cfg(test)]
mod tests;
