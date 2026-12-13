//! 040 没有仓库别名表。只给实际发生名称变更的 Stars 同步保存一条已完成的任务记录。
//! 保存原 ID 和让出的名字，不生成占位仓库、收集条目、图谱关系或待运行任务。
use super::Snapshot;
use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Serialize, Deserialize)]
struct Changes {
    // 本地 ID → 变更前的全名。即便原 ID 后来取回原名，也不能证明无 ID 备份属于哪一任。
    released: BTreeMap<String, String>,
}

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
    let payload = serde_json::to_string(&Changes { released }).map_err(|e| e.to_string())?;
    let written = tx
        .execute(
            "INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
         SELECT k,?1,'sync_stars','succeeded',k,?2
         FROM (SELECT 'stars-rename:v1:' || lower(hex(randomblob(16))) AS k)",
            params![account, payload],
        )
        .map_err(|e| format!("保存仓库改名记录失败：{e}"))?;
    if written != 1 {
        return Err("未保存仓库改名记录，已取消同步。".into());
    }
    Ok(())
}

pub(super) fn load(
    conn: &Connection,
    account: &str,
    names: &mut HashSet<String>,
) -> Result<(), String> {
    let mut stmt = conn
        .prepare(
            "SELECT payload_json FROM jobs WHERE account_id=?1 AND type='sync_stars'
         AND status='succeeded' AND idempotency_key GLOB 'stars-rename:v1:*'",
        )
        .map_err(|e| format!("读取仓库改名记录失败：{e}"))?;
    let rows = stmt
        .query_map([account], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    for row in rows {
        let changes: Changes = serde_json::from_str(&row.map_err(|e| e.to_string())?)
            .map_err(|_| "仓库改名记录损坏，无法安全匹配旧备份。".to_string())?;
        names.extend(
            changes
                .released
                .into_values()
                .map(|n| n.to_ascii_lowercase()),
        );
    }
    Ok(())
}
