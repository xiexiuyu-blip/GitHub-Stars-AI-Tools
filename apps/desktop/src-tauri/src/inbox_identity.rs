use rusqlite::{params, Connection};

// i 是收集条目，r 是此账号按原链接现名找到的活动候选（允许为空）。
pub(crate) const CONFLICT: &str = "CASE WHEN i.item_type='github_repository'
    AND i.star_github_repository_id IS NULL AND i.repository_id IS NULL THEN (
        EXISTS (SELECT 1 FROM repository_renames old WHERE old.account_id=i.account_id
            AND old.old_name=substr(i.normalized_url,length('https://github.com/')+1) COLLATE NOCASE
            AND old.repo_id IS NOT r.id)
        OR EXISTS (SELECT 1 FROM capture_source_links link JOIN inbox_items src ON src.id=link.source_id
            WHERE src.account_id=i.account_id AND link.target_url=i.normalized_url COLLATE NOCASE
            AND (link.needs_review=1 OR (link.repository_id IS NOT NULL AND link.repository_id IS NOT r.id)))
        OR EXISTS (SELECT 1 FROM repositories other WHERE other.account_id=i.account_id
            AND other.full_name=substr(i.normalized_url,length('https://github.com/')+1) COLLATE NOCASE
            AND (other.id IS NOT r.id OR other.github_repository_id IS NULL))
    ) ELSE 0 END";

pub(crate) fn candidate(
    conn: &Connection,
    account: &str,
    item: &str,
) -> Result<Option<String>, String> {
    let sql = format!("SELECT r.github_repository_id, {CONFLICT} FROM inbox_items i
        LEFT JOIN repositories r ON r.account_id=i.account_id AND r.sync_status='active'
            AND r.full_name=substr(i.normalized_url,length('https://github.com/')+1) COLLATE NOCASE
        WHERE i.account_id=?1 AND i.id=?2 AND i.repository_id IS NULL AND i.star_github_repository_id IS NULL");
    let (id, conflict) = conn
        .query_row(&sql, params![account, item], |r| {
            Ok((r.get(0)?, r.get::<_, bool>(1)?))
        })
        .map_err(|_| "收集条目的身份已变更，请刷新后核对。".to_owned())?;
    if conflict {
        return Err("原链接已有其他身份记录，请先核对项目；未执行收藏。".into());
    }
    Ok(id)
}
