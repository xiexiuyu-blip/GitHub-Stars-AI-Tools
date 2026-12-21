use super::{AppStorage, Connection, SqlStep};
use std::collections::HashSet;

const REQUIRED_SCHEMA_COLUMNS: &[(&str, &[&str])] = &[
    ("schema_migrations", &["version", "name", "applied_at"]),
    (
        "github_accounts",
        &[
            "id",
            "login",
            "avatar_url",
            "token_ref",
            "connection_status",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "repositories",
        &[
            "id",
            "account_id",
            "owner",
            "name",
            "full_name",
            "description",
            "language",
            "topics_json",
            "html_url",
            "stars_count",
            "forks_count",
            "starred_at",
            "pushed_at",
            "sync_status",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "repo_readmes",
        &[
            "repo_id",
            "raw_markdown",
            "content_hash",
            "source_path",
            "fetched_at",
        ],
    ),
    (
        "repo_ai_documents",
        &[
            "repo_id",
            "summary_zh",
            "readme_zh",
            "keywords_json",
            "suggested_tags_json",
            "model",
            "prompt_version",
            "source_hash",
            "input_tokens",
            "output_tokens",
            "generated_at",
        ],
    ),
    (
        "repo_embeddings",
        &[
            "repo_id",
            "source_kind",
            "source_hash",
            "model",
            "model_version",
            "dimensions",
            "vector_json",
            "generated_at",
        ],
    ),
    (
        "tags",
        &[
            "id",
            "account_id",
            "name",
            "color",
            "created_at",
            "updated_at",
        ],
    ),
    ("repo_tags", &["repo_id", "tag_id", "created_at"]),
    (
        "annotations",
        &[
            "repo_id",
            "account_id",
            "note_md",
            "rating",
            "read_status",
            "updated_at",
        ],
    ),
    (
        "jobs",
        &[
            "id",
            "account_id",
            "type",
            "payload_json",
            "status",
            "idempotency_key",
            "retry_count",
            "last_error",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "github_recommendation_candidates",
        &[
            "id",
            "account_id",
            "full_name",
            "description",
            "language",
            "topics_json",
            "html_url",
            "stars_count",
            "forks_count",
            "pushed_at",
            "status",
            "rationale_zh",
            "queries_json",
            "last_seen_at",
            "updated_at",
        ],
    ),
];

impl AppStorage {
    pub(super) fn migrate(&self) -> Result<(), String> {
        crate::db::migrations::migrate_database(&self.database_path)?;
        if !self.database_uses_current_schema() {
            return Err("本地数据库初始化后仍缺少当前版本所需表结构".to_owned());
        }
        Ok(())
    }

    fn database_uses_current_schema(&self) -> bool {
        !self.database_path.exists()
            || self
                .read(|db| sqlite_database_uses_current_schema(db))
                .unwrap_or(false)
    }
}

fn sqlite_database_uses_current_schema(connection: &Connection) -> Result<bool, String> {
    if !sqlite_schema_has_current_marker(connection)? {
        return Ok(false);
    }

    for (table_name, required_columns) in REQUIRED_SCHEMA_COLUMNS {
        if !sqlite_table_has_columns(connection, table_name, required_columns)? {
            return Ok(false);
        }
    }

    Ok(true)
}

fn sqlite_schema_has_current_marker(connection: &Connection) -> Result<bool, String> {
    let latest = crate::db::migrations::latest_migration();
    let count = connection
        .query_row(
            "SELECT COUNT(*) FROM schema_migrations WHERE version = ?1 AND name = ?2",
            [latest.version, latest.name],
            |row| row.get::<_, i64>(0),
        )
        .at("SQLite schema_migrations 读取失败")?;
    Ok(count == 1)
}

fn sqlite_table_has_columns(
    db: &Connection,
    table_name: &str,
    required_columns: &[&str],
) -> Result<bool, String> {
    let existing: HashSet<String> = super::query_rows(
        db,
        "SELECT name FROM pragma_table_info(?1)",
        [table_name],
        "SQLite 表结构读取失败",
        |row| row.get(0),
    )?
    .into_iter()
    .collect();
    Ok(!existing.is_empty() && required_columns.iter().all(|name| existing.contains(*name)))
}
