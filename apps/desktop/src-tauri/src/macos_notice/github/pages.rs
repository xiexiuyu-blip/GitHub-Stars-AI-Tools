//! 首屏即有本机包时不翻页。旧页重新无条件读取，不接受服务端的 next/Link 地址。
use super::*;

const MAX_PAGES: usize = 4;

pub(super) fn parse(
    bytes: &[u8],
    platform: &str,
    page: usize,
) -> NoticeResult<(Option<Pick>, bool)> {
    let rows: Vec<serde_json::Value> = serde_json::from_slice(bytes).map_err(|_| ERROR)?;
    let pick = rows
        .iter()
        .take(RECENT)
        .filter_map(|row| {
            if row["draft"] != false || row["prerelease"] != false {
                return None;
            }
            let tag = row["tag_name"].as_str()?;
            let name = filename(platform, tag)?;
            let date = row["published_at"].as_str()?.get(..10)?;
            calendar_date(date)?;
            let release_url = row.get("html_url");
            if release_url.is_some_and(|u| u != &format!("{ROOT}/tag/{tag}")) {
                return None;
            }
            // 旧 Mac 首页允许纯元数据记录，忽略其下载 URL；新数据若声明地址就须
            // 匹配本地构造值。无论哪个平台，都不跟随或持久化响应中提供的 URL。
            let legacy_metadata = page == 1 && platform == "macos/aarch64" && release_url.is_none();
            let expected = format!("{ROOT}/download/{tag}/{name}");
            row["assets"]
                .as_array()?
                .iter()
                .any(|a| {
                    a["state"] == "uploaded"
                        && a["size"].as_u64().is_some_and(|n| n > 0)
                        && a["name"] == name
                        && (legacy_metadata
                            || a.get("browser_download_url").is_none_or(|u| u == &expected))
                })
                .then(|| Pick {
                    tag: tag.into(),
                    date: date.into(),
                })
        })
        .max_by_key(|p| stable(&p.tag).and_then(version));
    Ok((pick, rows.len() >= RECENT))
}

fn list_query(page: usize) -> NoticeResult<Query> {
    if !(1..=MAX_PAGES).contains(&page) {
        return Err(ERROR);
    }
    let mut q = query(API, Kind::List)?;
    if page != 1 {
        q.url
            .query_pairs_mut()
            .append_pair("page", &page.to_string());
    }
    Ok(q)
}

#[cfg(test)]
pub(super) async fn check<F, T>(path: &Path, platform: &str, get: F) -> NoticeResult<Option<Pick>>
where
    F: Fn(Query) -> T,
    T: Future<Output = NoticeResult<Reply>>,
{
    scan(path, platform, get, &mut followup::Reporter::default()).await
}

pub(super) async fn scan<F, T>(
    path: &Path,
    platform: &str,
    get: F,
    reporter: &mut followup::Reporter,
) -> NoticeResult<Option<Pick>>
where
    F: Fn(Query) -> T,
    T: Future<Output = NoticeResult<Reply>>,
{
    let mut requests = Requests::new(get);
    let mut cached = load(path, platform);
    let mut first = None;
    for page in 1..=MAX_PAGES {
        let mut q = list_query(page)?;
        if page == 1 {
            q.etag = cached.as_ref().map(|c| c.etag.clone());
        }
        let mut response = requests.fetch(q).await;
        if page == 1 && matches!(&response, Ok(r) if r.code == 304) {
            if let Some(c) = cached.take() {
                if c.more == Some(true) {
                    continue; // 304 只证明首页没变，不证明旧页的附件还在。
                }
                return Ok(c.pick);
            }
            response = requests.fetch(list_query(1)?).await;
        }
        let r = match response {
            Ok(r) if r.code == 200 => r,
            Ok(r) if page > 1 && !matches!(r.code, 403 | 429) => return Err(ERROR),
            Err(_) if page > 1 || !requests.can_read() => return Err(ERROR),
            _ => {
                reporter.fallback();
                let pick = web::fallback(platform, &mut requests, reporter).await?;
                if page > 1 && pick.is_none() {
                    return Err(ERROR); // 回退未找到包，不等于尚未读到的旧页已查完。
                }
                return Ok(pick);
            }
        };
        let (pick, full) = parse(&r.body, platform, page)?;
        if page == 1 {
            first = Some(Cache {
                source: API.into(),
                platform: platform.into(),
                etag: r.etag,
                pick: pick.clone(),
                more: pick.is_none().then_some(full),
            });
        }
        if pick.is_some() || !full {
            // 只提交完整 API 检查的首页证据；失败、网页发现和旧页结果不改写它。
            if let Some(c) = first {
                if valid_etag(&c.etag) {
                    let _ = save(path, &c);
                } else {
                    let _ = fs::remove_file(path);
                }
            }
            return Ok(pick);
        }
    }
    Err(ERROR)
}
