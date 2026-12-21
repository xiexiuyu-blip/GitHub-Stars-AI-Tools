//! 导出中的标签、仓库和时间戳共享一次只读事务。导入只由既有快照模块写入。
use super::*;

fn snapshot_tags(db: &Connection, account_id: &str) -> Result<Vec<AnnotationSnapshotTag>, String> {
    Ok(super::annotations::list_tags(db, account_id)?
        .into_iter()
        .map(|tag| AnnotationSnapshotTag {
            name: tag.name,
            color: tag.color,
        })
        .collect())
}

fn active_tag_names(
    db: &Connection,
    account_id: &str,
) -> Result<HashMap<String, Vec<String>>, String> {
    let rows = query_rows(
        db,
        "SELECT rt.repo_id, t.name FROM repositories r
         JOIN repo_tags rt ON rt.repo_id = r.id
         JOIN tags t ON t.id = rt.tag_id AND t.account_id = r.account_id
         WHERE r.account_id = ?1 AND r.sync_status = 'active'
         ORDER BY rt.repo_id, rt.tag_id",
        [account_id],
        "读取活跃仓库的快照标签",
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    )?;
    let mut by_repo = HashMap::new();
    for (repo_id, name) in rows {
        by_repo.entry(repo_id).or_insert_with(Vec::new).push(name);
    }
    Ok(by_repo)
}

pub(super) fn current_database_timestamp(db: &Connection) -> Result<String, String> {
    db.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| {
        r.get::<_, Option<String>>(0)
    })
    .at("SQLite 当前时间读取失败")?
    .filter(|timestamp| !timestamp.is_empty())
    .ok_or_else(|| "SQLite 当前时间读取失败".to_owned())
}

fn export_annotations(db: &Connection, account_id: &str) -> Result<AnnotationSnapshot, String> {
    let tags = snapshot_tags(db, account_id)?;
    let mut tag_names = active_tag_names(db, account_id)?;
    let repositories = query_rows(
        db,
        "SELECT r.id, r.full_name, a.note_md, a.read_status
         FROM annotations a JOIN repositories r ON r.id = a.repo_id AND r.account_id = a.account_id
         WHERE a.account_id = ?1 AND r.sync_status = 'active'
           AND (a.note_md != '' OR a.read_status != 'unread' OR EXISTS (
             SELECT 1 FROM repo_tags rt JOIN tags t ON t.id = rt.tag_id
             WHERE rt.repo_id = r.id AND t.account_id = r.account_id
           ))
         ORDER BY r.full_name COLLATE NOCASE ASC, r.id ASC",
        [account_id],
        "读取注解快照",
        |r| {
            let repository_id: String = r.get(0)?;
            Ok(AnnotationSnapshotRepository {
                tag_names: tag_names.remove(&repository_id).unwrap_or_default(),
                repository_id,
                full_name: r.get(1)?,
                note_markdown: r.get(2)?,
                read_status: r.get(3)?,
            })
        },
    )?;
    Ok(AnnotationSnapshot {
        schema_version: 1,
        exported_at: current_database_timestamp(db)?,
        account_id: account_id.to_owned(),
        tags,
        repositories,
    })
}

