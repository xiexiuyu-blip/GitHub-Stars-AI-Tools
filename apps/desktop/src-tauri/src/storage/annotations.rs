//! 标签、人工注解与 AI 标签分配。写入及其回读共享同一个事务。
use super::*;
use rusqlite::Transaction;

const MISSING_TAG: &str = "标签不存在或账号不匹配";
const MISSING_ANNOTATION: &str = "仓库注解不存在或账号不匹配";

fn tag_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<TagItem> {
    Ok(TagItem {
        id: row.get(0)?,
        account_id: row.get(1)?,
        name: row.get(2)?,
        color: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

pub(super) fn list_tags(db: &Connection, account_id: &str) -> Result<Vec<TagItem>, String> {
    query_rows(
        db,
        "SELECT id, account_id, name, color, created_at, updated_at FROM tags
         WHERE account_id = ?1 ORDER BY name COLLATE NOCASE ASC",
        [account_id],
        "SQLite 标签列表读取失败",
        tag_item,
    )
}

pub(super) fn upsert_tag(
    tx: &Transaction<'_>,
    account_id: &str,
    name: &str,
    color: Option<&str>,
) -> Result<TagItem, String> {
    let id = local_id::LocalId::Tag.next(tx)?;
    tx.execute(
        "INSERT INTO tags (id, account_id, name, color, updated_at)
         VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
         ON CONFLICT(account_id, name) DO UPDATE SET
           color = COALESCE(excluded.color, tags.color), updated_at = excluded.updated_at",
        params![id, account_id, name, color],
    )
    .at("保存标签")?;
    // 同名时沿用存量 ID；按唯一键回读才能得到真正写入的行。
    tx.query_row(
        "SELECT id, account_id, name, color, created_at, updated_at FROM tags
         WHERE account_id = ?1 AND name = ?2",
        params![account_id, name],
        tag_item,
    )
    .optional()
    .at("回读保存后的标签")?
    .ok_or_else(|| MISSING_TAG.to_owned())
}

pub(super) fn list_repository_tags(
    db: &Connection,
    repository_id: &str,
    account_id: &str,
) -> Result<Vec<TagItem>, String> {
    query_rows(
        db,
        "SELECT t.id, t.account_id, t.name, t.color, t.created_at, t.updated_at
         FROM tags t
         JOIN repo_tags rt ON rt.tag_id = t.id
         JOIN repositories r ON r.id = rt.repo_id AND r.account_id = t.account_id
         WHERE r.id = ?1 AND r.account_id = ?2 ORDER BY t.name COLLATE NOCASE ASC",
        params![repository_id, account_id],
        "SQLite 仓库标签读取失败",
        tag_item,
    )
}

fn ensure_annotation_owner(
    db: &Connection,
    repository_id: &str,
    account_id: &str,
) -> Result<(), String> {
    super::detail::ensure_owner(db, repository_id, account_id).map_err(|error| {
        if error == "仓库不存在或账号不匹配" {
            MISSING_ANNOTATION.to_owned()
        } else {
            error
        }
    })
}

fn ensure_repository_annotation(
    tx: &Transaction<'_>,
    repository_id: &str,
    account_id: &str,
) -> Result<(), String> {
    tx.execute(
        "INSERT OR IGNORE INTO annotations (repo_id, account_id)
         SELECT id, account_id FROM repositories WHERE id = ?1 AND account_id = ?2",
        params![repository_id, account_id],
    )
    .at("补全默认仓库注解")?;
    Ok(())
}

fn ensure_and_read_annotation(
    tx: &Transaction<'_>,
    repository_id: &str,
    account_id: &str,
) -> Result<RepositoryAnnotationView, String> {
    ensure_repository_annotation(tx, repository_id, account_id)?;
    let row = tx
        .query_row(
            "SELECT repo_id, account_id, note_md, read_status, updated_at FROM annotations
         WHERE repo_id = ?1 AND account_id = ?2",
            params![repository_id, account_id],
            |r| {
                Ok(AnnotationRow {
                    repository_id: r.get(0)?,
                    account_id: r.get(1)?,
                    note_markdown: r.get(2)?,
                    reading_status: r.get(3)?,
                    updated_at: r.get(4)?,
                })
            },
        )
        .optional()
        .at("读取仓库注解")?
        .ok_or_else(|| MISSING_ANNOTATION.to_owned())?;
    Ok(RepositoryAnnotationView {
        repository_id: row.repository_id,
        account_id: row.account_id,
        note_markdown: row.note_markdown,
        reading_status: row.reading_status,
        tags: list_repository_tags(tx, repository_id, account_id)?,
        updated_at: row.updated_at,
    })
}

fn list_repository_ids_by_full_name(
    db: &Connection,
    account_id: &str,
) -> Result<HashMap<String, String>, String> {
    let rows = query_rows(
        db,
        "SELECT full_name, id FROM repositories WHERE account_id = ?1 AND sync_status = 'active'",
        [account_id],
        "读取仓库名称索引",
        |r| {
            Ok((
                normalize_repository_full_name_lookup_key(&r.get::<_, String>(0)?),
                r.get(1)?,
            ))
        },
    )?;
    Ok(rows.into_iter().collect())
}

impl AppStorage {
    pub fn list_tags(&self, account_id: &str) -> Result<Vec<TagItem>, String> {
        self.read(|db| list_tags(db, account_id))
    }

    pub fn create_tag(
        &self,
        account_id: &str,
        name: &str,
        color: Option<&str>,
    ) -> Result<TagItem, String> {
        let name = normalize_required_text(name, "标签名称不能为空")?;
        self.write(|tx| upsert_tag(tx, account_id, &name, color))
    }

    pub fn update_tag(
        &self,
        account_id: &str,
        tag_id: &str,
        name: &str,
        color: Option<&str>,
    ) -> Result<TagItem, String> {
        let name = normalize_required_text(name, "标签名称不能为空")?;
        self.write(|tx| with_private_tag_edit(tx,account_id,None,Some(tag_id),|| {
            tx.execute(
                "UPDATE tags SET name = ?3, color = ?4, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
                 WHERE id = ?1 AND account_id = ?2",
                params![tag_id, account_id, name, color],
            ).at("更新标签")?;
            tx.query_row(
                "SELECT id, account_id, name, color, created_at, updated_at FROM tags
                 WHERE id = ?1 AND account_id = ?2",
                params![tag_id, account_id],
                tag_item,
            ).optional().at("回读更新后的标签")?.ok_or_else(|| MISSING_TAG.to_owned())
        }))
    }

    pub fn delete_tag(&self, account_id: &str, tag_id: &str) -> Result<(), String> {
        self.write(|tx| {
            with_private_tag_edit(tx, account_id, None, Some(tag_id), || {
                tx.execute(
                    "DELETE FROM tags WHERE id = ?1 AND account_id = ?2",
                    params![tag_id, account_id],
                )
                .at("删除标签")?;
                Ok(())
            })
        })
    }

    pub fn get_repository_annotation(
        &self,
        repository_id: &str,
        account_id: &str,
    ) -> Result<RepositoryAnnotationView, String> {
        // 旧接口首次读取会创建默认行，不能改成只读事务。
        self.write(|tx| {
            ensure_annotation_owner(tx, repository_id, account_id)?;
            ensure_and_read_annotation(tx, repository_id, account_id)
        })
    }

    pub fn save_repository_annotation(
        &self,
        repository_id: &str,
        account_id: &str,
        note_markdown: &str,
        reading_status: &str,
    ) -> Result<RepositoryAnnotationView, String> {
        let status = normalize_reading_status(reading_status)?;
        self.write(|tx| {
            ensure_annotation_owner(tx, repository_id, account_id)?;
            tx.execute(
                "INSERT INTO annotations (repo_id, account_id, note_md, read_status, updated_at)
                 VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
                 ON CONFLICT(repo_id) DO UPDATE SET note_md = excluded.note_md,
                   read_status = excluded.read_status, updated_at = excluded.updated_at",
                params![repository_id, account_id, note_markdown, status],
            )
            .at("保存仓库注解")?;
            ensure_and_read_annotation(tx, repository_id, account_id)
        })
    }

    pub fn set_repository_tags(
        &self,
        repository_id: &str,
        account_id: &str,
        tag_ids: &[String],
    ) -> Result<RepositoryAnnotationView, String> {
        self.write(|tx| {
            with_private_tag_edit(tx, account_id, Some(repository_id), None, || {
                ensure_annotation_owner(tx, repository_id, account_id)?;
                tx.execute("DELETE FROM repo_tags WHERE repo_id = ?1", [repository_id])
                    .at("清除仓库原标签")?;
                let mut link = tx
                    .prepare(
                        "INSERT OR IGNORE INTO repo_tags (repo_id, tag_id)
                 SELECT ?1, id FROM tags WHERE account_id = ?2 AND id = ?3",
                    )
                    .at("准备设置仓库标签")?;
                for tag_id in tag_ids {
                    link.execute(params![repository_id, account_id, tag_id])
                        .at("关联仓库标签")?;
                }
                ensure_and_read_annotation(tx, repository_id, account_id)
            })
        })
    }

    pub fn apply_ai_tag_assignments(
        &self,
        account_id: &str,
        assignments: &[AiTagAssignment],
    ) -> Result<ApplyAiTagAssignmentsSummary, String> {
        self.write(|tx| {
            let by_name = list_repository_ids_by_full_name(tx, account_id)?;
            let mut seen_tags = HashSet::new();
            let mut linked_count = 0;
            let mut skipped_repository_count = 0;
            let mut link = tx
                .prepare("INSERT OR IGNORE INTO repo_tags (repo_id, tag_id) VALUES (?1, ?2)")
                .at("准备关联 AI 标签")?;

            for assignment in assignments {
                let name = normalize_required_text(&assignment.tag_name, "标签名称不能为空")?;
                let key = name.to_lowercase();
                if seen_tags.contains(&key) {
                    continue;
                }
                let mut matched = Vec::new();
                let mut seen_ids = HashSet::new();
                for full_name in &assignment.repository_full_names {
                    let Some(id) =
                        by_name.get(&normalize_repository_full_name_lookup_key(full_name))
                    else {
                        skipped_repository_count += 1;
                        continue;
                    };
                    if seen_ids.insert(id) {
                        matched.push(id);
                    }
                }
                if matched.is_empty() {
                    continue;
                }
                seen_tags.insert(key);
                let tag = upsert_tag(tx, account_id, &name, assignment.color.as_deref())?;
                for id in matched {
                    ensure_repository_annotation(tx, id, account_id)?;
                    with_private_tag_edit(tx, account_id, Some(id), None, || {
                        link.execute(params![id, tag.id]).at("关联 AI 标签")
                    })?;
                    // 计数是批次中不同的关联，不是 SQLite 新插入的行数。
                    linked_count += 1;
                }
            }
            Ok(ApplyAiTagAssignmentsSummary {
                tag_count: seen_tags.len(),
                linked_count,
                skipped_repository_count,
                failed_batch_count: 0,
                failures: Vec::new(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_scratch::Scratch;

    fn fixture() -> (Scratch, AppStorage) {
        let scratch = Scratch::database();
        let storage = AppStorage::for_test(scratch.to_path_buf());
        storage.migrate().unwrap();
        storage.write(|tx| tx.execute_batch(
            "INSERT INTO github_accounts (id, login, token_ref) VALUES ('a','alice','test'), ('b','bob','test');
             INSERT INTO repositories (id, account_id, owner, name, full_name, html_url, starred_at)
             VALUES ('a:1','a','owner','repo','owner/repo','https://example.invalid/repo','2026-01-01');
             INSERT INTO tags (id, account_id, name) VALUES ('old','a','旧'), ('new','a','新'), ('foreign','b','外部');
             INSERT INTO repo_tags (repo_id, tag_id) VALUES ('a:1','old');
             DELETE FROM annotations WHERE repo_id = 'a:1';"
        ).at("准备标签夹具")).unwrap();
        (scratch, storage)
    }

    #[test]
    fn failed_annotation_readback_restores_old_links_and_allows_retry() {
        let (_scratch, storage) = fixture();
        storage.write(|tx| tx.execute_batch(
            "CREATE TRIGGER omit_annotation BEFORE INSERT ON annotations BEGIN SELECT RAISE(IGNORE); END;"
        ).at("设置注解回读故障")).unwrap();

        assert_eq!(
            storage
                .set_repository_tags("a:1", "a", &["new".into()])
                .err()
                .as_deref(),
            Some("仓库注解不存在或账号不匹配")
        );
        storage
            .write(|tx| {
                tx.execute_batch("DROP TRIGGER omit_annotation")
                    .at("撤销测试故障")
            })
            .unwrap();

        let old = storage.get_repository_annotation("a:1", "a").unwrap();
        assert_eq!(old.reading_status, "unread");
        assert_eq!(old.tags.len(), 1);
        assert_eq!(old.tags[0].id, "old");
        let stored: bool = storage
            .read(|db| {
                db.query_row(
            "SELECT EXISTS(SELECT 1 FROM annotations WHERE repo_id = 'a:1' AND account_id = 'a')",
            [], |r| r.get(0)
        ).at("检查默认注解落库")
            })
            .unwrap();
        assert!(stored);
        assert_eq!(
            storage
                .set_repository_tags("a:1", "b", &[])
                .err()
                .as_deref(),
            Some("仓库注解不存在或账号不匹配")
        );
        let retried = storage
            .set_repository_tags("a:1", "a", &["new".into(), "foreign".into(), "new".into()])
            .unwrap();
        assert_eq!(retried.tags.len(), 1);
        assert_eq!(retried.tags[0].id, "new");
    }

    #[test]
    fn failed_ai_tag_batch_leaves_no_new_tag_or_annotation() {
        let (_scratch, storage) = fixture();
        storage
            .write(|tx| {
                tx.execute_batch(
                    "CREATE TRIGGER reject_link BEFORE INSERT ON repo_tags
             WHEN (SELECT name FROM tags WHERE id = NEW.tag_id) = '第二组'
             BEGIN SELECT RAISE(ABORT, '模拟关联失败'); END;",
                )
                .at("设置批次中途故障")
            })
            .unwrap();
        let assignments = ["第一组", "第二组"].map(|name| AiTagAssignment {
            tag_name: name.to_owned(),
            color: None,
            repository_full_names: vec![
                "owner/repo".into(),
                "owner/repo".into(),
                "missing/repo".into(),
            ],
        });
        let error = storage
            .apply_ai_tag_assignments("a", &assignments)
            .err()
            .unwrap();
        assert!(error.contains("模拟关联失败"), "{error}");
        let counts: (u32, u32, u32) = storage.read(|db| db.query_row(
            "SELECT (SELECT count(*) FROM tags), (SELECT count(*) FROM annotations), (SELECT count(*) FROM repo_tags)",
            [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        ).at("检查批次回滚")).unwrap();
        assert_eq!(counts, (3, 0, 1));

        storage
            .write(|tx| {
                tx.execute_batch("DROP TRIGGER reject_link")
                    .at("撤销测试故障")
            })
            .unwrap();
        for _ in 0..2 {
            let summary = storage.apply_ai_tag_assignments("a", &assignments).unwrap();
            assert_eq!(
                (
                    summary.tag_count,
                    summary.linked_count,
                    summary.skipped_repository_count
                ),
                (2, 2, 2)
            );
        }
        assert_eq!(
            storage
                .get_repository_annotation("a:1", "a")
                .unwrap()
                .tags
                .len(),
            3
        );
    }
}
