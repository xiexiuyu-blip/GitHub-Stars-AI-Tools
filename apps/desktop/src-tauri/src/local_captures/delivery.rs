//! 投递只认事务里唯一、最新、仍连接的账号。不能从历史连接中另挑一个。
use super::*;
use crate::capture_source::{SaveSourceError, SavedSource, SourceInput};
use rusqlite::Transaction;
use v2_ops::{CaptureCommit, CaptureSource};

pub(crate) fn visible(c: &Connection) -> Result<Option<(String, bool)>, String> {
    c.query_row(
        "SELECT min(id), min(connection_status)='connected' FROM github_accounts
        WHERE updated_at=(SELECT max(updated_at) FROM github_accounts) HAVING count(*)=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(failure)
}
pub(crate) fn connected(c: &Connection) -> Result<Option<String>, String> {
    Ok(visible(c)?.and_then(|(id, on)| on.then_some(id)))
}
pub(crate) fn require(c: &Connection) -> Result<String, String> {
    connected(c)?.ok_or_else(|| "账号已变化，请重新连接并预览。".into())
}

fn external_key(key: &str) -> String {
    format!("api2-{}", digest(key.as_bytes()))
}

// API 的投递编号跨断连保持有效，只返回原回执，不读取旧账号正文。
pub(crate) fn replay(
    c: &Transaction<'_>,
    key: &str,
    hash: &str,
    owner: Option<&str>,
) -> Result<Option<SavedSource>, SaveSourceError> {
    let mut stmt=c.prepare("SELECT digest,source_id,NULL FROM local_receipts WHERE request_id=?1
    UNION ALL SELECT request_hash,source_id,account_id FROM capture_source_receipts WHERE request_key=?2").map_err(failure)?;
    let mut found = None;
    for row in stmt
        .query_map(params![external_key(key), key], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(failure)?
    {
        let (previous, id, account) = row.map_err(failure)?;
        if previous != hash {
            return Err(SaveSourceError::KeyConflict);
        }
        if found.is_none() || account.as_deref() == owner {
            found = Some(SavedSource {
                report: None,
                duplicate_batch: None,
                source_id: id,
                created: false,
                duplicate_submission: true,
            });
        }
    }
    Ok(found)
}
fn insert(c: &Transaction<'_>, id: &str, d: &Draft, platform: &str) -> Result<bool, String> {
    let title = if d.title.trim().is_empty() {
        d.body
            .lines()
            .find(|s| !s.trim().is_empty())
            .unwrap_or(&d.source_url)
            .trim()
            .chars()
            .take(72)
            .collect()
    } else {
        d.title.clone()
    };
    c.execute(
        "INSERT INTO local_captures(id,title,body,source_url,platform,channel,note)
        VALUES(?1,?2,?3,?4,?5,'local_api',?6) ON CONFLICT(id) DO NOTHING",
        params![id, title, d.body, d.source_url, platform, d.note],
    )
    .map(|n| n == 1)
    .map_err(failure)
}
pub(crate) fn post(
    c: &Transaction<'_>,
    input: &SourceInput,
    identity: &str,
    platform: &str,
    note: &str,
    receipt: Option<(&str, &str)>,
) -> Result<SavedSource, String> {
    // 原编号已在同一写事务中核过回执。归档记录保留原 ID 和全部关联，
    // 后续同源请求只更新最新的活动副本。前缀只含十六进制摘要。
    let base = digest(format!("api2:{identity}").as_bytes());
    let current = c
        .query_row(
            "SELECT id,archived FROM local_captures WHERE id=?1 OR id GLOB ?2
         ORDER BY archived ASC, rowid DESC LIMIT 1",
            params![base, format!("{base}-*")],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
        )
        .optional()
        .map_err(failure)?;
    let (id, created) = match current {
        None => (base, true),
        Some((id, false)) => (id, false),
        Some((_, true)) => (
            c.query_row("SELECT ?1||'-'||lower(hex(randomblob(16)))", [base], |r| {
                r.get(0)
            })
            .map_err(failure)?,
            true,
        ),
    };
    let draft = Draft {
        body: input.text.clone(),
        source_url: input.source_url.clone().unwrap_or_default(),
        note: note.into(),
        title: input.title.clone(),
        ..Draft::default()
    };
    let written = if created {
        insert(c, &id, &draft, platform)?
    } else {
        c.execute("UPDATE local_captures SET body=CASE WHEN ?2='' THEN body ELSE ?2 END,
            note=CASE WHEN ?3='' THEN note ELSE ?3 END,revision=revision+1 WHERE id=?1 AND archived=0",
            params![id,input.text,note]).map_err(failure)? == 1
    };
    if !written {
        return Err("未保存正文，请重新投递。".into());
    }
    let post = capture::source_url_link(&draft.source_url);
    let links = input
        .urls
        .iter()
        .filter_map(|url| capture::source_url_link(url))
        .chain(capture::extract_source_links(&draft.body));
    for link in links.filter(|l| {
        l.blocked_reason.is_none()
            && post
                .as_ref()
                .is_none_or(|p| !crate::capture_match::same_link(p, l))
    }) {
        store::link_target(c, &id, &candidates::target(link))?;
    }
    if let Some((key, hash)) = receipt {
        c.execute(
            "INSERT INTO local_receipts VALUES(?1,?2,?3)",
            params![external_key(key), hash, id],
        )
        .map_err(failure)?;
    }
    Ok(SavedSource {
        report: None,
        duplicate_batch: None,
        source_id: id,
        created,
        duplicate_submission: false,
    })
}

pub(crate) fn legacy(
    c: &Transaction<'_>,
    text: &str,
    note: &str,
    source: &CaptureSource<'_>,
    links: &[capture::ExtractedLink],
) -> Result<(Option<String>, Option<CaptureCommit>), String> {
    let hash = digest(text.trim().as_bytes());
    let id = format!("api1-{hash}");
    let owner = connected(c)?;
    let prior: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM local_captures WHERE id=?1)
        OR EXISTS(SELECT 1 FROM capture_batches WHERE raw_text_hash=?2)",
            params![id, hash],
            |r| r.get(0),
        )
        .map_err(failure)?;
    let mut result = CaptureCommit {
        links_found: links.len(),
        ..Default::default()
    };
    if prior {
        result.duplicate_batch = true;
    } else if owner.is_some() {
        return Ok((owner, None));
    } else {
        let draft = Draft {
            body: source.original_text.unwrap_or(text).into(),
            note: note.into(),
            ..Default::default()
        };
        result.blocked = links.iter().filter(|l| l.blocked_reason.is_some()).count();
        if result.blocked < links.len() {
            insert(c, &id, &draft, source.platform)?;
            let mut seen = HashSet::new();
            for link in links.iter().filter(|l| l.blocked_reason.is_none()) {
                let Some(orig) = capture::source_url_link(&link.url) else {
                    continue;
                };
                let t = candidates::target(orig);
                if !seen.insert(t.id.clone()) {
                    continue;
                }
                let exists: bool = c
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM local_targets WHERE id=?1)",
                        [&t.id],
                        |r| r.get(0),
                    )
                    .map_err(failure)?;
                if exists {
                    result.already_in_inbox += 1;
                } else {
                    result.created += 1;
                }
                store::link_target(c, &id, &t)?;
            }
        }
    }
    result.skipped = links.len() - result.created;
    Ok((owner, Some(result)))
}

