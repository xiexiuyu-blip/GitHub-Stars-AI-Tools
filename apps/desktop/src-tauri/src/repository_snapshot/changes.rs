//! 名称易主记录与快照在同一事务内提交。
use super::Snapshot;
use rusqlite::{params, Connection, Transaction};

use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) fn released_names(
    previous: &HashMap<String, String>,
    snapshot: &Snapshot<'_>,
) -> BTreeMap<String, String> {
    let mut released = BTreeMap::new();
    for (id, name) in previous {
        // 只记录真实路径，原先已让出名称的隐藏行没有半角斜杠。
        if !name.contains('/') {
            continue;
        }
        let renamed = snapshot
            .rows
            .get(id.as_str())
            .is_some_and(|row| !row.full_name.eq_ignore_ascii_case(name));
        let replaced = snapshot
            .names
            .get(&name.to_ascii_lowercase())
            .is_some_and(|other| *other != id);
        if renamed || replaced {
            released.insert(id.clone(), name.clone());
        }
    }
    released
}

pub(super) fn record(
    tx: &Transaction<'_>,
    account: &str,
    released: BTreeMap<String, String>,
) -> Result<(), String> {
    if released.is_empty() {
        return Ok(());
    }
    let receipt: String = tx
        .query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    for (repo, name) in released {
        let written=tx.execute("INSERT INTO repository_renames(receipt_id,account_id,repo_id,old_name) VALUES(?1,?2,?3,?4)",params![receipt, account, repo,name]).map_err(|e|format!("保存仓库改名记录失败：{e}"))?;
        if written != 1 {
            return Err("未保存仓库改名记录，已取消同步。".into());
        }
    }
    Ok(())
}

pub(super) fn load(
    conn: &Connection,
    account: &str,
    names: &mut HashSet<String>,
) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT old_name FROM repository_renames WHERE account_id=?1")
        .map_err(|e| format!("读取仓库改名记录失败：{e}"))?;
    let rows = stmt
        .query_map([account], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    for row in rows {
        names.insert(row.map_err(|e| e.to_string())?.to_ascii_lowercase());
    }
    Ok(())
}
