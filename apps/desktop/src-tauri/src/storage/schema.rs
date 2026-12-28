use super::{AppStorage, Connection};
use std::collections::HashSet;

const REQUIRED_SCHEMA_COLUMNS: &[(&str, &[&str])] = &[
    (
        "reading_sources",
        &[
            "repo_id",
            "full_name",
            "source_kind",
            "source_path",
            "git_ref",
            "revision",
            "markdown",
            "fetched_at",
            "etag",
        ],
    ),
    (
        "reading_translations",
        &[
            "scope",
            "repo_id",
            "source_kind",
            "source_path",
            "segment_hash",
            "target_language",
            "segmentation_version",
            "prompt_version",
            "translated_json",
            "saved_at",
        ],
    ),
    (
        "discover_channels",
        &[
            "id",
            "owner_key",
            "name",
            "position",
            "source",
            "rules_version",
            "rules_json",
            "revision",
        ],
    ),
    (
        "discover_channel_snapshots",
        &["channel_id", "captured_at", "page", "items_json"],
    ),
    ("schema_migrations", &["version", "name", "applied_at"]),
    (
        "ai_jobs",
        &[
            "id",
            "input_tokens",
            "output_tokens",
            "spend_authorized_until",
            "reserved_tokens",
            "spend_scope",
        ],
    ),
    ("capture_sources", &["source_id", "body"]),
    (
        "repository_renames",
        &["receipt_id", "account_id", "repo_id", "old_name"],
    ),
    ("local_captures", &["id", "body"]),
    ("local_origins", &["source_id", "target_id"]),
    ("local_targets", &["id", "url", "github_repository_id"]),
    ("local_project_urls", &["url"]),
    (
        "ai_spend_requests",
        &[
            "request_id",
            "usage_scope",
            "account_id",
            "status",
            "reserved_tokens",
            "input_tokens",
            "output_tokens",
            "reserved_at",
            "sent_at",
            "settled_at",
            "estimated",
        ],
    ),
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
        "event_outbox",
        &[
            "id",
            "event_type",
            "payload_json",
            "delivered_at",
            "created_at",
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
        let _use = self.generation.enter()?;
        crate::db::migrations::migrate_database(&self.database_path)?;
        self.read(|tx| verify_schema(tx))
    }
}

fn schema_read_error(step: &str, error: rusqlite::Error) -> String {
    // SQLite 原文可能包含坏视图引用的私人名称；报告检查的表、阶段和引擎错误码。
    let cause = error
        .sqlite_error()
        .map(ToString::to_string)
        .unwrap_or_else(|| "无法读取 SQLite 结构元数据".to_owned());
    format!("本地数据库结构核验失败：{step}：{cause}")
}

fn missing_schema(detail: &str) -> String {
    format!(
        "本地数据库初始化后仍缺少当前版本所需表结构：{detail}。请保留原库，核对应用版本和备份。"
    )
}

pub(crate) fn verify_schema(db: &Connection) -> Result<(), String> {
    let latest = crate::db::migrations::latest_migration();
    let count: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM schema_migrations WHERE version = ?1 AND name = ?2",
            [latest.version, latest.name],
            |row| row.get(0),
        )
        .map_err(|e| schema_read_error("SQLite schema_migrations 读取失败", e))?;
    if count != 1 {
        return Err(missing_schema(&format!(
            "迁移标记 {} {} 应有一条记录",
            latest.version, latest.name
        )));
    }

    let mut statement = db
        .prepare("SELECT name FROM pragma_table_info(?1)")
        .map_err(|e| schema_read_error("SQLite 表结构读取失败", e))?;
    for &(table, required) in REQUIRED_SCHEMA_COLUMNS {
        let columns = statement
            .query_map([table], |row| row.get::<_, String>(0))
            .and_then(|rows| rows.collect::<rusqlite::Result<HashSet<_>>>())
            .map_err(|e| schema_read_error(&format!("SQLite 表结构读取失败（{table}）"), e))?;
        if columns.is_empty() || !is_object(db, table, "table")? {
            return Err(missing_schema(&format!("缺少表 {table}")));
        }
        if let Some(column) = required.iter().find(|&&column| !columns.contains(column)) {
            return Err(missing_schema(&format!("缺少列 {table}.{column}")));
        }
    }
    for name in [
        "v_public_contract",
        "v_public_repositories",
        "v_public_tools",
        "v_public_graph_edges",
    ] {
        if !is_object(db, name, "view")? {
            return Err(missing_schema(&format!("缺少视图 {name}")));
        }
    }
    // 仅解析固定投影，核对各视图及其依赖，不拉取用户记录。
    db.prepare("SELECT contract_version,schema_version FROM main.v_public_contract LIMIT 0")
        .map_err(|e| schema_read_error("视图 v_public_contract 不可读", e))?;
    db.prepare("SELECT id,account_id,full_name,description,language,topics_json,html_url,stars_count,starred_at,pushed_at,one_liner_zh,summary_zh,keywords_json,card_json,coverage_status,read_status,rating,note_md,categories_json,tags_json FROM main.v_public_repositories LIMIT 0")
        .map_err(|e| schema_read_error("视图 v_public_repositories 不可读", e))?;
    db.prepare("SELECT id,account_id,name,summary,homepage_url,selection_status,origin,ai_card_json,forms_json,repository_ids_json FROM main.v_public_tools LIMIT 0")
        .map_err(|e| schema_read_error("视图 v_public_tools 不可读", e))?;
    db.prepare("SELECT account_id,src_type,src_id,relation,dst_type,dst_id,confidence,status FROM main.v_public_graph_edges LIMIT 0")
        .map_err(|e| schema_read_error("视图 v_public_graph_edges 不可读", e))?;
    Ok(())
}

fn is_object(db: &Connection, name: &str, kind: &str) -> Result<bool, String> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE name=?1 AND type=?2)",
        [name, kind],
        |r| r.get(0),
    )
    .map_err(|e| schema_read_error("SQLite 对象类型读取失败", e))
}
