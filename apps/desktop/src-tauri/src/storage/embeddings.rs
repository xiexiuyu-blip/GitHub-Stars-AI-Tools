use super::*;
use sha2::{Digest, Sha256};

impl AppStorage {
    pub fn list_vector_index_candidates(
        &self,
        account_id: &str,
        model: &str,
        dimensions: usize,
        model_version: &str,
    ) -> Result<Vec<VectorIndexCandidate>, String> {
        let rows = self.read(|db| {
            query_rows(
                db,
                r#"
SELECT
  r.account_id,
  r.id AS repo_id,
  r.full_name,
  r.description,
  r.language,
  r.topics_json,
  ai.summary_zh,
  ai.keywords_json,
  ai.suggested_tags_json,
  SUBSTR(rr.raw_markdown, 1, 12000) AS readme_excerpt,
  COALESCE(json_group_array(t.name) FILTER (WHERE t.name IS NOT NULL), '[]') AS tag_names_json,
  e.source_hash AS existing_source_hash
FROM repositories r
LEFT JOIN repo_readmes rr ON rr.repo_id = r.id
LEFT JOIN repo_ai_documents ai ON ai.repo_id = r.id
LEFT JOIN repo_tags rt ON rt.repo_id = r.id
LEFT JOIN tags t ON t.id = rt.tag_id AND t.account_id = r.account_id
LEFT JOIN repo_embeddings e
  ON e.repo_id = r.id
  AND e.source_kind = 'repository_knowledge'
  AND e.model = ?2
  AND e.model_version = ?4
  AND e.dimensions = ?3
WHERE r.sync_status = 'active'
  AND r.account_id = ?1
GROUP BY r.id
ORDER BY r.starred_at DESC
"#,
                params![
                    account_id,
                    model,
                    query_dimensions(dimensions),
                    model_version
                ],
                "SQLite 向量候选解析失败",
                |row| {
                    Ok(VectorIndexCandidateRow {
                        account_id: row.get("account_id")?,
                        repo_id: row.get("repo_id")?,
                        full_name: row.get("full_name")?,
                        description: row.get("description")?,
                        language: row.get("language")?,
                        topics_json: row.get("topics_json")?,
                        summary_zh: row.get("summary_zh")?,
                        keywords_json: row.get("keywords_json")?,
                        suggested_tags_json: row.get("suggested_tags_json")?,
                        readme_excerpt: row.get("readme_excerpt")?,
                        tag_names_json: row.get("tag_names_json")?,
                        existing_source_hash: row.get("existing_source_hash")?,
                    })
                },
            )
        })?;
        rows.into_iter()
            .map(|row| {
                if model_version == crate::embedding::PUBLIC_TEXT_VERSION {
                    super::public_vector::candidate(row)
                } else {
                    build_vector_index_candidate(row)
                }
            })
            .collect()
    }

    pub fn replace_repository_embeddings(
        &self,
        account_id: &str,
        model: &str,
        dimensions: usize,
        model_version: &str,
        records: &[StoredRepositoryEmbedding],
    ) -> Result<(), String> {
        let mut repository_ids = HashSet::with_capacity(records.len());
        for record in records {
            if record.account_id != account_id
                || record.model != model
                || record.vector.len() != dimensions
            {
                return Err(format!("仓库 {} 的向量分桶信息不一致", record.repo_id));
            }
            if record.vector.is_empty() || record.vector.iter().any(|value| !value.is_finite()) {
                return Err(format!("仓库 {} 的向量数值无效", record.repo_id));
            }
            if !repository_ids.insert(record.repo_id.as_str()) {
                return Err(format!("仓库 {} 的向量记录重复", record.repo_id));
            }
        }

        self.write(|tx| {
            let timestamp = snapshots::current_database_timestamp(tx)?;
            // 主键不含维数：切换维数时也要清理同一账户、模型和版本下的旧向量。
            tx.execute(
                r#"
DELETE FROM repo_embeddings
WHERE source_kind = 'repository_knowledge'
  AND model = ?2
  AND model_version = ?3
  AND repo_id IN (SELECT id FROM repositories WHERE account_id = ?1)
"#,
                params![account_id, model, model_version],
            )
            .at("SQLite 清理旧仓库向量失败")?;
            if records.is_empty() {
                return Ok(());
            }
            let mut insert = tx
                .prepare(
                    r#"
INSERT INTO repo_embeddings (
  repo_id, source_kind, source_hash, model, model_version, dimensions, vector_json, generated_at
)
VALUES (?1, 'repository_knowledge', ?2, ?3, ?4, ?5, ?6, ?7)
"#,
                )
                .at("SQLite 准备写入仓库向量失败")?;
            for record in records {
                let vector_json = serde_json::to_string(&record.vector)
                    .map_err(|error| format!("仓库 {} 向量序列化失败：{error}", record.repo_id))?;
                insert
                    .execute(params![
                        &record.repo_id,
                        &record.source_hash,
                        model,
                        model_version,
                        dimensions,
                        &vector_json,
                        timestamp
                    ])
                    .at("SQLite 写入仓库向量失败")?;
            }
            Ok(())
        })
    }

