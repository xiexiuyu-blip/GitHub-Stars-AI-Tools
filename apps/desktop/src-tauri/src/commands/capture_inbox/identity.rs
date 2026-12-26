use super::{github, write_transaction, RepositoryLookup, StarRemote};
use rusqlite::{params, Connection, OptionalExtension};

pub(super) fn confirm_after_read(
    remote: &dyn StarRemote,
    account: &str,
    id: &str,
    name: &str,
) -> Result<github::StarredRepository, String> {
    let number = id.parse().map_err(|_| "项目 ID 无效。".to_owned())?;
    let repo = remote.repository(account, RepositoryLookup::Id(number))?;
    if repo.account_id != account
        || repo.github_repository_id() != Some(id)
        || !repo.full_name.eq_ignore_ascii_case(name)
    {
        return Err("核对期间项目身份或名称已变更，请刷新后重试。".into());
    }
    Ok(repo)
}

pub(super) fn record_unstarred(
    connection: &mut Connection,
    account: &str,
    github_id: &str,
    item: &str,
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
    tx.execute("UPDATE inbox_items SET star_import_error='',repository_id=?3 WHERE account_id=?1 AND star_github_repository_id=?2 AND id=?4",params![account,github_id,retained,item]).map_err(|e|e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(retained)
}
