use super::connection::{query_rows, SqlStep};
use super::{snapshots, AppStorage, RepositoryAiDocumentInput, StoredRepository};
use crate::github::ReadmeDocument;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};

fn stored_repository(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredRepository> {
    Ok(StoredRepository {
        id: row.get(0)?,
        full_name: row.get(1)?,
    })
}

impl AppStorage {
    pub fn list_active_repositories(
        &self,
        account_id: Option<&str>,
    ) -> Result<Vec<StoredRepository>, String> {
        // 只有两种固定查询形状；有账号时保留索引可用的等值谓词。
        let sql = if account_id.is_some() {
            "SELECT id, full_name FROM repositories
             WHERE sync_status = 'active' AND account_id = ?1 ORDER BY starred_at DESC"
        } else {
            "SELECT id, full_name FROM repositories
             WHERE sync_status = 'active' ORDER BY starred_at DESC"
        };
        self.read(|db| {
            query_rows(
                db,
                sql,
                params_from_iter(account_id),
                "SQLite 活跃仓库列表解析失败",
                stored_repository,
            )
        })
    }

    /// 列出需要旧版 AI 文档的活跃仓库，已有新版说明的收藏不再参与。
    pub fn list_repositories_requiring_ai_document(
        &self,
        account_id: &str,
    ) -> Result<Vec<StoredRepository>, String> {
        self.read(|db| {
            query_rows(
                db,
                "SELECT r.id, r.full_name FROM repositories r
                 LEFT JOIN repo_readmes rr ON rr.repo_id = r.id
                 LEFT JOIN repo_ai_documents ai ON ai.repo_id = r.id
                 WHERE r.sync_status = 'active' AND r.account_id = ?1
                   AND (ai.card_json IS NULL OR ai.card_json = '')
                   AND (ai.repo_id IS NULL OR rr.repo_id IS NULL OR ai.source_hash != rr.content_hash)
                 ORDER BY r.starred_at DESC",
                [account_id],
                "SQLite AI 增量候选解析失败",
                stored_repository,
            )
        })
    }

    pub fn get_readme_hash(&self, repo_id: &str) -> Result<Option<String>, String> {
        self.read(|db| {
            read_hash(
                db,
                "SELECT content_hash FROM repo_readmes WHERE repo_id = ?1 LIMIT 1",
                repo_id,
                "读取 README 内容哈希",
            )
        })
    }

    pub fn get_ai_document_source_hash(&self, repo_id: &str) -> Result<Option<String>, String> {
        self.read(|db| {
            read_hash(
                db,
                "SELECT source_hash FROM repo_ai_documents WHERE repo_id = ?1 LIMIT 1",
                repo_id,
                "读取 AI 文档来源哈希",
            )
        })
    }

    /// 只根据非空 card_json 判断是否已有新版说明。
    pub fn has_card_document(&self, repo_id: &str) -> Result<bool, String> {
        self.read(|db| {
            db.query_row(
                "SELECT EXISTS (
                   SELECT 1 FROM repo_ai_documents WHERE repo_id = ?1
                     AND card_json IS NOT NULL AND card_json != ''
                 )",
                [repo_id],
                |row| row.get(0),
            )
            .at("检查仓库新版说明")
        })
    }

    pub fn save_readme(&self, readme: &ReadmeDocument) -> Result<(), String> {
        self.write(|tx| {
            tx.execute(
                "INSERT INTO repo_readmes (repo_id, raw_markdown, content_hash, source_path, fetched_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(repo_id) DO UPDATE SET
                   raw_markdown = excluded.raw_markdown, content_hash = excluded.content_hash,
                   source_path = excluded.source_path, fetched_at = excluded.fetched_at",
                params![
                    readme.repo_id,
                    readme.raw_markdown,
                    readme.content_hash,
                    readme.source_path,
                    readme.fetched_at
                ],
            )
            .at("保存仓库 README")?;
            Ok(())
        })
    }

    /// README 内容没变时，只把「最近检查时间」往前拨，避免每次同步都重抓。
    pub fn touch_readme_fetched(&self, repo_id: &str, fetched_at: &str) -> Result<(), String> {
        self.write(|tx| {
            tx.execute(
                "UPDATE repo_readmes SET fetched_at = ?1 WHERE repo_id = ?2",
                params![fetched_at, repo_id],
            )
            .at("README 检查时间更新失败")?;
            Ok(())
        })
    }

    /// 这个账号下还在收藏里的仓库，以及各自缓存 README 的抓取时间。没有缓存时抓取时间是空。
    pub fn list_readme_states(
        &self,
        account_id: &str,
    ) -> Result<Vec<crate::readme_follow::RepoReadmeState>, String> {
        self.read(|db| {
            query_rows(
                db,
                "SELECT r.id, r.full_name, r.pushed_at, rr.fetched_at
                 FROM repositories r LEFT JOIN repo_readmes rr ON rr.repo_id = r.id
                 WHERE r.sync_status = 'active' AND r.account_id = ?1 ORDER BY r.id",
                [account_id],
                "README 跟进列表读取失败",
                |row| {
                    Ok(crate::readme_follow::RepoReadmeState {
                        id: row.get(0)?,
                        full_name: row.get(1)?,
                        pushed_at: row.get(2)?,
                        readme_fetched_at: row.get(3)?,
                    })
                },
            )
        })
    }

    /// 只查这个账号仍在收藏、尚无 README 缓存的指定仓库，最近收藏的在前。
    pub fn list_repositories_without_readme(
        &self,
        account_id: &str,
        repo_ids: &[String],
    ) -> Result<Vec<(String, String)>, String> {
        let mut found = self.read(|db| {
            let mut found: Vec<(String, String, String)> = Vec::new();
            // 每块单独做 IN 匹配：块内重复 ID 只命中一次，跨块重复保留。
            for chunk in repo_ids.chunks(400) {
                let ids = serde_json::to_string(chunk)
                    .map_err(|error| format!("新收藏 README 列表读取失败：{error}"))?;
                found.extend(query_rows(
                    db,
                    "SELECT r.id, r.full_name, r.starred_at FROM repositories r
                     LEFT JOIN repo_readmes rr ON rr.repo_id = r.id
                     WHERE r.sync_status = 'active' AND r.account_id = ?1 AND rr.repo_id IS NULL
                       AND r.id IN (SELECT value FROM json_each(?2))",
                    params![account_id, ids],
                    "新收藏 README 列表读取失败",
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?);
            }
            Ok(found)
        })?;
        found.sort_by(|left, right| right.2.cmp(&left.2).then_with(|| left.0.cmp(&right.0)));
        Ok(found
            .into_iter()
            .map(|(id, full_name, _)| (id, full_name))
            .collect())
    }

    pub(crate) fn save_repository_ai_document(
        &self,
        document: RepositoryAiDocumentInput<'_>,
    ) -> Result<(), String> {
        let keywords_json = serde_json::to_string(document.keywords)
            .map_err(|error| format!("关键词序列化失败：{error}"))?;
        let suggested_tags_json = serde_json::to_string(document.suggested_tags)
            .map_err(|error| format!("建议标签序列化失败：{error}"))?;
        self.write(|tx| {
            let timestamp = snapshots::current_database_timestamp(tx)?;
            tx.execute(
                "INSERT INTO repo_ai_documents (repo_id, summary_zh, readme_zh, keywords_json,
                   suggested_tags_json, model, prompt_version, source_hash, input_tokens, output_tokens, generated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(repo_id) DO UPDATE SET
                   summary_zh = excluded.summary_zh, readme_zh = excluded.readme_zh,
                   keywords_json = excluded.keywords_json, suggested_tags_json = excluded.suggested_tags_json,
                   model = excluded.model, prompt_version = excluded.prompt_version, source_hash = excluded.source_hash,
                   input_tokens = excluded.input_tokens, output_tokens = excluded.output_tokens,
                   generated_at = excluded.generated_at
                 WHERE repo_ai_documents.card_json IS NULL OR repo_ai_documents.card_json = ''",
                params![
                    document.repository_id,
                    document.summary_zh,
                    document.readme_zh,
                    keywords_json,
                    suggested_tags_json,
                    document.model,
                    document.prompt_version,
                    document.source_hash,
                    sqlite_token_count(document.input_tokens),
                    sqlite_token_count(document.output_tokens),
                    timestamp
                ],
            )
            .at("保存仓库 AI 文档")?;
            Ok(())
        })
    }
}

fn read_hash(
    db: &Connection,
    sql: &'static str,
    repo_id: &str,
    step: &'static str,
) -> Result<Option<String>, String> {
    let hash = db
        .query_row(sql, [repo_id], |row| row.get::<_, Option<String>>(0))
        .optional()
        .at(step)?
        .flatten();
    Ok(hash.and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }))
}