/// 旧客户端按项目计数。把同仓的多个目录作为原帖候选保留，不把它们变成额外收藏。
pub(crate) fn keep_skill_paths(
    c: &Transaction<'_>,
    id: &str,
    source: &CaptureSource<'_>,
    root: &capture::ExtractedLink,
    links: &[capture::ExtractedLink],
) -> Result<(), String> {
    if root.kind != "github_repo" {
        return Ok(());
    }
    let paths = links
        .iter()
        .filter(|l| {
            l.kind == "github_skill"
                && l.blocked_reason.is_none()
                && l.owner
                    .as_deref()
                    .zip(root.owner.as_deref())
                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
                && l.name
                    .as_deref()
                    .zip(root.name.as_deref())
                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        })
        .map(|l| l.url.as_str())
        .collect::<Vec<_>>();
    if paths.is_empty() {
        return Ok(());
    }
    let body = source
        .original_text
        .filter(|t| t.len() <= capture::SOURCE_TEXT_LIMIT_BYTES)
        .unwrap_or_default();
    c.execute(
        "INSERT INTO capture_sources(source_id,platform,body,supplied_urls) VALUES(?1,?2,?3,?4)",
        params![
            id,
            source.platform,
            body,
            serde_json::to_string(&paths).map_err(|_| "无法保存 Skill 目录")?
        ],
    )
    .map_err(failure)?;
    Ok(())
}
