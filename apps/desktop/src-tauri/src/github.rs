mod api;
mod gist_raw;
#[cfg(test)]
mod request_tests;

use api::ApiUrl;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

const STARRED_REPOSITORIES_API: &str = "https://api.github.com/user/starred";
const STAR_REPOSITORY_API: &str = "https://api.github.com/user/starred";
const STARRED_ACCEPT: &str = "application/vnd.github.star+json";
const README_ACCEPT: &str = "application/vnd.github+json";
const GIST_API: &str = "https://api.github.com/gists";
const SEARCH_REPOSITORIES_API: &str = "https://api.github.com/search/repositories";
const REPOSITORIES_API: &str = "https://api.github.com/repos";
const REPOSITORY_BY_ID_API: &str = "https://api.github.com/repositories";
pub(crate) const ANNOTATION_GIST_FILE: &str = "fox-stars-lab-annotations.json";
pub(crate) const REPOSITORY_LIBRARY_GIST_FILE: &str = "fox-stars-lab-repositories.json";
const PAGE_SIZE: u16 = 100;

fn https_url_on(input: &str, host: &str) -> Option<url::Url> {
    url::Url::parse(input).ok().filter(|url| {
        url.scheme() == "https"
            && url.host_str() == Some(host)
            && url.port_or_known_default() == Some(443)
            && url.username().is_empty()
            && url.password().is_none()
    })
}

pub fn starred_page_size() -> usize {
    PAGE_SIZE as usize
}

#[derive(Debug, Clone, PartialEq)]
pub struct StarredRepository {
    pub id: String,
    pub account_id: String,
    pub owner: String,
    pub name: String,
    pub full_name: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub topics_json: String,
    pub html_url: String,
    pub stars_count: u64,
    pub forks_count: u64,
    pub starred_at: String,
    pub pushed_at: Option<String>,
    pub license_spdx: Option<String>,
    pub license_name: Option<String>,
    /// GitHub `archived`。键不存在或 `null` 是 `None`（不知道）；`true` / `false` 原样。
    pub archived: Option<bool>,
}

impl StarredRepository {
    pub(crate) fn github_repository_id(&self) -> Option<&str> {
        crate::repository_snapshot::github_id(&self.account_id, &self.id)
    }
}

type StarLocks = HashMap<(PathBuf, String), Weak<Mutex<()>>>;
static STAR_LOCKS: OnceLock<Mutex<StarLocks>> = OnceLock::new();

/// 串行同一账号的 Star 写入和全量对账，避免全量扫描使用本次操作前的远端快照。
pub(crate) fn star_reconciliation_lock(
    database_path: &Path,
    account_id: &str,
) -> Result<Arc<Mutex<()>>, String> {
    let mut locks = STAR_LOCKS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .map_err(|_| "GitHub 收藏操作暂不可用。".to_owned())?;
    locks.retain(|_, lock| lock.strong_count() > 0);
    let entry = locks
        .entry((database_path.to_path_buf(), account_id.to_owned()))
        .or_default();
    if let Some(lock) = entry.upgrade() {
        return Ok(lock);
    }
    let lock = Arc::new(Mutex::new(()));
    *entry = Arc::downgrade(&lock);
    Ok(lock)
}

#[derive(Debug, Clone)]
pub struct ReadmeDocument {
    pub repo_id: String,
    pub raw_markdown: String,
    pub content_hash: String,
    pub source_path: String,
    pub fetched_at: String,
}

