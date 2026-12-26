//! 只在当前读事务内按账号核对标签。名称仅供显示，不能参与查找或关联。
use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagFilterCount {
    pub id: String,
    pub name: String,
    pub count: i64,
}

impl Normalized {
    fn cleared_tag(&self) -> Self {
        Self {
            tag: None,
            ..self.clone()
        }
    }
}

pub(super) fn tag_counts(
    db: &Connection,
    filters: &Normalized,
) -> Result<Vec<TagFilterCount>, String> {
    if !filters.connected {
        return Ok(Vec::new());
    }
    // 先限定有效关联，交集为零时只保留仍有效的当前选择。末个关联移除后不保留空项。
    let scope = filters.cleared_tag();
    let sql = format!(
        "SELECT tg.id,tg.name,COUNT(DISTINCT CASE WHEN {FILTER_WHERE} THEN r.id END) AS n
         {JOINS}
         JOIN repo_tags link ON link.repo_id=r.id
         JOIN tags tg ON tg.id=link.tag_id AND tg.account_id=r.account_id
         WHERE tg.account_id=:account_id AND r.sync_status='active'
         GROUP BY tg.id,tg.name HAVING n>0 OR tg.id=:selected
         ORDER BY n DESC, tg.name COLLATE NOCASE ASC, tg.id ASC"
    );
    let failed = |_: rusqlite::Error| "无法读取个人标签".to_owned();
    let mut statement = db.prepare(&sql).map_err(failed)?;
    let rows = statement
        .query_map(filter_params!(scope,":selected"=>filters.tag), |row| {
            Ok(TagFilterCount {
                id: row.get(0)?,
                name: row.get(1)?,
                count: row.get(2)?,
            })
        })
        .map_err(failed)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(failed)
}
