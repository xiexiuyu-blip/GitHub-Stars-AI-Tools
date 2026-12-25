use super::*;
use rusqlite::Connection;

pub(crate) struct Candidate {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub stars: i64,
    pub proof: Proof,
}

// 返回整份命中集合，分页、保留选中、分类计数及快捷面板截取均在本步骤之后。
pub(crate) fn candidates(
    c: &Connection,
    account: &str,
    terms: &[String],
) -> Result<Vec<Candidate>, String> {
    let groups = expand_query_groups(terms)?;
    let mut stmt=c.prepare("SELECT r.id,r.full_name,coalesce(nullif(d.one_liner_zh,''),r.description,''),r.stars_count,
  r.full_name||char(10)||coalesce(r.description,'')||char(10)||r.topics_json||char(10)||
  coalesce(d.one_liner_zh,'')||char(10)||coalesce(d.summary_zh,'')||char(10)||coalesce(d.keywords_json,'')
  FROM repositories r LEFT JOIN repo_ai_documents d ON d.repo_id=r.id
  WHERE r.account_id=?1 AND r.sync_status='active'").map_err(|_|"无法准备本机查询")?;
    let mut result = Vec::new();
    let mut rows = stmt.query([account]).map_err(|_| "读取本机收藏失败")?;
    while let Some(r) = rows.next().map_err(|_| "读取本机收藏失败")? {
        let fields = r
            .get_ref(4)
            .map_err(|_| "项目信息不完整")?
            .as_str()
            .map_err(|_| "项目信息不是文本")?;
        if let Some(proof) = match_item(&groups, &fold(fields)) {
            result.push(Candidate {
                id: r.get(0).map_err(|_| "缺少项目编号")?,
                name: r.get(1).map_err(|_| "缺少名称")?,
                subtitle: r.get(2).map_err(|_| "缺少简介")?,
                stars: r.get(3).map_err(|_| "缺少星数")?,
                proof,
            });
        }
    }
    Ok(result)
}