#[derive(Debug, Clone)]
pub struct GistExportResult {
    pub gist_id: String,
    pub html_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubRepositoryRecommendation {
    pub candidate_id: Option<String>,
    pub candidate_status: Option<String>,
    pub candidate_updated_at: Option<String>,
    pub candidate_category: Option<String>,
    pub full_name: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub topics: Vec<String>,
    pub html_url: String,
    pub stars_count: u64,
    pub forks_count: u64,
    pub pushed_at: Option<String>,
}

#[derive(Deserialize)]
struct GistFileResponse {
    content: Option<String>,
    raw_url: Option<String>,
    truncated: Option<bool>,
}

#[derive(Deserialize)]
struct GistResponse {
    id: String,
    html_url: String,
    files: std::collections::HashMap<String, GistFileResponse>,
}

#[derive(Deserialize)]
struct GitHubReadmeResponse {
    path: String,
    content: String,
    encoding: String,
}

#[derive(Deserialize)]
struct StarredRepositoryItem {
    starred_at: String,
    repo: GitHubRepository,
}

/// 键存在（哪怕值是 null）就返回 `Some(..)`；键不存在时 serde 用 default，得到外层 `None`。
fn deserialize_present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
struct GitHubLicense {
    #[serde(default)]
    spdx_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct GitHubRepository {
    id: u64,
    name: String,
    full_name: String,
    description: Option<String>,
    language: Option<String>,
    topics: Option<Vec<String>>,
    html_url: String,
    stargazers_count: u64,
    forks_count: u64,
    pushed_at: Option<String>,
    /// 三种情况要分开：没有这个键 = 不知道（外层 None）；`null` = GitHub 说这个仓库没有声明许可证（`Some(None)`）；
    /// 有对象 = 有许可证。落库时「没声明」存成空串，「不知道」存成 NULL，详情才能说「未声明」而不是留空。
    #[serde(default, deserialize_with = "deserialize_present")]
    license: Option<Option<GitHubLicense>>,
    /// 键不存在或 `null` 都是 `None`。只有 JSON 布尔才写成 `Some`。
    #[serde(default)]
    archived: Option<bool>,
    owner: GitHubOwner,
}

#[derive(Deserialize)]
struct GitHubSearchRepositoryResponse {
    total_count: usize,
    items: Vec<GitHubSearchRepositoryItem>,
}

#[derive(Deserialize)]
struct GitHubSearchRepositoryItem {
    full_name: String,
    description: Option<String>,
    language: Option<String>,
    topics: Option<Vec<String>>,
    html_url: String,
    stargazers_count: u64,
    forks_count: u64,
    pushed_at: Option<String>,
}

#[derive(Deserialize)]
struct GitHubOwner {
    login: String,
}

pub fn fetch_readme(
    token: &str,
    repo_id: &str,
    full_name: &str,
) -> Result<Option<ReadmeDocument>, String> {
    let url = format!("https://api.github.com/repos/{full_name}/readme");
    let body = match ApiUrl::parse(&url)?.get_optional(token, README_ACCEPT)? {
        Some(body) => body,
        None => return Ok(None),
    };
    let readme = serde_json::from_str::<GitHubReadmeResponse>(&body)
        .map_err(|error| format!("GitHub README 响应解析失败：{error}"))?;

    if !readme.encoding.eq_ignore_ascii_case("base64") {
        return Err(format!(
            "GitHub README 使用了不支持的编码：{}",
            readme.encoding
        ));
    }

    let normalized_content = readme.content.replace(['\n', '\r'], "");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(normalized_content)
        .map_err(|error| format!("GitHub README 解码失败：{error}"))?;
    let raw_markdown =
        String::from_utf8(bytes).map_err(|_| "GitHub README 不是有效 UTF-8 文本".to_owned())?;
    let content_hash = sha256_hex(raw_markdown.as_bytes());

    Ok(Some(ReadmeDocument {
        repo_id: repo_id.to_owned(),
        raw_markdown,
        content_hash,
        source_path: readme.path,
        fetched_at: current_iso_timestamp()?,
    }))
}

pub fn create_annotation_gist(
    token: &str,
    snapshot_json: &str,
) -> Result<GistExportResult, String> {
    create_gist(
        token,
        ANNOTATION_GIST_FILE,
        "Fox Stars Lab annotation snapshot",
        snapshot_json,
    )
}

pub fn create_repository_library_gist(
    token: &str,
    snapshot_json: &str,
) -> Result<GistExportResult, String> {
    create_gist(
        token,
        REPOSITORY_LIBRARY_GIST_FILE,
        "Fox Stars Lab repository library snapshot",
        snapshot_json,
    )
}

fn create_gist(
    token: &str,
    file_name: &str,
    description: &str,
    snapshot_json: &str,
) -> Result<GistExportResult, String> {
    let mut files = serde_json::Map::new();
    files.insert(
        file_name.to_owned(),
        serde_json::json!({ "content": snapshot_json }),
    );
    let body = serde_json::json!({
        "description": description,
        "public": false,
        "files": files,
    })
    .to_string();
    let response_body = ApiUrl::parse(GIST_API)?.post(token, README_ACCEPT, &body)?;
    let response = parse_gist(&response_body)?;

    Ok(GistExportResult {
        gist_id: response.id,
        html_url: response.html_url,
    })
}

pub fn fetch_annotation_gist(token: &str, gist_id: &str) -> Result<String, String> {
    fetch_gist_file(
        token,
        gist_id,
        ANNOTATION_GIST_FILE,
        "Gist 中没有 Fox Stars Lab 注解快照文件",
        "Gist 注解快照内容为空，且没有可读取的原始文件地址",
    )
}

pub fn fetch_repository_library_gist(token: &str, gist_id: &str) -> Result<String, String> {
    fetch_gist_file(
        token,
        gist_id,
        REPOSITORY_LIBRARY_GIST_FILE,
        "Gist 中没有 Fox Stars Lab 仓库快照文件",
        "Gist 仓库快照内容为空，且没有可读取的原始文件地址",
    )
}

fn fetch_gist_file(
    token: &str,
    gist_id: &str,
    file_name: &str,
    missing_message: &str,
    empty_message: &str,
) -> Result<String, String> {
    let url = format!("{GIST_API}/{gist_id}");
    let body = ApiUrl::parse(&url)?.get(token, README_ACCEPT)?;
    read_gist_content(
        &body,
        file_name,
        missing_message,
        empty_message,
        gist_raw::read,
    )
}

fn parse_gist(body: &str) -> Result<GistResponse, String> {
    serde_json::from_str(body).map_err(|error| {
        format!(
            "GitHub Gist 响应解析失败（第 {} 行，第 {} 列）。",
            error.line(),
            error.column()
        )
    })
}

fn read_gist_content(
    body: &str,
    file_name: &str,
    missing_message: &str,
    empty_message: &str,
    read_raw: impl FnOnce(&str) -> Result<String, String>,
) -> Result<String, String> {
    let file = parse_gist(body)?
        .files
        .remove(file_name)
        .ok_or_else(|| missing_message.to_owned())?;
    if file.truncated != Some(true) {
        if let Some(content) = file.content {
            return Ok(content);
        }
    }

    let raw_url = file
        .raw_url
        .as_deref()
        .ok_or_else(|| empty_message.to_owned())?;
    read_raw(raw_url)
}

pub fn search_repositories(
    token: &str,
    query: &str,
    per_page: usize,
) -> Result<Vec<GitHubRepositoryRecommendation>, String> {
    Ok(search_repository_page(token, query, "stars", "desc", 1, per_page.clamp(1, 30))?.items)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitHubRepositorySearchPage {
    pub total_count: usize,
    pub items: Vec<GitHubRepositoryRecommendation>,
}

pub fn search_repository_page(
    token: &str,
    query: &str,
    sort: &str,
    order: &str,
    page: usize,
    per_page: usize,
) -> Result<GitHubRepositorySearchPage, String> {
    let normalized_query = query.trim();
    if normalized_query.is_empty() {
        return Ok(GitHubRepositorySearchPage {
            total_count: 0,
            items: Vec::new(),
        });
    }

    let url = build_repository_search_page_url(normalized_query, sort, order, page, per_page)?;
    let body = ApiUrl::parse(&url)?.get(token, README_ACCEPT)?;
    let response = serde_json::from_str::<GitHubSearchRepositoryResponse>(&body)
        .map_err(|error| format!("GitHub 搜索响应解析失败：{error}"))?;

    Ok(GitHubRepositorySearchPage {
        total_count: response.total_count,
        items: response
            .items
            .into_iter()
            .map(|item| GitHubRepositoryRecommendation {
                candidate_id: None,
                candidate_status: None,
                candidate_updated_at: None,
                candidate_category: None,
                full_name: item.full_name,
                description: item.description,
                language: item.language,
                topics: item.topics.unwrap_or_default(),
                html_url: item.html_url,
                stars_count: item.stargazers_count,
                forks_count: item.forks_count,
                pushed_at: item.pushed_at,
            })
            .collect(),
    })
}

pub(crate) fn star_repository(token: &str, full_name: &str) -> Result<(), crate::auth::PutError> {
    let url = repository_url(STAR_REPOSITORY_API, full_name)
        .and_then(|url| ApiUrl::parse(&url))
        .map_err(crate::auth::PutError::Rejected)?;
    url.put_empty(token, README_ACCEPT)
}

pub(crate) fn repository_is_starred(token: &str, full_name: &str) -> Result<bool, String> {
    ApiUrl::parse(&repository_url(STAR_REPOSITORY_API, full_name)?)?
        .get_optional(token, README_ACCEPT)
        .map(|response| response.is_some())
}

pub(crate) fn fetch_repository(
    token: &str,
    account_id: &str,
    full_name: &str,
) -> Result<StarredRepository, String> {
    fetch_repository_at(
        token,
        account_id,
        &repository_url(REPOSITORIES_API, full_name)?,
    )
}

pub(crate) fn fetch_repository_by_id(
    token: &str,
    account_id: &str,
    id: u64,
) -> Result<StarredRepository, String> {
    fetch_repository_at(token, account_id, &format!("{REPOSITORY_BY_ID_API}/{id}"))
}

fn fetch_repository_at(
    token: &str,
    account_id: &str,
    url: &str,
) -> Result<StarredRepository, String> {
    let body = ApiUrl::parse(url)?.get(token, README_ACCEPT)?;
    let repo: GitHubRepository =
        serde_json::from_str(&body).map_err(|error| format!("GitHub 仓库信息解析失败：{error}"))?;
    map_starred_repository(
        account_id,
        StarredRepositoryItem {
            starred_at: current_iso_timestamp()?,
            repo,
        },
    )
}

fn repository_url(base: &str, full_name: &str) -> Result<String, String> {
    let (owner, name) = split_repository_full_name(full_name)?;
    Ok(format!(
        "{base}/{owner}/{name}",
        owner = percent_encode(owner),
        name = percent_encode(name),
    ))
}

fn build_repository_search_page_url(
    query: &str,
    sort: &str,
    order: &str,
    page: usize,
    per_page: usize,
) -> Result<String, String> {
    if !matches!(sort, "stars" | "forks" | "help-wanted-issues" | "updated") {
        return Err("GitHub 搜索排序字段无效".to_owned());
    }
    if !matches!(order, "asc" | "desc") {
        return Err("GitHub 搜索排序方向无效".to_owned());
    }

    Ok(format!(
        "{SEARCH_REPOSITORIES_API}?q={query}&sort={sort}&order={order}&page={page}&per_page={per_page}",
        query = percent_encode(query.trim()),
        page = page.max(1),
        per_page = per_page.clamp(1, 100),
    ))
}

fn split_repository_full_name(full_name: &str) -> Result<(&str, &str), String> {
    let normalized = full_name.trim();
    let Some((owner, name)) = normalized.split_once('/') else {
        return Err("GitHub 仓库名称必须是 owner/repo 格式".to_owned());
    };
    let owner = owner.trim();
    let name = name.trim();
    if [owner, name]
        .iter()
        .any(|part| matches!(*part, "" | "." | "..") || part.contains('/'))
    {
        return Err("GitHub 仓库名称必须是 owner/repo 格式".to_owned());
    }
    Ok((owner, name))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn percent_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn current_iso_timestamp() -> Result<String, String> {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|error| format!("系统时间格式化失败：{error}"))
}

pub fn fetch_starred_repositories_page(
    token: &str,
    account_id: &str,
    page: u32,
) -> Result<Vec<StarredRepository>, String> {
    let url = format!(
        "{STARRED_REPOSITORIES_API}?per_page={PAGE_SIZE}&page={page}&sort=created&direction=desc"
    );
    let body = ApiUrl::parse(&url)?.get(token, STARRED_ACCEPT)?;
    parse_starred_repositories(account_id, &body)
}

fn parse_starred_repositories(
    account_id: &str,
    body: &str,
) -> Result<Vec<StarredRepository>, String> {
    let items = serde_json::from_str::<Vec<StarredRepositoryItem>>(body)
        .map_err(|error| format!("GitHub Stars 响应解析失败：{error}"))?;

    items
        .into_iter()
        .map(|item| map_starred_repository(account_id, item))
        .collect()
}

fn map_starred_repository(
    account_id: &str,
    item: StarredRepositoryItem,
) -> Result<StarredRepository, String> {
    let topics_json = serde_json::to_string(&item.repo.topics.unwrap_or_default())
        .map_err(|error| format!("GitHub Topics 序列化失败：{error}"))?;
    let (license_spdx, license_name) = match item.repo.license {
        Some(Some(license)) => (license.spdx_id, license.name),
        // GitHub 明确说没有许可证：存成空串，和「还没同步」（NULL）区分开
        Some(None) => (Some(String::new()), None),
        None => (None, None),
    };

    Ok(StarredRepository {
        id: repository_local_id(account_id, item.repo.id),
        account_id: account_id.to_owned(),
        owner: item.repo.owner.login,
        name: item.repo.name,
        full_name: item.repo.full_name,
        description: item.repo.description,
        language: item.repo.language,
        topics_json,
        html_url: item.repo.html_url,
        stars_count: item.repo.stargazers_count,
        forks_count: item.repo.forks_count,
        starred_at: item.starred_at,
        pushed_at: item.repo.pushed_at,
        license_spdx,
        license_name,
        archived: item.repo.archived,
    })
}

fn repository_local_id(account_id: &str, github_repository_id: u64) -> String {
    format!("{account_id}:{github_repository_id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_local_id_is_scoped_by_account() {
        assert_eq!(repository_local_id("1001", 42), "1001:42");
        assert_ne!(
            repository_local_id("1001", 42),
            repository_local_id("1002", 42)
        );
    }

    #[test]
    fn build_repository_search_url_encodes_query_and_clamps_page_size() {
        let url = build_repository_search_page_url(
            "react animation language:TypeScript stars:>1000",
            "stars",
            "desc",
            1,
            30,
        )
        .expect("推荐搜索参数应有效");

        assert_eq!(
            url,
            "https://api.github.com/search/repositories?q=react%20animation%20language%3ATypeScript%20stars%3A%3E1000&sort=stars&order=desc&page=1&per_page=30"
        );
    }

    #[test]
    fn build_repository_search_page_url_supports_ranking_pagination() {
        let url = build_repository_search_page_url(
            "language:Rust stars:>50 pushed:>=2026-06-10",
            "stars",
            "desc",
            3,
            100,
        )
        .expect("排行榜搜索参数应有效");

        assert_eq!(
            url,
            "https://api.github.com/search/repositories?q=language%3ARust%20stars%3A%3E50%20pushed%3A%3E%3D2026-06-10&sort=stars&order=desc&page=3&per_page=100"
        );
    }

    #[test]
    fn build_repository_search_page_url_rejects_unknown_sort_values() {
        assert!(
            build_repository_search_page_url("stars:>50", "score", "desc", 1, 20)
                .expect_err("未知排序字段应被拒绝")
                .contains("排序字段")
        );
        assert!(
            build_repository_search_page_url("stars:>50", "stars", "random", 1, 20)
                .expect_err("未知排序方向应被拒绝")
                .contains("排序方向")
        );
    }

    #[test]
    fn split_repository_full_name_accepts_owner_repo() {
        let (owner, name) =
            split_repository_full_name(" octo-org/hello-world ").expect("应接受 owner/repo");

        assert_eq!(owner, "octo-org");
        assert_eq!(name, "hello-world");
    }

    #[test]
    fn split_repository_full_name_rejects_invalid_values() {
        assert!(split_repository_full_name("missing-slash").is_err());
        assert!(split_repository_full_name("/missing-owner").is_err());
        assert!(split_repository_full_name("owner/").is_err());
        assert!(split_repository_full_name("owner/repo/extra").is_err());
    }

    #[test]
    fn current_iso_timestamp_returns_rfc3339_utc_time() {
        let timestamp = current_iso_timestamp().expect("应能生成 UTC 时间戳");

        assert!(timestamp.ends_with('Z'));
        OffsetDateTime::parse(&timestamp, &Rfc3339).expect("时间戳必须符合 RFC3339");
    }

    #[test]
    fn parse_starred_repositories_reads_license_variants() {
        let body = r#"[
            {
                "starred_at": "2026-01-01T00:00:00Z",
                "repo": {
                    "id": 1,
                    "name": "mit-repo",
                    "full_name": "octo/mit-repo",
                    "description": null,
                    "language": "Rust",
                    "topics": ["cli"],
                    "html_url": "https://github.com/octo/mit-repo",
                    "stargazers_count": 10,
                    "forks_count": 2,
                    "pushed_at": "2026-01-02T00:00:00Z",
                    "owner": {"login": "octo", "id": 7},
                    "license": {
                        "key": "mit",
                        "name": "MIT License",
                        "spdx_id": "MIT",
                        "url": "https://api.github.com/licenses/mit",
                        "node_id": "MDc6TGljZW5zZW1pdA=="
                    }
                }
            },
            {
                "starred_at": "2026-01-01T00:00:00Z",
                "repo": {
                    "id": 2,
                    "name": "other-repo",
                    "full_name": "octo/other-repo",
                    "description": null,
                    "language": null,
                    "topics": null,
                    "html_url": "https://github.com/octo/other-repo",
                    "stargazers_count": 1,
                    "forks_count": 0,
                    "pushed_at": null,
                    "owner": {"login": "octo"},
                    "license": {"key": "other", "name": "Other", "spdx_id": "NOASSERTION"}
                }
            },
            {
                "starred_at": "2026-01-01T00:00:00Z",
                "repo": {
                    "id": 3,
                    "name": "none-repo",
                    "full_name": "octo/none-repo",
                    "description": null,
                    "language": null,
                    "topics": [],
                    "html_url": "https://github.com/octo/none-repo",
                    "stargazers_count": 0,
                    "forks_count": 0,
                    "pushed_at": null,
                    "owner": {"login": "octo"},
                    "license": null
                }
            },
            {
                "starred_at": "2026-01-01T00:00:00Z",
                "repo": {
                    "id": 4,
                    "name": "missing-repo",
                    "full_name": "octo/missing-repo",
                    "description": null,
                    "language": null,
                    "topics": [],
                    "html_url": "https://github.com/octo/missing-repo",
                    "stargazers_count": 0,
                    "forks_count": 0,
                    "pushed_at": null,
                    "owner": {"login": "octo"}
                }
            },
            {
                "starred_at": "2026-01-01T00:00:00Z",
                "repo": {
                    "id": 5,
                    "name": "name-only",
                    "full_name": "octo/name-only",
                    "description": null,
                    "language": null,
                    "topics": [],
                    "html_url": "https://github.com/octo/name-only",
                    "stargazers_count": 0,
                    "forks_count": 0,
                    "pushed_at": null,
                    "owner": {"login": "octo"},
                    "license": {"name": "Custom Only", "key": "other"}
                }
            }
        ]"#;

        let parsed = parse_starred_repositories("1001", body).expect("应能解析 Stars 响应");
        assert_eq!(parsed.len(), 5);
        assert_eq!(parsed[0].id, "1001:1");
        assert_eq!(parsed[0].license_spdx.as_deref(), Some("MIT"));
        assert_eq!(parsed[0].license_name.as_deref(), Some("MIT License"));
        assert_eq!(parsed[1].license_spdx.as_deref(), Some("NOASSERTION"));
        assert_eq!(parsed[1].license_name.as_deref(), Some("Other"));
        assert_eq!(parsed[1].topics_json, "[]");
        // license: null → GitHub 说没有声明：空串；没有 license 这个键 → 不知道：None
        assert_eq!(parsed[2].license_spdx.as_deref(), Some(""));
        assert_eq!(parsed[2].license_name, None);
        assert_eq!(parsed[3].license_spdx, None);
        assert_eq!(parsed[3].license_name, None);
        assert_eq!(parsed[4].license_spdx, None);
        assert_eq!(parsed[4].license_name.as_deref(), Some("Custom Only"));
    }

    #[test]
    fn parse_starred_repositories_reads_archived_variants() {
        let body = r#"[
            {
                "starred_at": "2026-01-01T00:00:00Z",
                "repo": {
                    "id": 1,
                    "name": "yes",
                    "full_name": "octo/yes",
                    "description": null,
                    "language": null,
                    "topics": [],
                    "html_url": "https://github.com/octo/yes",
                    "stargazers_count": 1,
                    "forks_count": 0,
                    "pushed_at": null,
                    "owner": {"login": "octo"},
                    "archived": true
                }
            },
            {
                "starred_at": "2026-01-01T00:00:00Z",
                "repo": {
                    "id": 2,
                    "name": "no",
                    "full_name": "octo/no",
                    "description": null,
                    "language": null,
                    "topics": [],
                    "html_url": "https://github.com/octo/no",
                    "stargazers_count": 1,
                    "forks_count": 0,
                    "pushed_at": null,
                    "owner": {"login": "octo"},
                    "archived": false
                }
            },
            {
                "starred_at": "2026-01-01T00:00:00Z",
                "repo": {
                    "id": 3,
                    "name": "missing",
                    "full_name": "octo/missing",
                    "description": null,
                    "language": null,
                    "topics": [],
                    "html_url": "https://github.com/octo/missing",
                    "stargazers_count": 1,
                    "forks_count": 0,
                    "pushed_at": null,
                    "owner": {"login": "octo"}
                }
            },
            {
                "starred_at": "2026-01-01T00:00:00Z",
                "repo": {
                    "id": 4,
                    "name": "nullish",
                    "full_name": "octo/nullish",
                    "description": null,
                    "language": null,
                    "topics": [],
                    "html_url": "https://github.com/octo/nullish",
                    "stargazers_count": 1,
                    "forks_count": 0,
                    "pushed_at": null,
                    "owner": {"login": "octo"},
                    "archived": null
                }
            }
        ]"#;

        let parsed = parse_starred_repositories("1001", body).expect("应能解析 Stars 响应");
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].archived, Some(true));
        assert_eq!(parsed[1].archived, Some(false));
        assert_eq!(parsed[2].archived, None);
        assert_eq!(parsed[3].archived, None);
    }
}
