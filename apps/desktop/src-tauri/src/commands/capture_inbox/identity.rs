use super::{github, write_transaction, RepositoryLookup, StarRemote};
use rusqlite::{params, Connection, OptionalExtension};

// 名称仅用于寻找待核实的 ID，不能单独证明出处归属。041 保留的让名记录在旧仓消失后仍有效。
pub(super) fn candidate(conn: &Connection, account: &str, name: &str) -> Result<String, String> {
    let sql = "SELECT r.github_repository_id FROM repositories r
        WHERE r.account_id=?1 AND r.full_name=?2 COLLATE NOCASE
          AND r.sync_status='active' AND r.github_repository_id IS NOT NULL
          AND NOT EXISTS (SELECT 1 FROM repositories other WHERE other.account_id=r.account_id
              AND other.full_name=?2 COLLATE NOCASE AND other.id<>r.id)
          AND NOT EXISTS (SELECT 1 FROM repository_renames old WHERE old.account_id=r.account_id
              AND old.old_name=?2 COLLATE NOCASE AND old.repo_id<>r.id)
          AND NOT EXISTS (SELECT 1 FROM capture_source_links link JOIN inbox_items src ON src.id=link.source_id
              WHERE src.account_id=r.account_id AND link.target_url=('https://github.com/' || ?2) COLLATE NOCASE
                AND (link.needs_review=1 OR link.repository_id<>r.id))";
    conn.query_row(sql, params![account, name], |row| row.get::<_, String>(0))
        .optional()
        .map_err(|_| "本机仓库身份读取失败。".to_owned())?
        .ok_or_else(|| "没有可唯一核实的本机仓库身份，原有资料未改动。".to_owned())
}

pub(super) fn confirm_after_read(
    remote: &dyn StarRemote,
    account: &str,
    id: &str,
    name: &str,
) -> Result<github::StarredRepository, String> {
    let number = id.parse().map_err(|_| "仓库 ID 无效。".to_owned())?;
    let repo = remote.repository(account, RepositoryLookup::Id(number))?;
    if repo.account_id != account
        || repo.github_repository_id() != Some(id)
        || !repo.full_name.eq_ignore_ascii_case(name)
    {
        return Err("核对期间仓库身份或名称已变更，请刷新后重试。".into());
    }
    Ok(repo)
}

pub(super) fn record_unstarred(
    connection: &mut Connection,
    account: &str,
    github_id: &str,
) -> Result<Option<String>, String> {
    let tx = write_transaction(connection)?;
    if crate::v2_ops::account_id(&tx)? != account {
        return Err("账号已切换".into());
    }
    tx.execute("UPDATE capture_star_imports SET state='unstarred' WHERE account_id=?1 AND github_repository_id=?2",params![account,github_id]).map_err(|e|e.to_string())?;
    tx.execute("UPDATE repositories SET github_starred=0,sync_status=CASE WHEN retained_locally=1 THEN 'active' ELSE 'removed' END WHERE account_id=?1 AND github_repository_id=?2",params![account,github_id]).map_err(|e|e.to_string())?;
    let retained: Option<String> = tx.query_row(
        "SELECT id FROM repositories WHERE account_id=?1 AND github_repository_id=?2 AND retained_locally=1",
        params![account,github_id], |row| row.get(0)
    ).optional().map_err(|e|e.to_string())?;
    tx.execute("UPDATE inbox_items SET star_import_error='',repository_id=?3 WHERE account_id=?1 AND star_github_repository_id=?2",params![account,github_id,retained]).map_err(|e|e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(retained)
}