    pub fn list_stored_repository_embeddings(
        &self,
        account_id: &str,
        model: &str,
        dimensions: usize,
        model_version: &str,
    ) -> Result<Vec<StoredRepositoryEmbedding>, String> {
        let rows = self.read(|db| {
            query_rows(
                db,
                r#"
SELECT r.account_id, e.repo_id, e.source_hash, e.model, e.vector_json
FROM repo_embeddings e
JOIN repositories r ON r.id = e.repo_id
WHERE r.sync_status = 'active'
  AND r.account_id = ?1
  AND e.source_kind = 'repository_knowledge'
  AND e.model = ?2
  AND e.model_version = ?4
  AND e.dimensions = ?3
ORDER BY e.repo_id
"#,
                params![
                    account_id,
                    model,
                    query_dimensions(dimensions),
                    model_version
                ],
                "SQLite 仓库向量解析失败",
                |row| {
                    Ok(StoredRepositoryEmbeddingRow {
                        account_id: row.get("account_id")?,
                        repo_id: row.get("repo_id")?,
                        source_hash: row.get("source_hash")?,
                        model: row.get("model")?,
                        vector_json: row.get("vector_json")?,
                    })
                },
            )
        })?;
        rows.into_iter()
            .map(|row| {
                let vector = serde_json::from_str::<Vec<f32>>(&row.vector_json)
                    .map_err(|error| format!("仓库 {} 向量解析失败：{error}", row.repo_id))?;
                if vector.len() != dimensions || vector.iter().any(|value| !value.is_finite()) {
                    return Err(format!("仓库 {} 的向量维度或数值无效", row.repo_id));
                }
                Ok(StoredRepositoryEmbedding {
                    account_id: row.account_id,
                    repo_id: row.repo_id,
                    source_hash: row.source_hash,
                    model: row.model,
                    vector,
                })
            })
            .collect()
    }

    pub fn list_dirty_embedding_repositories(
        &self,
        account_id: &str,
        limit: usize,
    ) -> Result<Vec<String>, String> {
        self.read(|db| {
            query_rows(
                db,
                r#"
SELECT DISTINCT repo_id FROM embedding_dirty_queue
WHERE account_id = ?1
ORDER BY dirty_at ASC, repo_id ASC
LIMIT ?2
"#,
                params![account_id, limit.clamp(1, 500)],
                "SQLite Embedding 待处理队列解析失败",
                |row| row.get(0),
            )
        })
    }

    pub fn take_dirty_embedding_repositories(
        &self,
        account_id: &str,
        limit: usize,
    ) -> Result<Vec<String>, String> {
        self.write(|tx| {
            query_rows(
                tx,
                r#"
DELETE FROM embedding_dirty_queue
WHERE rowid IN (
  SELECT rowid FROM embedding_dirty_queue
  WHERE account_id = ?1
  ORDER BY dirty_at ASC, repo_id ASC
  LIMIT ?2
)
RETURNING repo_id
"#,
                params![account_id, limit.clamp(1, 500)],
                "SQLite Embedding 待处理队列领取失败",
                |row| row.get(0),
            )
        })
    }

