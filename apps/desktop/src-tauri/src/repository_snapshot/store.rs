//! 040 的 (account_id, full_name) 仍唯一。先释放发生冲突的名称，不改本地主键。
use super::{compute_removed_repository_ids, Receipt, Snapshot};
use rusqlite::{params, Transaction, TransactionBehavior};
use std::collections::HashMap;

pub(super) fn commit(
    storage: &crate::storage::AppStorage,
    account: &str,
    snapshot: &Snapshot<'_>,
) -> Result<Receipt, String> {
    let _active = storage.generation().enter()?;
    let mut connection = crate::v2_ops::open_db(storage.database_path())?;
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| format!("无法开始收藏同步：{e}"))?;
    storage.check_session_in(&tx, Some(account))?;
    let previous = read_states(&tx, account).map_err(|e| format!("读取旧收藏失败：{e}"))?;
    let incoming = snapshot.rows.keys().copied().collect();
    let absent = compute_removed_repository_ids(&previous.status, &incoming);
    let mut removed = Vec::new();
    for id in &absent {
        if tx.execute("UPDATE repositories SET github_starred=0 WHERE id=?1 AND account_id=?2 AND retained_locally=1",params![id,account]).map_err(|e|e.to_string())?==0 {
            removed.push(id.clone());
        }
    }
    let created_ids = snapshot
        .rows
        .keys()
        .filter(|id| !previous.status.contains_key(**id))
        .map(|id| (*id).to_owned())
        .collect::<Vec<_>>();

    write_snapshot(&tx, account, snapshot, &previous)?;
    mark_removed(&tx, account, &removed).map_err(|e| format!("更新已取消收藏失败：{e}"))?;

    // 不拿输入量冒充提交量。触发器跳过写入或本地账号不匹配时也整批回滚。
    let stored = read_states(&tx, account).map_err(|e| format!("核对收藏失败：{e}"))?;
    let active_count = stored.status.values().filter(|s| *s == "active").count();
    let missing_annotation: bool = tx
        .query_row(
            "SELECT EXISTS(
            SELECT 1 FROM repositories r LEFT JOIN annotations a
              ON a.repo_id=r.id AND a.account_id=r.account_id
            WHERE r.account_id=?1 AND r.sync_status='active' AND a.repo_id IS NULL)",
            [account],
            |row| row.get(0),
        )
        .map_err(|e| format!("核对收藏注释失败：{e}"))?;
    if missing_annotation
        || active_count != snapshot.rows.len() + absent.len() - removed.len()
        || stored.status.len() != previous.status.len() + created_ids.len()
        || removed
            .iter()
            .any(|id| stored.status.get(id).map(String::as_str) != Some("removed"))
        || snapshot.rows.iter().any(|(id, row)| {
            stored.status.get(*id).map(String::as_str) != Some("active")
                || stored.names.get(*id) != Some(&row.full_name)
        })
    {
        return Err("写入的仓库与本次收藏不一致，已取消本次更新。".into());
    }

    crate::durable_followups::store::record(&tx, account, &created_ids, &removed, active_count)?;
    let receipt = Receipt {
        updated_count: snapshot.rows.len() - created_ids.len(),
        created_ids,
        removed_count: removed.len(),
        active_count,
    };
    tx.commit().map_err(|e| format!("提交收藏失败：{e}"))?;
    Ok(receipt)
}

#[derive(Default)]
struct States {
    status: HashMap<String, String>,
    names: HashMap<String, String>,
}

fn read_states(tx: &Transaction<'_>, account: &str) -> rusqlite::Result<States> {
    let mut stmt =
        tx.prepare("SELECT id, sync_status, full_name FROM repositories WHERE account_id=?1")?;
    let mut rows = stmt.query([account])?;
    let mut result = States::default();
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        result.status.insert(id.clone(), row.get(1)?);
        result.names.insert(id, row.get(2)?);
    }
    Ok(result)
}

/// v1 导出时原 owner 和 name 仍在，显示名只用来让出唯一位置。
pub(super) fn released_display_name(name: &str, id: &str) -> String {
    format!("{}（原仓库 {id}）", name.replace('/', "／"))
}

fn release_names(
    tx: &Transaction<'_>,
    account: &str,
    names: &HashMap<String, String>,
    snapshot: &Snapshot<'_>,
) -> rusqlite::Result<()> {
    let mut release = tx.prepare(
        "UPDATE repositories SET full_name=?3, html_url=?4,
        updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE account_id=?1 AND id=?2",
    )?;
    for (id, name) in names {
        let Some(next) = snapshot.names.get(&name.to_ascii_lowercase()) else {
            continue;
        };
        if *next == id {
            continue;
        }
        // 名称交换时两行都先让位，本批仍在的项目随后写回新名。保留 owner/name 和原 ID。
        // 旧名称已被接管，不能把旧说明的地址指向新项目。
        let old_name = released_display_name(name, id);
        // 未在本批返回的旧 ID 没有可信网页地址。同 ID 再次出现时由 write_rows 写入 GitHub 的 html_url。
        let url = "";
        release.execute(params![account, id, old_name, url])?;
    }
    Ok(())
}

