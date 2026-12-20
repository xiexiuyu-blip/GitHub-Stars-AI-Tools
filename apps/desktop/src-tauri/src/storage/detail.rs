use super::*;

// 两种标签来源查询仅组合这里的固定投影和排序，账号、上限及 ID 数组均单独绑定。
const TAGGING_SELECT: &str = "SELECT r.full_name, r.description, r.language, r.topics_json,
                                     r.stars_count, ai.summary_zh AS ai_summary, ai.suggested_tags_json
                              FROM repositories r
                              LEFT JOIN repo_ai_documents ai ON ai.repo_id = r.id
                              WHERE r.account_id = ?1 AND r.sync_status = 'active'";
const TAGGING_ORDER: &str = "ORDER BY r.stars_count DESC, r.starred_at DESC";
const MISSING_REPOSITORY: &str = "仓库不存在或账号不匹配";

impl AppStorage {
    pub fn get_repository_detail(
        &self,
        repository_id: &str,
        account_id: &str,
    ) -> Result<RepositoryDetailView, String> {
        self.read(|db| {
            ensure_owner(db, repository_id, account_id)?;
            Ok(RepositoryDetailView {
                repository_id: repository_id.to_owned(),
                account_id: account_id.to_owned(),
                readme: readme(db, repository_id)?,
                ai_document: ai_document(db, repository_id)?,
            })
        })
    }

    pub fn get_repository_ai_source(
        &self,
        repository_id: &str,
        account_id: Option<&str>,
    ) -> Result<RepositoryAiSource, String> {
        self.read(|db| {
            let row = db
                .query_row(
                    "SELECT id, account_id, full_name, description FROM repositories
                     WHERE id = ?1 AND sync_status = 'active' AND (?2 IS NULL OR account_id = ?2)
                     LIMIT 1",
                    params![repository_id, account_id],
                    |row| {
                        Ok(RepositoryAiSourceRow {
                            id: row.get(0)?,
                            account_id: row.get(1)?,
                            full_name: row.get(2)?,
                            description: row.get(3)?,
                        })
                    },
                )
                .optional()
                .at("SQLite AI 仓库信息解析失败")?
                .ok_or_else(|| MISSING_REPOSITORY.to_owned())?;
            Ok(RepositoryAiSource {
                id: row.id,
                account_id: row.account_id,
                full_name: row.full_name,
                description: row.description,
                readme: readme(db, repository_id)?,
            })
        })
    }

    pub fn list_repository_tagging_sources(
        &self,
        account_id: &str,
        limit: Option<usize>,
    ) -> Result<Vec<RepositoryTaggingSource>, String> {
        let limit = limit.map_or(-1, |value| value.clamp(1, 1000) as i64);
        let sql = format!("{TAGGING_SELECT} {TAGGING_ORDER} LIMIT ?2");
        self.read(|db| {
            tagging_sources(
                db,
                &sql,
                params![account_id, limit],
                "SQLite AI 标签网络仓库数据解析失败",
            )
        })
    }

    pub fn list_repository_tagging_sources_by_ids(
        &self,
        account_id: &str,
        repository_ids: &[String],
    ) -> Result<Vec<RepositoryTaggingSource>, String> {
        if repository_ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = serde_json::to_string(repository_ids)
            .map_err(|error| format!("SQLite 推荐仓库 ID 数组编码失败：{error}"))?;
        let sql = format!(
            "{TAGGING_SELECT} AND r.id IN (SELECT value FROM json_each(?2)) {TAGGING_ORDER}"
        );
        self.read(|db| {
            tagging_sources(
                db,
                &sql,
                params![account_id, ids],
                "SQLite AI 推荐仓库数据解析失败",
            )
        })
    }

    pub fn list_active_repository_full_names(
        &self,
        account_id: &str,
    ) -> Result<HashSet<String>, String> {
        self.read(|db| {
            let names: Vec<String> = query_rows(
                db,
                "SELECT full_name FROM repositories WHERE account_id = ?1 AND sync_status = 'active'",
                params![account_id],
                "SQLite 活跃仓库全名查询失败",
                |row| row.get(0),
            )?;
            Ok(names
                .iter()
                .flat_map(|name| name.lines())
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect())
        })
    }

