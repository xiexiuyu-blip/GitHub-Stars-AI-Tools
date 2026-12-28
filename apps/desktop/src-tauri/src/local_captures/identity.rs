use super::*;
use rusqlite::Transaction;

// 只接受显式收藏中按名称、数字 ID 两次核对过的身份，与账号侧绑定一起提交。
// 新地址保留其候选 ID，避免旧地址再次分配时把新帖自动指向原仓库。
pub(crate) fn confirm_project(
    tx: &Transaction<'_>,
    target: &str,
    url: &str,
    github_id: &str,
) -> Result<(), String> {
    discovery::check_target(tx, target, github_id)?;
    discovery::link_confirmed(tx, target, url, github_id)?;
    let prior: Option<String> = tx
        .query_row(
            "SELECT id FROM local_targets WHERE github_repository_id=?1 AND id<>?2",
            params![github_id, target],
            |r| r.get(0),
        )
        .optional()
        .map_err(failure)?;
    if let Some(prior) = prior {
        // 同一帖若同时勾选了两个地址只计一次。原始地址记录不随项目改名。
        tx.execute(
            "UPDATE OR IGNORE local_origins SET target_id=?1 WHERE target_id=?2",
            params![target, prior],
        )
        .map_err(failure)?;
        tx.execute("DELETE FROM local_origins WHERE target_id=?1 AND EXISTS(
           SELECT 1 FROM local_origins current WHERE current.source_id=local_origins.source_id AND current.target_id=?2)",
           params![prior,target]).map_err(failure)?;
        tx.execute("DELETE FROM local_targets WHERE id=?1", [prior])
            .map_err(failure)?;
    }
    if tx.execute("UPDATE local_targets SET github_repository_id=?1
        WHERE id=?2 AND kind='项目' AND url=?3 AND (github_repository_id IS NULL OR github_repository_id=?1)",
        params![github_id,target,url]).map_err(failure)?!=1{
        return Err("项目身份已变化，请重新核对。".into());
    }
    Ok(())
}