fn write_rows(tx: &Transaction<'_>, snapshot: &Snapshot<'_>) -> rusqlite::Result<()> {
    let mut repo = tx.prepare(
        "INSERT INTO repositories (
            id,account_id,owner,name,full_name,description,language,topics_json,html_url,
            stars_count,forks_count,starred_at,pushed_at,license_spdx,license_name,archived,
            sync_status,updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,
                 'active',strftime('%Y-%m-%dT%H:%M:%fZ','now'))
         ON CONFLICT(id) DO UPDATE SET
            owner=excluded.owner, name=excluded.name, full_name=excluded.full_name,
            description=excluded.description, language=excluded.language, topics_json=excluded.topics_json,
            html_url=excluded.html_url, stars_count=excluded.stars_count, forks_count=excluded.forks_count,
            starred_at=excluded.starred_at, pushed_at=excluded.pushed_at,
            license_spdx=excluded.license_spdx, license_name=excluded.license_name,
            archived=COALESCE(excluded.archived,repositories.archived),
            sync_status='active', github_starred=1, updated_at=excluded.updated_at
         WHERE repositories.account_id=excluded.account_id")?;
    let mut annotation = tx.prepare(
        "INSERT INTO annotations(repo_id,account_id) VALUES (?1,?2)
        ON CONFLICT(repo_id) DO NOTHING",
    )?;
    for row in snapshot.rows.values() {
        let written = repo.execute(params![
            row.id,
            row.account_id,
            row.owner,
            row.name,
            row.full_name,
            row.description,
            row.language,
            row.topics_json,
            row.html_url,
            i64::try_from(row.stars_count)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
            i64::try_from(row.forks_count)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
            row.starred_at,
            row.pushed_at,
            row.license_spdx,
            row.license_name,
            row.archived
        ])?;
        if written != 1 {
            return Err(rusqlite::Error::StatementChangedRows(written));
        }
        annotation.execute(params![row.id, row.account_id])?;
    }
    Ok(())
}

fn mark_removed(tx: &Transaction<'_>, account: &str, removed: &[String]) -> rusqlite::Result<()> {
    let mut stmt = tx.prepare(
        "UPDATE repositories SET sync_status='removed',github_starred=0,
         updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE account_id=?1 AND id=?2 AND sync_status='active'",
    )?;
    for id in removed {
        let updated = stmt.execute([account, id])?;
        if updated != 1 {
            return Err(rusqlite::Error::StatementChangedRows(updated));
        }
    }
    Ok(())
}

fn write_snapshot(
    tx: &Transaction<'_>,
    account: &str,
    snapshot: &Snapshot<'_>,
    previous: &States,
) -> Result<(), String> {
    let released = super::changes::released_names(&previous.names, snapshot);
    super::sources::preserve(tx, account, &previous.names, &released)?;
    release_names(tx, account, &previous.names, snapshot)
        .map_err(|e| format!("保留旧仓库身份失败：{e}"))?;
    write_rows(tx, snapshot).map_err(|e| format!("写入收藏失败：{e}"))?;

    super::changes::record(tx, account, released)
}

/// 单仓没有缺席名单。只处理已确认获得该名称的仓库和因此让出旧名的行。
pub(crate) fn store_one(
    tx: &Transaction<'_>,
    row: &crate::github::StarredRepository,
    already_starred: bool,
) -> Result<(String, bool), String> {
    let account = &row.account_id;
    let previous = read_states(tx, account).map_err(|e| e.to_string())?;
    let created = !previous.status.contains_key(&row.id);
    let mut row = row.clone();
    if already_starred && !created {
        row.starred_at = tx
            .query_row(
                "SELECT starred_at FROM repositories WHERE id=?1 AND account_id=?2",
                params![row.id, account],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
    }
    let snapshot = Snapshot::validate(account, std::slice::from_ref(&row))?;
    write_snapshot(tx, account, &snapshot, &previous)?;
    for (id, name) in &previous.names {
        if id != &row.id && name.eq_ignore_ascii_case(&row.full_name) {
            tx.execute("UPDATE repositories SET github_starred=0,sync_status=CASE WHEN retained_locally=1 THEN 'active' ELSE 'removed' END WHERE id=?1 AND account_id=?2",params![id,account]).map_err(|e|e.to_string())?;
        }
    }
    if created {
        crate::durable_followups::store::record_new(
            tx,
            account,
            std::slice::from_ref(&row.id),
            &row.id,
        )?;
    }
    Ok((row.id, created))
}
