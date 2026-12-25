use super::*;
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalLibraryCaptureSource {
    pub capture_id: String,
    pub origin_id: String,
    pub title: String,
    pub source_url: String,
    pub note: String,
    pub original_urls: Vec<String>,
    pub skill_path: Option<String>,
    pub match_basis: &'static str,
    // 042 原表没有时间列，不能拿同步时间充当原帖时间。
    pub captured_at: Option<String>,
}

// 043 只允许项目目标持有数字 ID。Skill 必须保留具体目录，仅在有对应核实记录时展示关联。
pub(super) fn library_local_capture_sources(
    c: &Connection,
    account: &str,
    id: &str,
    name: &str,
) -> Result<Vec<LocalLibraryCaptureSource>, String> {
    let Some(number) = crate::repository_snapshot::github_id(account, id) else {
        return Ok(vec![]);
    };
    let mut query=c.prepare("WITH project AS (
   SELECT id,url,github_repository_id AS gid FROM local_targets WHERE kind='项目'
 ), matches AS (
   SELECT t.id,t.kind,t.label,t.url,o.source_id,(coalesce(t.github_repository_id=?1,0) OR t.kind='Skill') verified
   FROM local_targets t JOIN local_origins o ON o.target_id=t.id
   WHERE t.github_repository_id=?1 OR (t.kind='Skill' AND EXISTS (
       SELECT 1 FROM capture_source_links l JOIN inbox_items i ON i.id=l.source_id
       WHERE l.repository_id=?4 AND l.needs_review=0 AND i.account_id=?3 AND l.target_url=t.url
       AND i.status<>'archived'))
    OR (t.github_repository_id IS NULL
    AND (t.kind='项目' AND t.url='https://github.com/'||lower(?2) COLLATE NOCASE
      )
    AND NOT EXISTS(SELECT 1 FROM repository_renames h WHERE h.account_id=?3 AND h.old_name=?2)
    AND NOT EXISTS(SELECT 1 FROM project p WHERE p.url='https://github.com/'||lower(?2) COLLATE NOCASE AND p.gid<>?1)
    AND NOT EXISTS(SELECT 1 FROM repositories r WHERE r.account_id=?3 AND r.full_name=?2 COLLATE NOCASE AND r.id<>?4)))
 SELECT s.id,m.id,s.title,s.source_url,s.note,m.kind,m.label,coalesce(m.verified,0),m.url,
 (SELECT json_group_array(url) FROM local_project_urls u WHERE u.source_id=s.id
    AND (u.url=m.url OR (SELECT count(*) FROM local_origins o JOIN local_targets t ON o.target_id=t.id
      WHERE t.kind='项目' AND o.source_id=s.id)=1 OR EXISTS(SELECT 1 FROM repository_renames h WHERE h.repo_id=?4 AND h.account_id=?3
       AND u.url='https://github.com/'||lower(h.old_name) COLLATE NOCASE)))
 FROM matches m JOIN local_captures s ON s.id=m.source_id WHERE s.archived=0
 ORDER BY s.rowid DESC, m.verified DESC,m.id").map_err(|_|"无法核对本机收集记录")?;
    let rows = query
        .query_map(params![number, name, account, id], |r| {
            let skill = r.get::<_, String>(5)? == "Skill";
            let label = r.get::<_, String>(6)?;
            let path = skill.then(|| label.splitn(3, '/').nth(2).unwrap_or_default().to_owned());
            let urls: Vec<String> =
                serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default();
            let verified = r.get::<_, bool>(7)?;
            Ok(LocalLibraryCaptureSource {
                capture_id: r.get(0)?,
                origin_id: r.get(1)?,
                title: if verified { r.get(2)? } else { String::new() },
                source_url: if verified { r.get(3)? } else { String::new() },
                note: if verified { r.get(4)? } else { String::new() },
                original_urls: if skill { vec![r.get(8)?] } else { urls },
                skill_path: path,
                match_basis: if verified { "github_id" } else { "url_hint" },
                captured_at: None,
            })
        })
        .map_err(|_| "读取本机收集记录失败")?;
    let mut items: Vec<LocalLibraryCaptureSource> = Vec::new();
    let mut seen = std::collections::HashMap::<String, usize>::new();
    for row in rows {
        let mut item = row.map_err(|_| "本机收集记录不完整")?;
        if let Some(i) = seen.get(&item.capture_id) {
            let current = &mut items[*i];
            for url in item.original_urls.drain(..) {
                if !current.original_urls.contains(&url) {
                    current.original_urls.push(url);
                }
            }
            if let Some(path) = item.skill_path {
                current.skill_path = Some(match current.skill_path.take() {
                    Some(prev) => format!("{prev}、{path}"),
                    None => path,
                });
            }
        } else {
            seen.insert(item.capture_id.clone(), items.len());
            items.push(item);
        }
    }
    Ok(items)
}
