use crate::v2_ops;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::time::Duration;

const RANKING_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_RANKING_BODY_BYTES: u64 = 2_000_000;
type RankingParser = fn(&str) -> Result<Vec<RankItem>, String>;

#[derive(Debug, Clone)]
pub struct RankItem {
    pub full_name: String,
    pub description: String,
    pub html_url: String,
    pub stars: i64,
}

pub fn parse_github_search(body: &str) -> Result<Vec<RankItem>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|error| format!("GitHub 榜单解析失败：{error}"))?;
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(items
        .into_iter()
        .filter_map(|item| {
            let full_name = item.get("full_name")?.as_str()?.to_owned();
            Some(RankItem {
                full_name,
                description: item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                html_url: item
                    .get("html_url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                stars: item
                    .get("stargazers_count")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
            })
        })
        .take(15)
        .collect())
}

pub fn parse_hn_show(body: &str) -> Result<Vec<RankItem>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|error| format!("HN 榜单解析失败：{error}"))?;
    let hits = value
        .get("hits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(hits
        .into_iter()
        .filter_map(|hit| {
            let title = hit
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let story_url = hit.get("url").and_then(Value::as_str).unwrap_or("");
            let object_id = hit.get("objectID").and_then(Value::as_str).unwrap_or("0");
            let (full_name, html_url) = github_repo(story_url).unwrap_or_else(|| {
                (
                    format!("show-hn/{object_id}"),
                    format!("https://news.ycombinator.com/item?id={object_id}"),
                )
            });
            if title.is_empty() && full_name.starts_with("show-hn/") {
                return None;
            }
            Some(RankItem {
                full_name,
                description: title,
                html_url,
                stars: hit.get("points").and_then(Value::as_i64).unwrap_or(0),
            })
        })
        .take(15)
        .collect())
}

pub fn parse_ossinsight(body: &str) -> Result<Vec<RankItem>, String> {
    let value: Value =
        serde_json::from_str(body).map_err(|error| format!("OSS Insight 解析失败：{error}"))?;
    if value
        .pointer("/data_quality/status")
        .and_then(Value::as_str)
        == Some("unavailable")
    {
        let reason = value
            .pointer("/data_quality/reason")
            .and_then(Value::as_str)
            .unwrap_or("OSS Insight 趋势暂不可用");
        return Err(reason.chars().take(240).collect());
    }
    let rows = value
        .pointer("/data/rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let items = rows
        .into_iter()
        .filter_map(|row| {
            let full_name = row
                .get("repo_name")
                .or_else(|| row.get("full_name"))?
                .as_str()?
                .to_owned();
            Some(RankItem {
                full_name,
                description: row
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                html_url: row
                    .get("html_url")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                stars: row.get("stars").and_then(Value::as_i64).unwrap_or(0),
            })
        })
        .take(15)
        .collect::<Vec<_>>();
    if items.is_empty() {
        return Err("OSS Insight 没有返回可用仓库".to_owned());
    }
    Ok(items)
}

fn github_repo(url: &str) -> Option<(String, String)> {
    let marker = "github.com/";
    let start = url.find(marker)? + marker.len();
    let rest = url[start..].split(['?', '#']).next().unwrap_or("");
    let mut parts = rest.split('/').filter(|part| !part.is_empty());
    let owner = parts.next()?.trim();
    let name = parts.next()?.trim_end_matches(".git");
    if owner.is_empty() || name.is_empty() || owner.eq_ignore_ascii_case("topics") {
        return None;
    }
    Some((
        format!("{owner}/{name}"),
        format!("https://github.com/{owner}/{name}"),
    ))
}

pub fn refresh_default_sources(path: &Path) -> Result<String, String> {
    check_refresh_path(path)?;
    let client = ranking_client_builder()
        .build()
        .map_err(|error| format!("榜单客户端创建失败：{error}"))?;
    refresh_sources(path, |source_id, url, parse| {
        fetch_into(path, source_id, &client, url, parse)
    })
}

fn check_refresh_path(path: &Path) -> Result<(), String> {
    if path
        .parent()
        .is_some_and(crate::dev_guard::is_production_data_dir)
    {
        return Err("拒绝刷新正式库榜单".to_owned());
    }
    Ok(())
}

fn refresh_sources(
    path: &Path,
    fetch: impl Fn(&str, &str, RankingParser) -> String,
) -> Result<String, String> {
    let notes = [
        fetch(
            "github_search",
            "https://api.github.com/search/repositories?q=stars:%3E1000+archived:false&sort=stars&order=desc&per_page=15",
            parse_github_search,
        ),
        fetch(
            "hn_show",
            "https://hn.algolia.com/api/v1/search_by_date?tags=show_hn&hitsPerPage=15",
            parse_hn_show,
        ),
        fetch(
            "ossinsight",
            "https://api.ossinsight.io/v1/trends/repos/?period=past_24_hours",
            parse_ossinsight,
        ),
    ];
    if v2_ops::source_enabled(path, "github_trending_html")? {
        return Err("GitHub Trending 网页抓取被打开了，这不符合默认关闭".to_owned());
    }
    Ok(notes.join("；"))
}

fn ranking_client_builder() -> reqwest::blocking::ClientBuilder {
    reqwest::blocking::Client::builder().user_agent("fox-stars-lab-dev")
}

fn http_get(client: &reqwest::blocking::Client, url: &str) -> Result<String, String> {
    http_get_with_timeout(client, url, RANKING_TIMEOUT)
}

fn http_get_with_timeout(
    client: &reqwest::blocking::Client,
    url: &str,
    timeout: Duration,
) -> Result<String, String> {
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        // 期限覆盖从连接到读完整个正文，不因分块持续到达而重新计时。
        .timeout(timeout)
        .send()
        .map_err(|error| {
            if error.is_timeout() {
                "榜单请求超时"
            } else if error.is_connect() {
                "榜单网络连接失败"
            } else {
                "榜单请求失败"
            }
        })?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("榜单响应状态：HTTP {}", status.as_u16()));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RANKING_BODY_BYTES)
    {
        return Err("榜单响应内容过大".to_owned());
    }
    let mut body = Vec::new();
    response
        .take(MAX_RANKING_BODY_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|error| {
            if error.kind() == ErrorKind::TimedOut
                || error
                    .get_ref()
                    .and_then(|source| source.downcast_ref::<reqwest::Error>())
                    .is_some_and(reqwest::Error::is_timeout)
            {
                "榜单请求超时"
            } else {
                "榜单响应读取失败"
            }
        })?;
    if body.len() as u64 > MAX_RANKING_BODY_BYTES {
        return Err("榜单响应内容过大".to_owned());
    }
    String::from_utf8(body).map_err(|_| "榜单响应不是 UTF-8".to_owned())
}

