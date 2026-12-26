//! 试用结论与个人标签。读取不补缺省行，写入只比较、更新发生编辑的字段。
use super::*;
use crate::local_captures::delivery;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    pub account_id: String,
    pub repo_id: String,
    pub connected: bool,
    pub note: String,
    pub tags: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct TrialChange {
    pub original: Snapshot,
    pub note: Option<String>,
    pub tags: Option<Vec<String>>,
}

pub(crate) fn snapshot(
    c: &Connection,
    account: &str,
    id: &str,
    connected: bool,
) -> Result<Option<Snapshot>, String> {
    let note = c
        .query_row(
            "SELECT coalesce(a.note_md,'') FROM repositories r
 LEFT JOIN annotations a ON a.repo_id=r.id
 WHERE r.id=?1 AND r.account_id=?2 AND r.sync_status='active'
 AND (a.account_id IS NULL OR a.account_id=r.account_id)",
            params![id, account],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| "读取试用结论失败")?;
    let Some(note) = note else { return Ok(None) };
    let tags = annotations::list_repository_tags(c, id, account)?
        .into_iter()
        .map(|t| t.name)
        .collect();
    Ok(Some(Snapshot {
        account_id: account.into(),
        repo_id: id.into(),
        connected,
        note,
        tags,
    }))
}

fn update_tags(
    tx: &rusqlite::Transaction<'_>,
    account: &str,
    id: &str,
    names: &[String],
) -> Result<(), String> {
    if names.len() > 12 {
        return Err("单个工具最多加 12 个个人标签".into());
    }
    let all = annotations::list_tags(tx, account)?;
    let mut chosen = HashSet::new();
    let mut keep = HashSet::new();
    for name in names {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err("请填写标签名".into());
        }
        if name.chars().count() > 24 {
            return Err("单个标签最多 24 个字".into());
        }
        let key = name.to_lowercase();
        if !chosen.insert(key.clone()) {
            return Err("这个标签已经加上了".into());
        }
        let tag = if let Some(existing) = all
            .iter()
            .find(|t| t.name == name)
            .or_else(|| all.iter().find(|t| t.name.trim().to_lowercase() == key))
        {
            existing.id.clone()
        } else {
            annotations::upsert_tag(tx, account, name, None)
                .map_err(|_| "新建标签失败")?
                .id
        };
        keep.insert(tag);
    }
    for t in annotations::list_repository_tags(tx, id, account)? {
        if !keep.remove(&t.id) {
            tx.execute(
                "DELETE FROM repo_tags WHERE repo_id=?1 AND tag_id=?2",
                params![id, t.id],
            )
            .map_err(|_| "移除标签失败")?;
        }
    }
    for tag in keep {
        tx.execute(
            "INSERT INTO repo_tags(repo_id,tag_id) VALUES(?1,?2)",
            params![id, tag],
        )
        .map_err(|_| "保存个人标签失败")?;
    }
    Ok(())
}

impl AppStorage {
    pub(crate) fn save_trial_record(&self, change: &TrialChange) -> Result<Snapshot, String> {
        self.write(|tx| {
            let before = &change.original;
            let id = &before.repo_id;
            let account = &before.account_id;
            if delivery::visible(tx)? != Some((account.clone(), before.connected)) {
                return Err("账号已变化，请重新打开项目".into());
            }
            let load = || {
                snapshot(tx, account, id, before.connected)?
                    .ok_or_else(|| "项目已变化，请重新打开".to_owned())
            };
            let now = load()?;
            if (change.note.is_some() && before.note != now.note)
                || (change.tags.is_some() && before.tags != now.tags)
            {
                return Err("试用记录已经更新，请重新打开项目核对".into());
            }
            if let Some(note) = change.note.as_ref().filter(|v| **v != now.note) {
                if note.chars().count() > 2000 {
                    return Err("试用结论最多 2000 个字，请精简后再保存".into());
                }
                tx.execute(
                    "INSERT INTO annotations(repo_id,account_id,note_md) VALUES(?1,?2,?3)
                     ON CONFLICT(repo_id) DO UPDATE SET note_md=excluded.note_md,
                       updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
                     WHERE annotations.account_id=excluded.account_id",
                    params![id, account, note],
                )
                .map_err(|_| "保存结论失败")?;
            }
            if let Some(names) = change.tags.as_ref().filter(|v| **v != now.tags) {
                with_private_tag_edit(tx, account, Some(id), None, || {
                    update_tags(tx, account, id, names)
                })?;
            }
            load()
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Feedback {
    pub id: String,
    pub reading_group: String,
    pub archived: bool,
    pub trial_note: Option<String>,
}

// 从已保留的会话恢复或精选返回时只重查这些行，避免逐个加载 README 或再次发起精选。
pub(crate) fn feedback(c: &Connection, ids: &[String]) -> Result<Vec<Feedback>, String> {
    if ids.is_empty() || ids.len() > 32 || ids.iter().any(|id| id.len() > 512) {
        return Err("请核对候选范围".into());
    }
    let account = delivery::visible(c)?.ok_or("无法确认当前账号")?.0;
    let mut stmt=c.prepare("SELECT r.id,a.read_status,coalesce(r.archived,0),nullif(substr(trim(a.note_md),1,160),'')
 FROM repositories r LEFT JOIN annotations a ON a.repo_id=r.id AND a.account_id=r.account_id
 WHERE r.account_id=?1 AND r.sync_status='active' AND r.id IN (SELECT value FROM json_each(?2))").map_err(|_|"读取试用状态失败")?;
    let rows = stmt
        .query_map(
            params![
                account,
                serde_json::to_string(ids).map_err(|_| "无法确认候选")?
            ],
            |r| {
                Ok(Feedback {
                    id: r.get(0)?,
                    reading_group: crate::library_view::reading_group_name(
                        r.get::<_, Option<String>>(1)?.as_deref(),
                    )
                    .into(),
                    archived: r.get(2)?,
                    trial_note: r.get(3)?,
                })
            },
        )
        .map_err(|_| "读取试用状态失败")?;
    rows.collect::<Result<_, _>>()
        .map_err(|_| "试用记录不完整".into())
}
impl AppStorage {
    pub(crate) fn solve_feedback(&self, ids: &[String]) -> Result<Vec<Feedback>, String> {
        self.read(|tx| feedback(tx, ids))
    }
}