    pub fn queue_dirty_embedding_repositories(
        &self,
        account_id: &str,
        repository_ids: &[String],
    ) -> Result<(), String> {
        if repository_ids.is_empty() {
            return Ok(());
        }
        self.write(|tx| {
            let mut enqueue = tx
                .prepare(
                    r#"
INSERT INTO embedding_dirty_queue(account_id, repo_id) VALUES (?1, ?2)
ON CONFLICT(account_id, repo_id) DO UPDATE SET
  dirty_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
"#,
                )
                .at("SQLite 准备写入 Embedding 待处理队列失败")?;
            for repository_id in repository_ids {
                enqueue
                    .execute(params![account_id, repository_id])
                    .at("SQLite 写入 Embedding 待处理队列失败")?;
            }
            Ok(())
        })
    }

    pub fn get_repository_embedding_state(
        &self,
        account_id: &str,
        model: &str,
        dimensions: usize,
        model_version: &str,
    ) -> Result<RepositoryEmbeddingState, String> {
        let rows = self.read(|db| {
            query_rows(
                db,
                r#"
SELECT e.repo_id, e.source_hash
FROM repo_embeddings e
JOIN repositories r ON r.id = e.repo_id
WHERE r.sync_status = 'active'
  AND r.account_id = ?1
  AND e.source_kind = 'repository_knowledge'
  AND e.model = ?2
  AND e.model_version = ?4
  AND e.dimensions = ?3
ORDER BY e.repo_id
"#,
                params![
                    account_id,
                    model,
                    query_dimensions(dimensions),
                    model_version
                ],
                "SQLite 仓库向量状态解析失败",
                |row| {
                    Ok(StoredRepositoryEmbeddingSourceRow {
                        repo_id: row.get(0)?,
                        source_hash: row.get(1)?,
                    })
                },
            )
        })?;
        let fingerprint = crate::embedding_state::fingerprint(
            rows.iter()
                .map(|row| (row.repo_id.as_str(), row.source_hash.as_str())),
        );
        Ok(RepositoryEmbeddingState {
            count: rows.len(),
            fingerprint,
        })
    }
}

// 超出 SQLite 整数范围的维数不可能命中已存向量；绑定 NULL 让候选仍能返回。
fn query_dimensions(dimensions: usize) -> Option<i64> {
    i64::try_from(dimensions).ok()
}

pub(super) fn build_vector_index_candidate(
    row: VectorIndexCandidateRow,
) -> Result<VectorIndexCandidate, String> {
    let mut topics = parse_json_string_array(&row.topics_json, "SQLite 向量候选 Topics 解析失败")?;
    let mut keywords = parse_optional_json_array(row.keywords_json.as_deref())?;
    let mut suggested_tags = parse_optional_json_array(row.suggested_tags_json.as_deref())?;
    let mut tag_names =
        parse_json_string_array(&row.tag_names_json, "SQLite 向量候选个人标签解析失败")?;
    topics.sort();
    keywords.sort();
    suggested_tags.sort();
    tag_names.sort();
    let knowledge_text = [
        Some(format!("仓库：{}", row.full_name)),
        row.description
            .filter(|value| !value.trim().is_empty())
            .map(|value| format!("描述：{value}")),
        row.language
            .filter(|value| !value.trim().is_empty())
            .map(|value| format!("语言：{value}")),
        (!topics.is_empty()).then(|| format!("Topics：{}", topics.join("、"))),
        row.summary_zh
            .filter(|value| !value.trim().is_empty())
            .map(|value| format!("AI 摘要：{value}")),
        (!keywords.is_empty()).then(|| format!("关键词：{}", keywords.join("、"))),
        (!suggested_tags.is_empty()).then(|| format!("建议标签：{}", suggested_tags.join("、"))),
        (!tag_names.is_empty()).then(|| format!("个人标签：{}", tag_names.join("、"))),
        row.readme_excerpt
            .filter(|value| !value.trim().is_empty())
            .map(|value| format!("README：{value}")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n");
    let source_hash = format!("{:x}", Sha256::digest(knowledge_text.as_bytes()));
    Ok(VectorIndexCandidate {
        account_id: row.account_id,
        repo_id: row.repo_id,
        full_name: row.full_name,
        source_hash,
        knowledge_text,
        existing_source_hash: row.existing_source_hash,
    })
}
