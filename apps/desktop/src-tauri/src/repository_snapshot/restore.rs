//! Gist v1 的旧条目可能只给项目名。已知名称转手时，宁可拒绝这份导入也不覆盖新仓。
use super::github_id;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub(crate) fn reused_names(path: &Path, account: &str) -> Result<HashSet<String>, String> {
    let conn = crate::v2_ops::open_db(path)?;
    let mut stmt = conn
        .prepare(
            "SELECT lower(owner || '/' || name) FROM repositories
         WHERE account_id=?1 AND sync_status<>'active'
           AND full_name <> (owner || '/' || name) COLLATE NOCASE",
        )
        .map_err(|e| format!("读取历史仓库名失败：{e}"))?;
    let rows = stmt
        .query_map([account], |row| row.get(0))
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|e| e.to_string())
}

pub(crate) fn library_id(
    account: &str,
    key: &str,
    remote_id: Option<&str>,
    local_id: Option<&String>,
    reused: &HashSet<String>,
) -> Result<String, String> {
    if let Some(number) = remote_id {
        let id = format!("{account}:{number}");
        if github_id(account, &id).is_none() {
            return Err("仓库备份里的 GitHub ID 无效，未导入。".into());
        }
        if local_id.is_some_and(|current| *current != id) {
            return Err("备份里的仓库名已由另一项目使用，未导入。请核对仓库 ID。".into());
        }
        return Ok(id);
    }
    if reused.contains(key) {
        return Err(
            "这份旧备份缺少仓库 ID，且项目名曾被其他仓库使用。为保留原资料，未导入。".into(),
        );
    }
    Ok(local_id
        .cloned()
        .unwrap_or_else(|| format!("imported:{account}:{key}")))
}

/// 当前备份有账号前缀，早期备份只有数字。只有没有数字身份的旧记录才按无歧义的名字找回。
pub(crate) struct AnnotationTargets {
    pub active: HashSet<String>,
    pub by_name: HashMap<String, String>,
    pub reused: HashSet<String>,
}

impl AnnotationTargets {
    pub fn find(
        &self,
        account: &str,
        source_account: &str,
        source_id: &str,
        name: &str,
    ) -> Option<&str> {
        if let Some(id) = self.active.get(source_id) {
            return Some(id);
        }
        let number = github_id(source_account, source_id).or_else(|| {
            (!source_id.is_empty() && source_id.bytes().all(|ch| ch.is_ascii_digit()))
                .then_some(source_id)
        });
        if let Some(number) = number {
            return self
                .active
                .get(&format!("{account}:{number}"))
                .map(String::as_str);
        }
        if source_id.starts_with("imported:") || self.reused.contains(name) {
            return None;
        }
        self.by_name.get(name).map(String::as_str)
    }
}
