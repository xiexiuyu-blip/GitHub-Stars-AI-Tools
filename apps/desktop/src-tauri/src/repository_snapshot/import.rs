//! Gist v1 仓库和注解共享写入事务。先确定全部本地目标，再写入。已有仓库只恢复私人标注。
use super::restore::{self, Targets};
use crate::storage::{
    normalize_reading_status, normalize_repository_full_name_lookup_key, normalize_required_text,
    AnnotationImportSummary, AnnotationSnapshot, AnnotationSnapshotTag,
    RepositoryLibraryImportSummary, RepositoryLibrarySnapshot, RepositoryLibrarySnapshotRepository,
};
use rusqlite::{params, Transaction, TransactionBehavior};
use std::collections::{BTreeMap, HashMap, HashSet};

fn transaction<T>(
    storage: &crate::storage::AppStorage,
    account: &str,
    apply: impl FnOnce(&Transaction<'_>, &Targets) -> Result<T, String>,
) -> Result<T, String> {
    let _active = storage.generation().enter()?;
    let mut conn = crate::v2_ops::open_db(storage.database_path())?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    storage.check_session_in(&tx, Some(account))?;
    let targets = Targets::load(&tx, account)?;
    let result = apply(&tx, &targets)?;
    tx.commit().map_err(|e| format!("提交备份失败：{e}"))?;
    Ok(result)
}

pub(crate) fn library(
    storage: &crate::storage::AppStorage,
    account: &str,
    snapshot: &RepositoryLibrarySnapshot,
) -> Result<RepositoryLibraryImportSummary, String> {
    if snapshot.schema_version != 1 {
        return Err("不支持的仓库快照版本".into());
    }
    transaction(storage, account, |tx, targets| {
        let mut ids = HashMap::new();
        let mut names = HashSet::new();
        let mut plan = Vec::new();
        let mut released = BTreeMap::new();
        let mut unnumbered = HashSet::new();
        for row in &snapshot.repositories {
            let full = restore::repository_name(row, &snapshot.account_id, account)?;
            let key = full.display.to_ascii_lowercase();
            if row.github_repository_id.is_none() {
                unnumbered.insert(key.clone());
            }
            let (id, exists) =
                targets.library(account, &key, row.github_repository_id.as_deref())?;
            if let Some(old) = ids.insert(id.clone(), row) {
                if row == old {
                    continue;
                }
                return Err("同一仓库在备份里有不同的记录，已取消导入。".into());
            }
            if !names.insert(key) {
                return Err("备份中同名项目对应不同仓库，已取消导入。".into());
            }
            if let Some(old_name) = &full.released_key {
                released.insert(id.clone(), old_name.clone());
            }
            plan.push((id, full, exists, row));
        }
        // 先看完整份快照，避免同批中缺少 ID 的旧名随行顺序落到新仓。
        if released.values().any(|key| unnumbered.contains(key)) {
            return Err("备份中已转手的仓库名缺少明确 ID，未导入。".into());
        }
        tags(tx, account, &snapshot.tags)?;
        let mut created = 0;
        for (id, full, exists, row) in &plan {
            if !exists {
                insert_repository(tx, account, id, full, row)?;
                created += 1;
            } else {
                // 仅为新建的占位行登记历史，重复导入不新增记录。
                released.remove(id);
            }
            annotate(
                tx,
                account,
                id,
                &row.note_markdown,
                &row.read_status,
                &row.tag_names,
            )?;
        }
        super::changes::record(tx, account, released)?;
        Ok(RepositoryLibraryImportSummary {
            tag_count: snapshot.tags.len(),
            repository_count: plan.len(),
            created_repository_count: created,
            updated_repository_count: plan.len() - created,
        })
    })
}

pub(crate) fn annotations(
    storage: &crate::storage::AppStorage,
    account: &str,
    snapshot: &AnnotationSnapshot,
) -> Result<AnnotationImportSummary, String> {
    if snapshot.schema_version != 1 {
        return Err("不支持的注解快照版本".into());
    }
    transaction(storage, account, |tx, targets| {
        let mut plan = HashMap::new();
        let mut skipped = 0;
        for row in &snapshot.repositories {
            let name = normalize_repository_full_name_lookup_key(&row.full_name);
            let Some(id) =
                targets.annotation(account, &snapshot.account_id, &row.repository_id, &name)
            else {
                skipped += 1;
                continue;
            };
            if plan.insert(id, row).is_some_and(|old| old != row) {
                return Err("同一仓库在备份里有不同的注解，已取消导入。".into());
            }
        }
        // 单纯导入标签仍可用。所有仓库都因身份不符被跳过时，不改变本机标签。
        let restore_tags = skipped == 0 || !plan.is_empty();
        if restore_tags {
            tags(tx, account, &snapshot.tags)?;
        }
        for (id, row) in &plan {
            annotate(
                tx,
                account,
                id,
                &row.note_markdown,
                &row.read_status,
                &row.tag_names,
            )?;
        }
        Ok(AnnotationImportSummary {
            tag_count: if restore_tags { snapshot.tags.len() } else { 0 },
            repository_count: plan.len(),
            skipped_repository_count: skipped,
        })
    })
}

fn write(tx: &Transaction<'_>, sql: &str, params: impl rusqlite::Params) -> Result<(), String> {
    let count = tx
        .execute(sql, params)
        .map_err(|e| format!("恢复备份失败：{e}"))?;
    if count != 1 {
        return Err("备份记录未完整写入，已取消导入。".into());
    }
    Ok(())
}

fn insert_repository(
    tx: &Transaction<'_>,
    account: &str,
    id: &str,
    full: &restore::RepositoryName,
    row: &RepositoryLibrarySnapshotRepository,
) -> Result<(), String> {
    let topics = serde_json::to_string(&row.topics).map_err(|e| e.to_string())?;
    write(
        tx,
        "INSERT INTO repositories(id,account_id,owner,name,full_name,description,language,
         topics_json,html_url,stars_count,forks_count,starred_at,pushed_at,sync_status,github_starred,retained_locally)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,
         COALESCE(NULLIF(?12,''),strftime('%Y-%m-%dT%H:%M:%fZ','now')),?13,'active',0,1)",
        params![
            id,
            account,
            full.owner,
            full.name,
            full.display,
            row.description,
            row.language,
            topics,
            row.html_url,
            i64::try_from(row.stars_count).map_err(|_| "收藏数超出范围")?,
            i64::try_from(row.forks_count).map_err(|_| "派生数超出范围")?,
            row.starred_at.trim(),
            row.pushed_at
        ],
    )
}

