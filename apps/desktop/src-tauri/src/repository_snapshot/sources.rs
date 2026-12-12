//! 040 的来源链接只记录原地址。改名或名称转手时，保留改动前详情页已显示的唯一关联。
//! 使用 023 的「帖子提到仓库」规则关系，证据是原始链接。既不改原帖也不标为人工确认。
use super::Snapshot;
use rusqlite::{params, Transaction};
use std::collections::HashMap;

fn github_name(url: &str) -> Option<String> {
    let path = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("https://raw.githubusercontent.com/"))?;
    let mut parts = path.split('/');
    Some(format!("{}/{}", parts.next()?, parts.next()?).to_ascii_lowercase())
}

pub(super) fn preserve(
    tx: &Transaction<'_>,
    account: &str,
    names: &HashMap<String, String>,
    snapshot: &Snapshot<'_>,
) -> Result<(), String> {
    let mut changed = HashMap::new();
    for (id, name) in names {
        let key = name.to_ascii_lowercase();
        let renamed = snapshot
            .rows
            .get(id.as_str())
            .is_some_and(|r| !r.full_name.eq_ignore_ascii_case(name));
        let reused = snapshot.names.get(&key).is_some_and(|next| *next != id);
        if renamed || reused {
            changed.insert(key, Some(id.as_str()));
        }
    }
    if changed.is_empty() {
        return Ok(());
    }
    // 旧名称仅大小写不同且指向多个 ID 时，只拦截实际涉及来源的冲突。
    for (id, name) in names {
        if let Some(previous) = changed.get_mut(&name.to_ascii_lowercase()) {
            if *previous != Some(id.as_str()) {
                *previous = None;
            }
        }
    }
    store_links(tx, account, &changed).map_err(|e| match e {
        rusqlite::Error::InvalidQuery => "多个本机仓库使用相同旧名称，无法确定来源归属。".into(),
        _ => format!("保留仓库原始来源失败：{e}"),
    })
}

fn store_links(
    tx: &Transaction<'_>,
    account: &str,
    changed: &HashMap<String, Option<&str>>,
) -> rusqlite::Result<()> {
    let mut stmt = tx.prepare(
        "SELECT l.source_id,l.target_url FROM capture_source_links l
         JOIN inbox_items src ON src.id=l.source_id
         LEFT JOIN inbox_items target ON target.account_id=src.account_id AND target.normalized_url=l.target_url
         WHERE src.account_id=?1 AND target.repository_id IS NULL
           AND NOT EXISTS (
             SELECT 1 FROM kg_edges e, json_each(e.evidence_json) proof
             WHERE e.account_id=?1 AND e.src_type='inbox_item' AND e.src_id=l.source_id
               AND e.relation='mentions' AND e.dst_type='repository' AND e.id LIKE 'sync-source:%'
               AND proof.value=l.target_url
           )")?;
    let mut rows = stmt.query([account])?;
    let mut by_pair = HashMap::<(String, &str), Vec<String>>::new();
    while let Some(row) = rows.next()? {
        let url: String = row.get(1)?;
        let Some(name) = github_name(&url) else {
            continue;
        };
        if let Some(id) = changed.get(&name) {
            let id = id.ok_or(rusqlite::Error::InvalidQuery)?;
            by_pair.entry((row.get(0)?, id)).or_default().push(url);
        }
    }
    if by_pair.is_empty() {
        return Ok(());
    }
    let mut save = tx.prepare(
        "INSERT INTO kg_edges(id,account_id,src_type,src_id,relation,dst_type,dst_id,origin,status,evidence_json)
         VALUES ('sync-source:'||lower(hex(randomblob(16))),?1,'inbox_item',?2,'mentions','repository',?3,'rule','suggested',?4)
         ON CONFLICT(account_id,src_type,src_id,relation,dst_type,dst_id) DO UPDATE SET
            evidence_json=(SELECT json_group_array(value) FROM (
                SELECT value FROM json_each(kg_edges.evidence_json)
                UNION SELECT value FROM json_each(excluded.evidence_json)))
         WHERE kg_edges.id LIKE 'sync-source:%' AND kg_edges.origin='rule' AND kg_edges.status='suggested'")?;
    for ((source, id), urls) in by_pair {
        let evidence = serde_json::to_string(&urls)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        let written = save.execute(params![account, source, id, evidence])?;
        if written != 1 {
            return Err(rusqlite::Error::StatementChangedRows(written));
        }
    }
    Ok(())
}
