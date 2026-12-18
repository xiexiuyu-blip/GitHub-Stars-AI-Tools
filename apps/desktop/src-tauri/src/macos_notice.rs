//! 朋友试用版仅展示更新信息，独立于安装器；配置模式和未配置构建均不初始化网络。
mod manifest;
mod source;
mod transport;

#[cfg(test)]
mod tests;

use serde::Serialize;
use source::Publisher;
use std::future::Future;
use tauri::ipc::{InvokeBody, Request};

const INVALID_MANIFEST: &str = "版本清单格式有误。";
type NoticeResult<T> = Result<T, &'static str>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Config,
    Check,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Unsupported,
    Unconfigured,
    Configured,
    Current,
    Available,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Notice {
    status: Status,
    current_version: String,
    architecture: String,
    source_key: Option<String>,
    release: Option<manifest::Release>,
}

fn parse_mode(body: &InvokeBody) -> NoticeResult<Mode> {
    // Tauri 默认忽略多余的键。这里收紧契约，也不把非法参数值拼进错误。
    if let InvokeBody::Json(serde_json::Value::Object(fields)) = body {
        if fields.len() == 1 {
            match fields.get("mode").and_then(|value| value.as_str()) {
                Some("config") => return Ok(Mode::Config),
                Some("check") => return Ok(Mode::Check),
                _ => {}
            }
        }
    }
    Err("更新检查参数无效。")
}

async fn evaluate<F, Fut>(
    mode: Mode,
    platform: &str,
    arch: &str,
    current: &str,
    publisher: Publisher<'_>,
    read: F,
) -> NoticeResult<Notice>
where
    F: FnOnce(url::Url) -> Fut,
    Fut: Future<Output = NoticeResult<Vec<u8>>>,
{
    let mut notice = Notice {
        status: Status::Unsupported,
        current_version: current.to_owned(),
        architecture: arch.to_owned(),
        source_key: None,
        release: None,
    };
    if platform != "macos" || !matches!(arch, "aarch64" | "x86_64") {
        return Ok(notice);
    }
    let Some(url) = publisher.endpoint()? else {
        notice.status = Status::Unconfigured;
        return Ok(notice);
    };
    notice.source_key = Some(source::key(&url));
    notice.status = match mode {
        Mode::Config => Status::Configured,
        Mode::Check => {
            notice.release = manifest::eligible_release(&read(url).await?, current, arch)?;
            if notice.release.is_some() {
                Status::Available
            } else {
                // 只表示这份清单没有适配本机的新版，不代表全渠道最新。
                Status::Current
            }
        }
    };
    Ok(notice)
}

#[tauri::command]
pub(crate) async fn macos_update_notice(
    app: tauri::AppHandle,
    request: Request<'_>,
) -> Result<Notice, &'static str> {
    evaluate(
        parse_mode(request.body())?,
        std::env::consts::OS,
        std::env::consts::ARCH,
        &app.package_info().version.to_string(),
        source::BUILD,
        transport::read,
    )
    .await
}