fn tags(tx: &Transaction<'_>, account: &str, tags: &[AnnotationSnapshotTag]) -> Result<(), String> {
    for tag in tags {
        let name = normalize_required_text(&tag.name, "标签名称不能为空")?;
        write(
            tx,
            "INSERT INTO tags(id,account_id,name,color)
            VALUES('tag_'||lower(hex(randomblob(16))),?1,?2,?3)
            ON CONFLICT(account_id,name) DO UPDATE SET color=excluded.color,
            updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')",
            params![account, name, tag.color],
        )?;
    }
    Ok(())
}

fn annotate(
    tx: &Transaction<'_>,
    account: &str,
    id: &str,
    note: &str,
    status: &str,
    names: &[String],
) -> Result<(), String> {
    let status = normalize_reading_status(status)?;
    write(tx,"INSERT INTO annotations(repo_id,account_id,note_md,read_status)
        VALUES(?1,?2,?3,?4)
        ON CONFLICT(repo_id) DO UPDATE SET note_md=excluded.note_md,read_status=excluded.read_status,
        updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE annotations.account_id=excluded.account_id",
        params![id,account,note,status])?;
    crate::storage::with_private_tag_edit(tx, account, Some(id), None, || {
        tx.execute("DELETE FROM repo_tags WHERE repo_id=?1", [id])
            .map_err(|e| e.to_string())?;
        let mut seen = HashSet::new();
        for name in names {
            let name = normalize_required_text(name, "标签名称不能为空")?;
            if seen.insert(name.clone()) {
                write(
                    tx,
                    "INSERT INTO repo_tags(repo_id,tag_id)
              SELECT ?1,id FROM tags WHERE account_id=?2 AND name=?3",
                    params![id, account, name],
                )?;
            }
        }
        Ok(())
    })
}
