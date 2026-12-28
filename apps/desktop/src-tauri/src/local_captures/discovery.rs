//! 发现页的数字 ID 只用于本机请求去重。不变更经过 Star 两次核实的项目绑定。
use super::*;
use rusqlite::Transaction;

const PREFIX: &str = "discover-github/";
const INVALID: &str = "项目身份或内容已变化，请重新打开项目。";

fn canonical(title: &str, body: &str, id: Option<&str>) -> Result<Draft, String> {
    let target = candidates::target(capture::source_url_link(body).ok_or(INVALID)?);
    if !crate::reading::source::valid_name(title)
        || target.kind != "项目"
        || !target.label.eq_ignore_ascii_case(title)
        || !format!("https://github.com/{title}").eq_ignore_ascii_case(body)
    {
        return Err(INVALID.into());
    }
    Ok(Draft {
        title: title.into(),
        body: body.into(),
        channel: "发现".into(),
        request_id: format!("discover-{}", target.id),
        selected: vec![target.id],
        github_repository_id: id.map(str::to_owned),
        ..Draft::default()
    })
}

pub(super) fn unmatched(d: &Draft, previous_hash: &str) -> Result<String, String> {
    let old = canonical(&d.title, &d.body, None)?;
    if store::request_hash(&old)? == previous_hash {
        return Ok("旧记录缺少项目身份。请到「收集」的「本机暂存」或「已归档」查找原帖，核对项目地址和作者。".into());
    }
    Ok("原帖内容或项目身份有变化。请到「收集」核对原帖和当前项目，已保留原记录。".into())
}

// 同名地址转手时，已有核实结果和发现页原始 ID 都不能被新身份覆盖。
pub(super) fn check_target(c: &Connection, target: &str, id: &str) -> Result<(), String> {
    let conflict: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM local_targets WHERE id=?1 AND github_repository_id<>?2)
          OR EXISTS(SELECT 1 FROM local_receipts a JOIN local_receipts b ON b.source_id=a.source_id
            WHERE a.request_id='discover-'||?1 AND b.request_id GLOB ?3 AND b.request_id<>?4)",
            params![target, id, format!("{PREFIX}*"), format!("{PREFIX}{id}")],
            |r| r.get(0),
        )
        .map_err(failure)?;
    if conflict {
        return Err(INVALID.into());
    }
    Ok(())
}

pub(super) fn key(c: &Connection, d: &Draft) -> Result<Option<String>, String> {
    if d.request_id.starts_with(PREFIX) {
        return Err(INVALID.into());
    }
    let Some(id) = d.github_repository_id.as_deref() else {
        return Ok(None);
    };
    if id
        .parse::<u64>()
        .ok()
        .is_none_or(|n| n == 0 || n.to_string() != id)
        || canonical(&d.title, &d.body, Some(id))? != *d
    {
        return Err(INVALID.into());
    }
    check_target(c, &d.selected[0], id)?;
    let account = delivery::connected(c)?;
    let disputed: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM repositories
        WHERE account_id=?1 AND sync_status='active' AND full_name=?2 COLLATE NOCASE
          AND github_repository_id<>?3)",
            params![account, d.title, id],
            |r| r.get(0),
        )
        .map_err(failure)?;
    if disputed {
        return Err(INVALID.into());
    }
    Ok(Some(format!("{PREFIX}{id}")))
}

// 旧版本的请求编号可以自由填写。只有同时核对内部关联摘要，才将编号当作发现页索引。
fn link_hash(key: &str, source: &str) -> String {
    digest(format!("discovery-v1\n{key}\n{source}").as_bytes())
}
pub(super) fn register(tx: &Transaction<'_>, key: &str, source: &str) -> Result<(), String> {
    tx.execute(
        "INSERT INTO local_receipts VALUES(?1,?2,?3) ON CONFLICT(request_id) DO NOTHING",
        params![key, link_hash(key, source), source],
    )
    .map_err(failure)?;
    Ok(())
}
pub(super) fn previous(tx: &Transaction<'_>, key: &str) -> Result<Option<Receipt>, String> {
    let indexed = tx
        .query_row(
            "SELECT source_id,archived,digest FROM local_receipts JOIN local_captures ON id=source_id
          WHERE request_id=?1",
            [key],
            |r| {
                Ok((Receipt {
                    id: r.get(0)?,
                    archived: r.get(1)?,
                    duplicate: true,
                },r.get::<_,String>(2)?))
            },
        )
        .optional()
        .map_err(failure)?;
    if let Some((found, hash)) = indexed {
        if hash != link_hash(key, &found.id) {
            return Err(INVALID.into());
        }
        return Ok(Some(found));
    }
    // 升级前没有附加回执。仅接受已核实的数字身份和完整旧请求摘要，不能按地址猜测。
    let mut q = tx
        .prepare(
            "SELECT c.id,c.archived,c.title,c.body,r.request_id,r.digest FROM local_targets t
          JOIN local_origins o ON o.target_id=t.id JOIN local_captures c ON c.id=o.source_id
          JOIN local_receipts r ON r.source_id=c.id
          WHERE t.kind='项目' AND t.github_repository_id=?1 AND r.request_id GLOB 'discover-*'
            AND (r.request_id='discover-'||t.id OR 1=(SELECT count(*) FROM local_origins a
                 JOIN local_targets b ON b.id=a.target_id WHERE a.source_id=c.id AND b.kind='项目'))",
        )
        .map_err(failure)?;
    let mut rows = q
        .query([key.strip_prefix(PREFIX).ok_or(INVALID)?])
        .map_err(failure)?;
    let mut result = None;
    while let Some(r) = rows.next().map_err(failure)? {
        let source: String = r.get(0).map_err(failure)?;
        let request: String = r.get(4).map_err(failure)?;
        if digest(request.as_bytes()) != source {
            continue;
        }
        let title: String = r.get(2).map_err(failure)?;
        let body: String = r.get(3).map_err(failure)?;
        let old = canonical(&title, &body, None)?;
        if result.is_some()
            || request != old.request_id
            || store::request_hash(&old)? != r.get::<_, String>(5).map_err(failure)?
        {
            return Err(INVALID.into());
        }
        result = Some(Receipt {
            id: source,
            archived: r.get(1).map_err(failure)?,
            duplicate: true,
        });
    }
    Ok(result)
}

