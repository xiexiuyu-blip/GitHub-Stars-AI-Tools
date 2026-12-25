//! 预览与确认共用一套身份。只查询本机和当前账号，不按仓库猜测 Skill 目录。
use crate::{
    capture::{self, ExtractedLink},
    local_captures::candidates::target,
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Match {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub match_state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inbox_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity_key: Option<String>,
}

impl Match {
    pub(crate) fn selectable(&self) -> bool {
        matches!(self.match_state.as_str(), "new" | "existing_new_origin")
    }
    pub(crate) fn stamp(&self) -> String {
        format!(
            "{}:{}",
            self.match_state,
            self.identity_key.as_deref().unwrap_or_default()
        )
    }
}
pub(crate) fn origin(url: &str, body: &str) -> String {
    if url.starts_with("capture-text:b2-") {
        return url.into();
    }
    if let Some(link) = capture::source_url_link(url) {
        return capture::normalized_x_post_id(&link.normalized_url)
            .map(|id| format!("x:{id}"))
            .unwrap_or(link.normalized_url);
    }
    let compact = body.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("capture-text:b2-{:x}", Sha256::digest(compact.as_bytes()))
}
pub(crate) fn detected_post<'a>(text: &'a str, links: &'a [ExtractedLink]) -> &'a str {
    let first = text.trim_start().lines().next().unwrap_or_default().trim();
    if capture::source_url_link(first).is_some_and(|l| l.kind == "x_post") {
        return first;
    }
    let mut posts = links
        .iter()
        .filter(|l| l.kind == "x_post" && l.blocked_reason.is_none());
    let Some(post) = posts.next() else { return "" };
    if posts.all(|p| same_link(p, post)) {
        &post.url
    } else {
        ""
    }
}
pub(crate) fn same_link(a: &ExtractedLink, b: &ExtractedLink) -> bool {
    a.normalized_url == b.normalized_url
        || capture::normalized_x_post_id(&a.normalized_url)
            .is_some_and(|id| Some(id) == capture::normalized_x_post_id(&b.normalized_url))
}
fn read_error(_: rusqlite::Error) -> String {
    "无法核对已有收集，请重新预览。".into()
}

// 同一名称被新仓占用时，旧名本身不能证明归属。只在历史与当前身份不冲突时沿用别名。
fn resolve(
    c: &Connection,
    account: Option<&str>,
    name: &str,
    on_saved_post: bool,
) -> Result<(Option<String>, Option<String>, bool), String> {
    let mut q = c
        .prepare_cached(
            "SELECT id,github_repository_id FROM repositories WHERE account_id=?1
 AND sync_status='active' AND (full_name=?2 COLLATE NOCASE OR (NOT ?3 AND id IN
  (SELECT repo_id FROM repository_renames WHERE account_id=?1 AND old_name=?2))) LIMIT 2",
        )
        .map_err(read_error)?;
    let rows = q
        .query_map(params![account, name, on_saved_post], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })
        .map_err(read_error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(read_error)?;
    let disputed=c.query_row("SELECT EXISTS(SELECT 1 FROM repository_renames WHERE account_id=?1 AND old_name=?2 AND repo_id IS NOT ?3)",params![account,name,rows.first().map(|r|&r.0)],|r|r.get::<_,bool>(0)).map_err(read_error)?;
    if (disputed && !on_saved_post) || rows.len() > 1 {
        return Ok((None, None, true));
    }
    Ok(match rows.into_iter().next() {
        Some((id, gid)) => (Some(id), gid, false),
        None => (None, None, false),
    })
}

#[derive(Clone, Copy)]
pub(crate) enum Editing<'a> {
    Local(&'a str),
    Account(&'a str),
}

pub(crate) fn classify(
    c: &Connection,
    account: Option<&str>,
    link: &ExtractedLink,
    post: &str,
    editing: Option<Editing<'_>>,
) -> Result<Match, String> {
    if link.blocked_reason.is_some() {
        return Ok(Match {
            match_state: "blocked".into(),
            ..Default::default()
        });
    }
    let t = target(link.clone());
    let project = link.kind == "github_repo";
    let skill = link.kind == "github_skill";
    let name = if skill || project {
        t.label.split('/').take(2).collect::<Vec<_>>().join("/")
    } else {
        String::new()
    };
    // 已存原帖单独确认新链接时，只能使用当前唯一的原名项目。
    // 旧名没有现主时由 041 写待核对记录，不把它直接归入改名后的仓库。
    let on_saved_post = matches!(editing, Some(Editing::Account(_)));
    let (repo, gid, ambiguous) = if !name.is_empty() {
        resolve(c, account, &name, on_saved_post)?
    } else {
        (None, None, false)
    };
    let mut result = Match::default();
    let mut same = false;
    let mut conflict = ambiguous;
    let current = c.prepare_cached(
        "SELECT s.id,s.source_url,s.body,t.github_repository_id FROM local_targets t
   JOIN local_origins o ON t.id=o.target_id JOIN local_captures s ON s.id=o.source_id
   WHERE (t.id=?1 OR (?2 AND t.github_repository_id=?3)) AND s.archived=0 ORDER BY s.rowid DESC",
    );
    // 042 升级演练在写入旧格式原帖时还没有数字身份列，只能按原目标比对。
    let legacy = current.is_err()
        && c.query_row(
            "SELECT max(version)='042' FROM schema_migrations",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(read_error)?;
    let mut local = if legacy {
        c.prepare_cached("SELECT s.id,s.source_url,s.body,NULL FROM local_origins o
          JOIN local_captures s ON s.id=o.source_id WHERE o.target_id=?1 AND s.archived=0 ORDER BY s.rowid DESC")
    } else { current }.map_err(read_error)?;
    let mut rows = if legacy {
        local.query([&t.id])
    } else {
        local.query(params![t.id, project, gid])
    }
    .map_err(read_error)?;
    while let Some(row) = rows.next().map_err(read_error)? {
        let known: Option<String> = row.get(3).map_err(read_error)?;
        if known.is_some() && gid.is_some() && known != gid {
            conflict = true;
            continue;
        }
        let id: String = row.get(0).map_err(read_error)?;
        let url: String = row.get(1).map_err(read_error)?;
        let body: String = row.get(2).map_err(read_error)?;
        same = match editing {
            Some(Editing::Local(s)) => s == id,
            _ => origin(&url, &body) == post,
        };
        if same || result.local_id.is_none() {
            result.local_id = Some(id);
        }
        if same {
            break;
        }
    }
    let mut verified_skill = false;
    if let Some(a) = account {
        // 账号侧旧收集的直接链接和有来源的链接都可定位。目录不同的 Skill 不共用项目命中。
        let mut stmt=c.prepare_cached("SELECT i.id,i.normalized_url,coalesce(s.body,''),l.repository_id,l.target_url,
      coalesce(l.needs_review,0),i.capture_batch_id
    FROM capture_source_links l JOIN inbox_items i ON i.id=l.source_id LEFT JOIN capture_sources s ON s.source_id=i.id
    WHERE i.account_id=?1 AND i.status<>'archived' AND (l.target_url=?2 OR (?3 AND l.repository_id=?4) OR
      (?5 AND (l.repository_id=?4 OR instr(lower(l.target_url),?6)>0)))
    UNION ALL SELECT id,normalized_url,'',repository_id,normalized_url,0,capture_batch_id FROM inbox_items
    WHERE account_id=?1 AND status<>'archived' AND (normalized_url=?2 OR (?3 AND repository_id=?4 AND item_type='github_repository')
     OR (?5 AND instr(lower(normalized_url),?6)>0))").map_err(read_error)?;
        let mut rows = stmt
            .query(params![
                a,
                t.url,
                project,
                repo,
                skill,
                format!("/{}/", name.to_lowercase())
            ])
            .map_err(read_error)?;
        while let Some(r) = rows.next().map_err(read_error)? {
            let bound: Option<String> = r.get(3).map_err(read_error)?;
            let url: String = r.get(4).map_err(read_error)?;
            if skill {
                let Some(other) = capture::source_url_link(&url).map(target) else {
                    continue;
                };
                if other.kind != "Skill"
                    || (other.id != t.id
                        && (bound.is_none()
                            || bound != repo
                            || other.label.splitn(3, '/').nth(2) != t.label.splitn(3, '/').nth(2)))
                {
                    continue;
                }
            }
            let id: String = r.get(0).map_err(read_error)?;
            if r.get::<_, bool>(5).map_err(read_error)?
                || (bound.is_some() && repo.is_some() && bound != repo)
            {
                // 别的原帖已绑定的旧主或待核对行，不能改变本帖的归属。
                if !matches!(editing, Some(Editing::Account(s)) if s != id) {
                    conflict = true;
                }
                continue;
            }
            verified_skill |= skill && bound.is_some() && bound == repo;
            let source_url: String = r.get(1).map_err(read_error)?;
            let body: String = r.get(2).map_err(read_error)?;
            let batch: Option<String> = r.get(6).map_err(read_error)?;
            let matched = match editing {
                Some(Editing::Account(s)) => s == id,
                _ => {
                    origin(&source_url, &body) == post
                        || batch.as_deref() == Some(&batch_id(a, post))
                }
            };
            if matched || result.inbox_id.is_none() {
                result.inbox_id = Some(id);
            }
            same |= matched;
        }
    }
    if !conflict && (project || verified_skill) {
        result.library_id = repo.clone();
    }
    let key = format!("{:?}|{:?}|{}|{}|{}", account, repo, t.id, post, conflict);
    result.identity_key = Some(format!("{:x}", Sha256::digest(key.as_bytes())));
    result.match_state = if conflict {
        "blocked"
    } else if same {
        "same_origin"
    } else if result.library_id.is_some() || result.local_id.is_some() || result.inbox_id.is_some()
    {
        "existing_new_origin"
    } else {
        "new"
    }
    .into();
    Ok(result)
}
pub(crate) fn batch_id(a: &str, post: &str) -> String {
    format!(
        "links-{:x}",
        Sha256::digest(format!("{a}\n{post}").as_bytes())
    )
}