fn export_library(db: &Connection, account_id: &str) -> Result<RepositoryLibrarySnapshot, String> {
    let tags = snapshot_tags(db, account_id)?;
    let mut tag_names = active_tag_names(db, account_id)?;
    let rows = query_rows(
        db,
        "SELECT r.id, r.full_name, r.owner, r.name, r.description, r.language, r.topics_json,
                r.html_url, r.stars_count, r.forks_count, r.starred_at, r.pushed_at,
                COALESCE(a.note_md, ''), COALESCE(a.read_status, 'unread')
         FROM repositories r LEFT JOIN annotations a ON a.repo_id = r.id AND a.account_id = r.account_id
         WHERE r.account_id = ?1 AND r.sync_status = 'active'
         ORDER BY r.starred_at DESC, r.full_name COLLATE NOCASE ASC, r.id ASC",
        [account_id],
        "读取仓库资料库快照",
        |r| {
            let id: String = r.get(0)?;
            let topics_json: String = r.get(6)?;
            Ok((RepositoryLibrarySnapshotRepository {
                github_repository_id: crate::repository_snapshot::github_id(account_id, &id).map(str::to_owned),
                full_name: r.get(1)?,
                owner: r.get(2)?,
                name: r.get(3)?,
                description: r.get(4)?,
                language: r.get(5)?,
                topics: Vec::new(),
                html_url: r.get(7)?,
                stars_count: r.get(8)?,
                forks_count: r.get(9)?,
                starred_at: r.get(10)?,
                pushed_at: r.get(11)?,
                note_markdown: r.get(12)?,
                read_status: r.get(13)?,
                tag_names: tag_names.remove(&id).unwrap_or_default(),
            }, topics_json))
        },
    )?;
    let repositories = rows
        .into_iter()
        .map(|(mut repo, topics_json)| {
            repo.topics = parse_json_string_array(&topics_json, "SQLite 仓库 Topics 快照解析失败")?;
            Ok(repo)
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(RepositoryLibrarySnapshot {
        schema_version: 1,
        exported_at: current_database_timestamp(db)?,
        account_id: account_id.to_owned(),
        tags,
        repositories,
    })
}

impl AppStorage {
    pub fn export_annotation_snapshot(
        &self,
        account_id: &str,
    ) -> Result<AnnotationSnapshot, String> {
        self.read(|db| export_annotations(db, account_id))
    }

    pub fn import_annotation_snapshot(
        &self,
        account_id: &str,
        snapshot: &AnnotationSnapshot,
    ) -> Result<AnnotationImportSummary, String> {
        crate::repository_snapshot::import::annotations(self.database_path(), account_id, snapshot)
    }

    pub fn export_repository_library_snapshot(
        &self,
        account_id: &str,
    ) -> Result<RepositoryLibrarySnapshot, String> {
        self.read(|db| export_library(db, account_id))
    }

    pub fn import_repository_library_snapshot(
        &self,
        account_id: &str,
        snapshot: &RepositoryLibrarySnapshot,
    ) -> Result<RepositoryLibraryImportSummary, String> {
        crate::repository_snapshot::import::library(self.database_path(), account_id, snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_exports_use_the_pinned_snapshot_after_a_concurrent_rename() {
        let scratch = crate::test_scratch::Scratch::database();
        let storage = AppStorage::for_test(scratch.to_path_buf());
        storage.migrate().unwrap();
        let writer = Connection::open(&scratch).unwrap();
        writer.execute_batch(
            "PRAGMA journal_mode = WAL;
             INSERT INTO github_accounts (id, login, token_ref) VALUES ('a','alice','test');
             INSERT INTO repositories (id, account_id, owner, name, full_name, html_url, starred_at)
             VALUES ('a:9','a','Owner','Repo','Owner/Repo','https://example.invalid/repo','2026-01-01'),
                    ('a:1','a','owner','repo','owner/repo','https://example.invalid/repo','2026-01-01');
             INSERT INTO tags (id, account_id, name) VALUES ('tag','a','旧名');
             INSERT INTO annotations (repo_id, account_id, note_md) VALUES ('a:9','a','排序对照'), ('a:1','a','');
             INSERT INTO repo_tags (repo_id, tag_id) VALUES ('a:1','tag');"
        ).unwrap();

        storage
            .read(|db| {
                assert_eq!(snapshot_tags(db, "a")?[0].name, "旧名");
                writer
                    .execute("UPDATE tags SET name = ?1 WHERE id = ?2", ["新名", "tag"])
                    .at("并行重命名标签")?;
                let annotations = export_annotations(db, "a")?;
                let library = export_library(db, "a")?;
                assert_eq!(
                    annotations
                        .repositories
                        .iter()
                        .map(|r| r.repository_id.as_str())
                        .collect::<Vec<_>>(),
                    ["a:1", "a:9"]
                );
                assert_eq!(
                    library
                        .repositories
                        .iter()
                        .map(|r| r.full_name.as_str())
                        .collect::<Vec<_>>(),
                    ["owner/repo", "Owner/Repo"]
                );
                assert_eq!(annotations.tags[0].name, "旧名");
                assert_eq!(annotations.repositories[0].tag_names, ["旧名"]);
                assert_eq!(library.tags[0].name, "旧名");
                assert_eq!(library.repositories[0].tag_names, ["旧名"]);
                Ok(())
            })
            .unwrap();

        assert_eq!(
            storage
                .export_annotation_snapshot("a")
                .unwrap()
                .repositories[0]
                .tag_names,
            ["新名"]
        );
        assert_eq!(
            storage
                .export_repository_library_snapshot("a")
                .unwrap()
                .tags[0]
                .name,
            "新名"
        );
    }
}