pub(crate) fn active_discoveries(c: &Connection) -> Result<Vec<(String, String)>, String> {
    let mut q = c
        .prepare(
            "SELECT request_id,source_id,digest FROM local_receipts JOIN local_captures ON id=source_id
         WHERE request_id GLOB ?1 AND archived=0",
        )
        .map_err(failure)?;
    let rows = q
        .query_map([format!("{PREFIX}*")], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(failure)?;
    let mut active = Vec::new();
    for row in rows {
        let (key, source, hash) = row.map_err(failure)?;
        if hash == link_hash(&key, &source) {
            active.push((key.strip_prefix(PREFIX).ok_or(INVALID)?.to_owned(), source));
        }
    }
    Ok(active)
}

// 只有用户显式收藏才查询这个回执。没有活动原帖、地址回执或稳定 ID 就不发起核实。
pub(crate) fn active_discovery_alias(
    c: &Connection,
    target: &str,
) -> Result<Option<(String, u64)>, String> {
    let row = c
        .query_row(
            "SELECT a.source_id,b.request_id,b.digest FROM local_receipts a
       JOIN local_receipts b ON b.source_id=a.source_id JOIN local_captures s ON s.id=a.source_id
       WHERE a.request_id='discover-'||?1 AND b.request_id GLOB ?2 AND s.archived=0",
            params![target, format!("{PREFIX}*")],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()
        .map_err(failure)?;
    let Some((source, key, hash)) = row else {
        return Ok(None);
    };
    if hash != link_hash(&key, &source) {
        return Err(INVALID.into());
    }
    let number = key
        .strip_prefix(PREFIX)
        .and_then(|id| id.parse::<u64>().ok())
        .filter(|n| *n > 0 && format!("{PREFIX}{n}") == key)
        .ok_or(INVALID)?;
    Ok(Some((source, number)))
}

// 新地址在远端双重核实后，才与已保存的本机来源建立关联。更新关联不改原推荐地址。
pub(super) fn link_confirmed(
    tx: &Transaction<'_>,
    target: &str,
    url: &str,
    github_id: &str,
) -> Result<(), String> {
    let Some((source, id)) = active_discovery_alias(tx, target)? else {
        return Ok(());
    };
    let t = candidates::target(capture::source_url_link(url).ok_or(INVALID)?);
    if id.to_string() != github_id || t.kind != "项目" || t.id != target || t.url != url {
        return Err(INVALID.into());
    }
    tx.execute("INSERT INTO local_targets(id,kind,url,label) VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO NOTHING",
        params![t.id,t.kind,t.url,t.label]).map_err(failure)?;
    // 已核实的旧地址仍由 confirm_project 合并。未核实的地址可能由其他帖子共用，只移本次原帖。
    let mut stmt = tx
        .prepare(
            "SELECT t.id FROM local_targets t JOIN local_origins o ON o.target_id=t.id
        WHERE o.source_id=?1 AND t.kind='项目' AND t.id<>?2 AND t.github_repository_id IS NULL",
        )
        .map_err(failure)?;
    let aliases = stmt
        .query_map(params![source, target], |r| r.get::<_, String>(0))
        .map_err(failure)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(failure)?;
    if let Some(old) = aliases
        .into_iter()
        .find(|old| digest(format!("discover-{old}").as_bytes()) == source)
    {
        tx.execute(
            "UPDATE local_origins SET target_id=?3 WHERE source_id=?1 AND target_id=?2",
            params![source, old, target],
        )
        .map_err(failure)?;
        tx.execute("DELETE FROM local_targets WHERE id=?1 AND NOT EXISTS(SELECT 1 FROM local_origins WHERE target_id=?1)",[old]).map_err(failure)?;
    }
    Ok(())
}
