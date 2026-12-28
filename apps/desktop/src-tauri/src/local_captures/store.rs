use super::*;
#[cfg(test)]
pub(crate) fn save(path: &Path, d: &Draft) -> Result<String, String> {
    save_with_state(path, d).map(|r| r.id)
}
pub(super) fn request_hash(d: &Draft) -> Result<String, String> {
    Ok(digest(&serde_json::to_vec(d).map_err(|_| "无法核对原文")?))
}
pub(super) fn save_with_state(path: &Path, d: &Draft) -> Result<Receipt, String> {
    let post = candidates::origin(d)?;
    if (d.body.trim().is_empty() && post.is_none())
        || d.request_id.is_empty()
        || d.request_id.len() > 128
    {
        return Err("请粘贴原文或链接后再保存。".into());
    }
    let hash = request_hash(d)?;
    let mut c = v2_ops::open_db(path)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(failure)?;
    let discovery_key = discovery::key(&tx, d)?;
    let previous = tx
        .query_row(
            "SELECT digest,source_id,archived FROM local_receipts JOIN local_captures ON id=source_id WHERE request_id=?1",
            [&d.request_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_,String>(1)?,r.get::<_,bool>(2)?)),
        )
        .optional()
        .map_err(failure)?;
    if let Some((_, id, archived)) = previous.as_ref().filter(|(prev, _, _)| *prev == hash) {
        return Ok(Receipt {
            id: id.clone(),
            archived: *archived,
            duplicate: true,
        });
    }
    if let Some(key) = discovery_key.as_deref() {
        if let Some(found) = discovery::previous(&tx, key)? {
            if let Some((_, id, _)) = &previous {
                if id != &found.id || digest(d.request_id.as_bytes()) != *id {
                    return Err("同一次提交内容已变化，请刷新后重新保存。".into());
                }
            } else {
                tx.execute(
                    "INSERT INTO local_receipts VALUES(?1,?2,?3)",
                    params![d.request_id, hash, found.id],
                )
                .map_err(failure)?;
            }
            discovery::register(&tx, key, &found.id)?;
            tx.commit().map_err(failure)?;
            return Ok(found);
        }
    }
    if let Some((previous_hash, source, _)) = previous {
        // 旧版发现记录只有地址，今天同名的项目可能已换主。即使原文相同，也不补绑身份。
        if discovery_key.is_some() && source == digest(d.request_id.as_bytes()) {
            return Err(discovery::unmatched(d, &previous_hash)?);
        }
        return Err("同一次提交内容已变化，请刷新后重新保存。".into());
    }
    let targets = candidates::preview(&tx, d)?;
    let mut selected: HashSet<_> = d.selected.iter().collect();
    let platform = post.as_ref().map(|p| p.platform.as_str()).unwrap_or("本机");
    let id = d
        .source_id
        .clone()
        .unwrap_or_else(|| digest(d.request_id.as_bytes()));
    if d.source_id.is_some() {
        if tx.execute("UPDATE local_captures SET title=?2,body=?3,source_url=?4,platform=?5,channel=?6,note=?7,revision=revision+1 WHERE id=?1 AND revision=?8 AND archived=0",
         params![id,d.title,d.body,d.source_url,platform,d.channel,d.note,d.revision]).map_err(failure)?!=1{return Err("原文已更新或归档，请重新打开。".into());}
    } else {
        tx.execute("INSERT INTO local_captures(id,title,body,source_url,platform,channel,note) VALUES(?1,?2,?3,?4,?5,?6,?7)",params![id,d.title,d.body,d.source_url,platform,d.channel,d.note]).map_err(failure)?;
    }
    for t in targets {
        if selected.remove(&t.id) {
            let m = t.matched.as_ref().ok_or("缺少预览")?;
            if !m.selectable()
                || d.preview_stamps
                    .as_ref()
                    .is_some_and(|stamps| stamps.get(&t.id) != Some(&m.stamp()))
            {
                return Err("候选已变化，请重新预览。".into());
            }
            link_target(&tx, &id, &t)?;
        }
    }
    if !selected.is_empty() {
        return Err("候选已变化，请重新勾选。".into());
    }
    tx.execute(
        "INSERT INTO local_receipts VALUES(?1,?2,?3)",
        params![d.request_id, hash, id],
    )
    .map_err(failure)?;
    if let Some(key) = discovery_key {
        discovery::register(&tx, &key, &id)?;
    }
    tx.commit().map_err(failure)?;
    Ok(Receipt {
        id,
        archived: false,
        duplicate: false,
    })
}
pub(super) fn link_target(
    tx: &rusqlite::Transaction<'_>,
    id: &str,
    t: &Target,
) -> Result<(), String> {
    tx.execute("INSERT INTO local_targets(id,kind,url,label) VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO NOTHING",params![t.id,t.kind,t.url,t.label]).map_err(failure)?;
    tx.execute(
        "INSERT INTO local_origins VALUES(?1,?2) ON CONFLICT DO NOTHING",
        params![id, t.id],
    )
    .map_err(failure)?;
    Ok(())
}
pub(super) fn archive(path: &Path, id: &str, archived: bool) -> Result<(), String> {
    let mut c = v2_ops::open_db(path)?;
    let tx = c.transaction().map_err(failure)?;
    if tx.execute("UPDATE local_captures SET archived=?2,revision=revision+1 WHERE id=?1 AND archived<>?2",params![id,archived]).map_err(failure)?!=1{return Err("条目状态已变，请刷新。".into());}
    tx.commit().map_err(failure)
}
#[cfg(test)]
pub(super) fn list(
    path: &Path,
    keyword: &str,
    archived: bool,
    offset: u32,
) -> Result<Vec<Source>, String> {
    query(path, keyword, archived, offset, None)
}
pub(super) fn query(
    path: &Path,
    keyword: &str,
    archived: bool,
    offset: u32,
    target_id: Option<&str>,
) -> Result<Vec<Source>, String> {
    read_rows(path, keyword, archived, offset, target_id, None)
}
pub(super) fn one(path: &Path, id: &str) -> Result<Source, String> {
    read_rows(path, "", false, 0, None, Some(id))?
        .pop()
        .ok_or_else(|| "本机原帖已归档或不存在。".into())
}
fn read_rows(
    path: &Path,
    keyword: &str,
    archived: bool,
    offset: u32,
    target_id: Option<&str>,
    source_id: Option<&str>,
) -> Result<Vec<Source>, String> {
    if keyword.len() > 1024 || target_id.is_some_and(|t| t.len() > 128) {
        return Err("关键词过长".into());
    }
    let mut c = v2_ops::open_db(path)?;
    let tx = c.transaction().map_err(failure)?;
    let mut stmt=tx.prepare("SELECT id,revision,title,body,source_url,platform,channel,note,archived FROM local_captures s
        WHERE (?4 IS NOT NULL AND s.id IN (SELECT source_id FROM local_origins WHERE target_id=?4))
        OR (?4 IS NULL AND (?5 IS NULL OR id=?5) AND archived=?1 AND (?2='' OR instr(lower(title||char(10)||body||char(10)||note||char(10)||channel||char(10)||source_url),lower(?2))>0 OR
        EXISTS(SELECT 1 FROM local_origins o JOIN local_targets t ON o.target_id=t.id WHERE o.source_id=s.id AND instr(lower(t.label),lower(?2))>0)))
        ORDER BY s.rowid DESC LIMIT 20 OFFSET ?3").map_err(failure)?;
    let account = delivery::connected(&tx)?;
    let mut links=tx.prepare("SELECT t.id,kind,url,label,(SELECT count(*) FROM local_origins WHERE target_id=t.id),
        (SELECT id FROM repositories r WHERE r.account_id=?2 AND r.sync_status='active'
          AND r.id=?2||':'||t.github_repository_id AND t.kind='项目')
       FROM local_targets t JOIN local_origins o ON o.target_id=t.id WHERE source_id=?1 ORDER BY o.rowid").map_err(failure)?;
    let mut urls = tx
        .prepare("SELECT url FROM local_project_urls WHERE source_id=?1 ORDER BY rowid")
        .map_err(failure)?;
    let rows = stmt
        .query_map(
            params![archived, keyword.trim(), offset, target_id, source_id],
            |r| {
                let id: String = r.get(0)?;
                let targets = links
                    .query_map(params![id, account], |t| {
                        Ok(Target {
                            id: t.get(0)?,
                            kind: t.get(1)?,
                            url: t.get(2)?,
                            label: t.get(3)?,
                            origins: t.get(4)?,
                            repository_id: t.get(5)?,
                            matched: None,
                            blocked_reason: None,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let project_urls = urls
                    .query_map([&id], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<String>>>()?;
                Ok(Source {
                    project_urls,
                    id,
                    revision: r.get(1)?,
                    title: r.get(2)?,
                    body: r.get(3)?,
                    source_url: r.get(4)?,
                    platform: r.get(5)?,
                    channel: r.get(6)?,
                    note: r.get(7)?,
                    archived: r.get(8)?,
                    targets,
                })
            },
        )
        .map_err(failure)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(failure)
}
