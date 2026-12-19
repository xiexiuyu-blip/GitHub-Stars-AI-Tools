use super::{outdated_sql, Connection, CURRENT_REPOSITORY, NOT_CONFIRMED_SQL};
/// 按当前账号的仓库只归入一个分组。先看说明，再看是否有重写任务。
pub(super) fn organizing_counts(conn: &Connection) -> Result<(i64, i64, i64, i64), String> {
    let outdated = outdated_sql();
    let sql = format!(
        "WITH queued AS (
           SELECT DISTINCT account_id, target_id FROM ai_jobs
           WHERE job_type='repo_card' AND status IN ('queued','running')
         ), classified AS (
           SELECT CASE
             WHEN IFNULL(trim(repo_ai_documents.card_json),'')='' THEN 'missing'
             WHEN ({outdated}) AND {NOT_CONFIRMED_SQL} THEN 'outdated'
             WHEN queued.target_id IS NOT NULL THEN 'rewrite'
           END AS reason
           FROM repositories
           LEFT JOIN repo_ai_documents ON repo_ai_documents.repo_id=repositories.id
           LEFT JOIN queued ON queued.target_id=repositories.id AND queued.account_id=repositories.account_id
           WHERE repositories.sync_status='active' AND {CURRENT_REPOSITORY}
         )
         SELECT COUNT(*), COUNT(*) FILTER(WHERE reason='missing'),
                COUNT(*) FILTER(WHERE reason='outdated'), COUNT(*) FILTER(WHERE reason='rewrite')
         FROM classified"
    );
    conn.query_row(&sql, [], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })
    .map_err(|error| format!("待整理数读取失败：{error}"))
}
