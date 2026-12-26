//! API 受限时只读本仓库的公开发行页；不把网页证据写入 API 的 ETag 缓存。
use super::*;
mod listing;
#[cfg(test)]
pub(super) fn candidates(body: &[u8]) -> NoticeResult<Vec<&str>> {
    listing::scan(body).map(|(tags, _)| tags)
}

pub(super) async fn fallback<F, T>(
    platform: &str,
    requests: &mut Requests<F>,
    reporter: &mut followup::Reporter,
) -> NoticeResult<Option<Pick>>
where
    F: Fn(Query) -> T,
    T: Future<Output = NoticeResult<Reply>>,
{
    let latest = requests
        .fetch(query(&format!("{ROOT}/latest"), Kind::Latest)?)
        .await?;
    if latest.code != 302 {
        return Err(ERROR);
    }
    let tag = latest
        .location
        .strip_prefix(&format!("{ROOT}/tag/"))
        .ok_or(ERROR)?;
    // Location 只能指向本仓库一个安全的标签段。试验版标签不用于构造附件地址。
    if tag.is_empty()
        || tag.len() > 128
        || matches!(tag, "." | "..")
        || !tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(ERROR);
    }
    let latest_pick = if stable(tag).is_some() {
        probe(platform, tag, requests).await?
    } else {
        None
    };
    // 独立补丁可以不改 Latest。只有更高的已核验包可以替换已确认的 Latest 附件。
    let floor = latest_pick
        .as_ref()
        .and_then(|p| stable(&p.tag))
        .and_then(version);
    let deadline = requests.list_deadline();
    let mut listing = std::pin::pin!(async {
        let page = requests.fetch(query(ROOT, Kind::Releases)?).await?;
        if page.code != 200
            || !page
                .media
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("text/html")
        {
            return Err(ERROR);
        }
        let (tags, capped) = listing::scan(&page.body)?;
        for previous in tags {
            if previous != tag && stable(previous).and_then(version) > floor {
                if let Some(pick) = probe(platform, previous, requests).await? {
                    return Ok(Some(pick));
                }
            }
        }
        if capped {
            return Err(ERROR); // 网页只探测有限张发布卡片，不能断言更早的发行没有本机包。
        }
        Ok(None)
    });
    // 超时只交还前台；保留同一个列表 future、同一笔字节和时间预算。
    let recent = if let Some(latest) = latest_pick.as_ref() {
        match tokio::time::timeout_at(deadline, listing.as_mut()).await {
            Ok(result) => result,
            Err(_) => {
                reporter.partial(latest);
                listing.await
            }
        }
    } else {
        listing.await
    };
    match recent {
        Ok(pick) => Ok(pick.or(latest_pick)),
        Err(_) if latest_pick.is_some() => {
            if let Some(latest) = &latest_pick {
                reporter.partial(latest);
            }
            Ok(latest_pick)
        }
        Err(e) => Err(e),
    }
}

async fn probe<F, T>(
    platform: &str,
    tag: &str,
    requests: &mut Requests<F>,
) -> NoticeResult<Option<Pick>>
where
    F: Fn(Query) -> T,
    T: Future<Output = NoticeResult<Reply>>,
{
    let file = filename(platform, tag).ok_or(ERROR)?;
    let start = format!("{ROOT}/download/{tag}/{file}");
    for kind in [Kind::Head, Kind::Byte] {
        let mut q = query(&start, kind)?;
        for hop in 0..=3 {
            let r = requests.fetch(q).await?;
            if r.code == 302 && hop < 3 {
                q = query(&r.location, kind)?;
                if !asset_cdn(q.url.domain()) {
                    return Err(ERROR);
                }
                continue;
            }
            if r.code == 404 {
                return Ok(None);
            }
            if kind == Kind::Head
                && (matches!(r.code, 405 | 501) || (r.code == 200 && r.size.is_none()))
            {
                break;
            }
            let media = r
                .media
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if !matches!(
                media.as_str(),
                "application/octet-stream"
                    | "application/x-apple-diskimage"
                    | "application/x-msdownload"
            ) {
                return Err(ERROR);
            }
            let valid = if kind == Kind::Head {
                r.code == 200 && r.size.is_some_and(|n| n > 0)
            } else {
                r.code == 206
                    && r.range
                        .strip_prefix("bytes 0-0/")
                        .and_then(|s| s.parse::<u64>().ok())
                        .is_some_and(|n| n > 0)
                    && r.body.len() == 1
            };
            if !valid {
                return Err(ERROR);
            }
            return Ok(Some(Pick {
                tag: tag.into(),
                date: time::OffsetDateTime::now_utc().date().to_string(),
            }));
        }
    }
    Err(ERROR)
}
