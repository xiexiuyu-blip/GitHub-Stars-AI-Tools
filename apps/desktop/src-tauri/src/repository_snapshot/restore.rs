//! Gist v1 的旧条目可能只给项目名。已知名称转手时，宁可拒绝这份导入也不覆盖新仓。
use super::github_id;
use crate::storage::{
    normalize_repository_full_name_lookup_key, RepositoryLibrarySnapshotRepository,
};
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};

fn reused_names(conn: &Connection, account: &str) -> Result<HashSet<String>, String> {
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
    let mut names = rows
        .collect::<rusqlite::Result<HashSet<_>>>()
        .map_err(|e| e.to_string())?;

    // 原仓改名且仍活跃时没有让出旧名的隐藏行。原帖中保留的旧地址也能识别冲突。
    let mut history = conn
        .prepare(
            "SELECT DISTINCT proof.value, r.full_name
         FROM kg_edges e JOIN repositories r ON r.account_id=e.account_id AND r.id=e.dst_id
         JOIN json_each(e.evidence_json) proof
         WHERE e.account_id=?1 AND e.src_type='inbox_item' AND e.relation='mentions'
           AND e.dst_type='repository' AND e.id LIKE 'sync-source:%'",
        )
        .map_err(|e| format!("读取仓库原始来源失败：{e}"))?;
    let links = history
        .query_map([account], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    for link in links {
        let (url, current) = link.map_err(|e| e.to_string())?;
        if let Some(name) = super::sources::github_name(&url) {
            if !current.eq_ignore_ascii_case(&name) {
                names.insert(name);
            }
        }
    }
    super::changes::load(conn, account, &mut names)?;
    Ok(names)
}

pub(super) struct Targets {
    all: HashSet<String>,
    active: HashSet<String>,
    by_name: HashMap<String, String>,
    ambiguous: HashSet<String>,
    released: HashSet<String>,
}

impl Targets {
    // 必须和应用备份在同一个写事务，避免读完旧名称后被并发同步换主。
    pub(super) fn load(conn: &Connection, account: &str) -> Result<Self, String> {
        let mut targets = Self {
            all: HashSet::new(),
            active: HashSet::new(),
            by_name: HashMap::new(),
            ambiguous: HashSet::new(),
            released: reused_names(conn, account)?,
        };
        let mut stmt = conn
            .prepare(
                "SELECT id,lower(full_name),sync_status='active'
             FROM repositories WHERE account_id=?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([account], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (id, name, active) = row.map_err(|e| e.to_string())?;
            if active {
                targets.active.insert(id.clone());
            }
            targets.all.insert(id.clone());
            if targets.by_name.insert(name.clone(), id).is_some() {
                targets.ambiguous.insert(name);
            }
        }
        Ok(targets)
    }

    pub(super) fn library(
        &self,
        account: &str,
        key: &str,
        number: Option<&str>,
    ) -> Result<(String, bool), String> {
        if self.ambiguous.contains(key) {
            return Err("本机有多个同名仓库，无法确定备份归属。".into());
        }
        let occupant = self.by_name.get(key);
        let id = if let Some(number) = number {
            let id = format!("{account}:{number}");
            if github_id(account, &id).is_none() {
                return Err("仓库备份里的 GitHub ID 无效，未导入。".into());
            }
            if occupant.is_some_and(|other| *other != id) {
                return Err("备份里的仓库名已由另一项目使用，未导入。请核对仓库 ID。".into());
            }
            id
        } else {
            if self.released.contains(key) {
                return Err(
                    "旧备份没有仓库 ID，项目名曾经变更。请改用带仓库 ID 的备份，原资料已保留。"
                        .into(),
                );
            }
            match occupant {
                Some(id) if self.active.contains(id) => id.clone(),
                Some(_) => return Err("旧备份缺少仓库 ID，不能覆盖已移除的同名仓库。".into()),
                None => format!("imported:{account}:{key}"),
            }
        };
        let exists = self.all.contains(&id);
        Ok((id, exists))
    }

    pub(super) fn annotation(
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
            (!source_id.is_empty() && source_id.bytes().all(|c| c.is_ascii_digit()))
                .then_some(source_id)
        });
        if let Some(number) = number {
            return self
                .active
                .get(&format!("{account}:{number}"))
                .map(String::as_str);
        }
        if source_id.contains(':') || self.released.contains(name) || self.ambiguous.contains(name)
        {
            return None;
        }
        self.by_name
            .get(name)
            .filter(|id| self.active.contains(*id))
            .map(String::as_str)
    }
}

pub(super) struct RepositoryName {
    pub display: String,
    pub owner: String,
    pub name: String,
    pub released_key: Option<String>,
}

// v1 没有单独的占名字段。只识别同步端生成且能用源账号、稳定 ID 和原名完整还原的占位行。
// 目标库按自己的账号生成显示名。旧路径只用于记录名称曾经转手，不能用来选择写入目标。
pub(super) fn repository_name(
    row: &RepositoryLibrarySnapshotRepository,
    source: &str,
    account: &str,
) -> Result<RepositoryName, String> {
    if row.full_name.contains('／') || row.full_name.contains("（原仓库") {
        let invalid = "仓库快照中的占位名与原仓库身份不符，未导入。";
        let number = row.github_repository_id.as_deref().ok_or(invalid)?;
        let source_id = format!("{source}:{number}");
        let original = format!("{}/{}", row.owner, row.name);
        if source.trim().is_empty()
            || github_id(source, &source_id).is_none()
            || !row.html_url.is_empty()
            || [&row.owner, &row.name].iter().any(|s| {
                s.is_empty()
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
            })
            || row.full_name != super::store::released_display_name(&original, &source_id)
        {
            return Err(invalid.into());
        }
        return Ok(RepositoryName {
            display: super::store::released_display_name(&original, &format!("{account}:{number}")),
            owner: row.owner.clone(),
            name: row.name.clone(),
            released_key: Some(original.to_ascii_lowercase()),
        });
    }
    // 普通名称保留大小写，兼容旧 URL。
    let raw = row.full_name.trim();
    let full = if raw.is_empty() {
        format!("{}/{}", row.owner.trim(), row.name.trim())
    } else if raw.matches('/').count() == 1 {
        raw.to_owned()
    } else {
        normalize_repository_full_name_lookup_key(raw)
    };
    let (owner, name) = full.split_once('/').ok_or("仓库快照缺少 owner/repo 名称")?;
    if owner.trim().is_empty() || name.trim().is_empty() || name.contains('/') {
        return Err("仓库快照的名称无效。".into());
    }
    Ok(RepositoryName {
        display: format!("{}/{}", owner.trim(), name.trim()),
        owner: owner.trim().to_owned(),
        name: name.trim().to_owned(),
        released_key: None,
    })
}