fn fetch_into(
    path: &Path,
    source_id: &str,
    client: &reqwest::blocking::Client,
    url: &str,
    parse: RankingParser,
) -> String {
    match http_get(client, url) {
        Ok(body) => match parse(&body) {
            Ok(items) => match v2_ops::replace_ranking_snapshot(path, source_id, &items) {
                Ok(count) => format!("{source_id} 写入 {count} 条"),
                Err(error) => {
                    let _ = v2_ops::mark_ranking_error(path, source_id, &error);
                    format!("{source_id} 写入失败")
                }
            },
            Err(error) => {
                let _ = v2_ops::mark_ranking_error(path, source_id, &error);
                format!("{source_id} 保留上次快照：{error}")
            }
        },
        Err(error) => {
            let message = format!("网络失败：{error:?}");
            let _ = v2_ops::mark_ranking_error(path, source_id, &message);
            format!("{source_id} 断网，保留上次快照")
        }
    }
}

#[allow(dead_code)]
pub fn snapshot_id(source_id: &str, stamp: &str) -> String {
    format!(
        "{:x}",
        Sha256::digest(format!("{source_id}:{stamp}").as_bytes())
    )
}

#[cfg(test)]
mod transport_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win01_refresh_uses_native_identity_components_before_io() {
        let roots = [
            Path::new("测试 用户")
                .join("Library")
                .join("Application Support"),
            Path::new("测试 用户").join("AppData").join("Roaming"),
            Path::new("测试 用户.dev").join("有空格"),
            std::path::PathBuf::new(),
        ];
        for base in roots {
            for (id, protected) in [
                (crate::dev_guard::PRODUCTION_BUNDLE_ID, true),
                (crate::dev_guard::DEV_BUNDLE_ID, false),
                ("com.foxwork.fox-stars-lab.verify", false),
                ("prefix-com.foxwork.fox-stars-lab", false),
                ("com.foxwork.fox-stars-lab.preview", false),
            ] {
                let db = base.join(id).join("fixture.sqlite3");
                assert_eq!(check_refresh_path(&db).is_err(), protected, "{db:?}");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn win01_windows_drive_unc_and_extended_paths() {
        for root in [
            r"C:\合成账号\中文 用户.dev\AppData\Roaming",
            r"\\fixture\share\中文 空间",
            r"\\?\C:\长路径\中文 用户",
        ] {
            let base = Path::new(root);
            assert!(
                check_refresh_path(&base.join("COM.FOXWORK.FOX-STARS-LAB").join("db")).is_err()
            );
            assert!(
                check_refresh_path(&base.join(crate::dev_guard::DEV_BUNDLE_ID).join("db")).is_ok()
            );
        }
    }

    #[test]
    fn parsers_keep_real_names_and_ossinsight_outage_is_an_error() {
        let github = parse_github_search(r#"{"items":[{"full_name":"fox/tool","description":"整理链接","html_url":"https://github.com/fox/tool","stargazers_count":3}]}"#).unwrap();
        assert_eq!(github[0].full_name, "fox/tool");
        let hn = parse_hn_show(r#"{"hits":[{"title":"Show HN: 工具","url":"https://github.com/fox/tool","objectID":"9","points":4}]}"#).unwrap();
        assert_eq!(hn[0].full_name, "fox/tool");
        let error = parse_ossinsight(
            r#"{"data_quality":{"status":"unavailable","reason":"事件源不可用"}}"#,
        )
        .unwrap_err();
        assert!(error.contains("不可用"));
    }
}