// INTEGER 列会将超出 i64 范围的十进制数转为 REAL，与旧版直接写数字的规则一致。
fn sqlite_token_count(value: u64) -> rusqlite::types::Value {
    match i64::try_from(value) {
        Ok(integer) => integer.into(),
        Err(_) => value.to_string().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_lookup_trims_unicode_whitespace_and_treats_null_or_absent_as_empty() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE hashes (id TEXT PRIMARY KEY, hash TEXT);
             INSERT INTO hashes VALUES ('null', NULL), ('empty', '');",
        )
        .unwrap();
        for (id, value) in [("spaces", "\u{2003}\n"), ("text", " \th a\nsh\u{2003}")] {
            db.execute("INSERT INTO hashes VALUES (?1, ?2)", [id, value])
                .unwrap();
        }
        for (id, expected) in [
            ("absent", None),
            ("null", None),
            ("empty", None),
            ("spaces", None),
            ("text", Some("h a\nsh")),
        ] {
            let hash = read_hash(
                &db,
                "SELECT hash FROM hashes WHERE id = ?1",
                id,
                "读取测试哈希",
            )
            .unwrap();
            assert_eq!(hash.as_deref(), expected, "{id}");
        }
    }

    #[test]
    fn missing_readmes_deduplicate_only_within_each_chunk_and_sort_globally() {
        let scratch = crate::test_scratch::Scratch::database();
        let storage = AppStorage::for_test(scratch.to_path_buf());
        storage.migrate().expect("建测试库");
        storage
            .write(|tx| {
                tx.execute_batch(
                    "INSERT INTO github_accounts(id, login, token_ref) VALUES ('1', 'owner', 'test');
                     INSERT INTO repositories(id, account_id, owner, name, full_name, html_url, starred_at) VALUES
                     ('a', '1', 'owner', 'a', 'owner/a', 'https://example.invalid/a', '2026-01-01'),
                     ('b', '1', 'owner', 'b', 'owner/b', 'https://example.invalid/b', '2026-01-01'),
                     ('c', '1', 'owner', 'c', 'owner/c', 'https://example.invalid/c', '2026-01-02');",
                )
                .at("写入待抓取的测试仓库")?;
                Ok(())
            })
            .unwrap();

        let mut ids = vec!["b".to_owned(); 400];
        ids.extend(["b", "a", "c"].map(str::to_owned));
        let found = storage.list_repositories_without_readme("1", &ids).unwrap();
        let found_ids: Vec<_> = found.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(found_ids, ["c", "a", "b", "b"]);
    }
}