    pub(crate) fn ensure_repository_belongs_to_account(
        &self,
        repository_id: &str,
        account_id: &str,
    ) -> Result<(), String> {
        self.read(|db| ensure_owner(db, repository_id, account_id))
    }
}

/// 详情可读取已归档仓库；仅验证仓库和账号配对，不套用资料库列表的活跃筛选。
pub(super) fn ensure_owner(
    db: &Connection,
    repository_id: &str,
    account_id: &str,
) -> Result<(), String> {
    let found: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM repositories WHERE id = ?1 AND account_id = ?2)",
            params![repository_id, account_id],
            |row| row.get(0),
        )
        .at("SQLite 仓库归属查询失败")?;
    if found {
        Ok(())
    } else {
        Err(MISSING_REPOSITORY.to_owned())
    }
}

fn readme(db: &Connection, repository_id: &str) -> Result<Option<RepositoryReadmeView>, String> {
    db.query_row(
        "SELECT raw_markdown, content_hash, source_path, fetched_at
         FROM repo_readmes WHERE repo_id = ?1 LIMIT 1",
        params![repository_id],
        |row| {
            Ok(RepositoryReadmeView {
                raw_markdown: row.get(0)?,
                content_hash: row.get(1)?,
                source_path: row.get(2)?,
                fetched_at: row.get(3)?,
            })
        },
    )
    .optional()
    .at("SQLite README 详情解析失败")
}

fn ai_document(
    db: &Connection,
    repository_id: &str,
) -> Result<Option<RepositoryAiDocumentView>, String> {
    let row = db
        .query_row(
            "SELECT summary_zh, readme_zh, keywords_json, suggested_tags_json, model, prompt_version,
                    source_hash, input_tokens, output_tokens, generated_at
             FROM repo_ai_documents WHERE repo_id = ?1 LIMIT 1",
            params![repository_id],
            |row| {
                Ok(RepositoryAiDocumentRow {
                    summary_zh: row.get(0)?,
                    readme_zh: row.get(1)?,
                    keywords_json: row.get(2)?,
                    suggested_tags_json: row.get(3)?,
                    model: row.get(4)?,
                    prompt_version: row.get(5)?,
                    source_hash: row.get(6)?,
                    input_tokens: row.get(7)?,
                    output_tokens: row.get(8)?,
                    generated_at: row.get(9)?,
                })
            },
        )
        .optional()
        .at("SQLite AI 文档解析失败")?;
    row.map(|row| {
        Ok(RepositoryAiDocumentView {
            summary_zh: row.summary_zh,
            readme_zh: row.readme_zh,
            keywords: parse_json_string_array(&row.keywords_json, "SQLite AI 关键词解析失败")?,
            suggested_tags: parse_json_string_array(
                &row.suggested_tags_json,
                "SQLite AI 推荐标签解析失败",
            )?,
            model: row.model,
            prompt_version: row.prompt_version,
            source_hash: row.source_hash,
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            generated_at: row.generated_at,
        })
    })
    .transpose()
}

fn tagging_sources(
    db: &Connection,
    sql: &str,
    bindings: impl rusqlite::Params,
    step: &str,
) -> Result<Vec<RepositoryTaggingSource>, String> {
    let rows = query_rows(db, sql, bindings, step, |row| {
        Ok(RepositoryTaggingSourceRow {
            full_name: row.get(0)?,
            description: row.get(1)?,
            language: row.get(2)?,
            topics_json: row.get(3)?,
            stars_count: row.get(4)?,
            ai_summary: row.get(5)?,
            suggested_tags_json: row.get(6)?,
        })
    })?;
    rows.into_iter()
        .map(|row| {
            Ok(RepositoryTaggingSource {
                full_name: row.full_name,
                description: row.description,
                language: row.language,
                topics: parse_json_string_array(&row.topics_json, "SQLite topics_json 解析失败")?,
                ai_summary: row.ai_summary,
                suggested_tags: parse_optional_json_array(row.suggested_tags_json.as_deref())?,
                stars_count: row.stars_count,
            })
        })
        .collect()
}
