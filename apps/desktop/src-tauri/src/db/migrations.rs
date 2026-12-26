use rusqlite::{Connection, OptionalExtension};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Migration {
    pub version: &'static str,
    pub name: &'static str,
    pub sql: &'static str,
}

#[derive(Debug)]
pub struct MigrationReport {
    pub applied: Vec<String>,
    pub backup_path: Option<PathBuf>,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: "001",
        name: "initial_schema",
        sql: include_str!("../../../../../packages/storage/migrations/fox/001_initial_schema.sql"),
    },
    Migration {
        version: "002",
        name: "upstream_v120",
        sql: include_str!("../../../../../packages/storage/migrations/fox/002_upstream_v120.sql"),
    },
    Migration {
        version: "003",
        name: "ai_task_center",
        sql: include_str!("../../../../../packages/storage/migrations/fox/003_ai_task_center.sql"),
    },
    Migration {
        version: "004",
        name: "readme_chunk_citations",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/004_readme_chunk_citations.sql"
        ),
    },
    Migration {
        version: "005",
        name: "inbox_items",
        sql: include_str!("../../../../../packages/storage/migrations/fox/005_inbox_items.sql"),
    },
    Migration {
        version: "006",
        name: "inbox_documents",
        sql: include_str!("../../../../../packages/storage/migrations/fox/006_inbox_documents.sql"),
    },
    Migration {
        version: "007",
        name: "inbox_document_write_gate",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/007_inbox_document_write_gate.sql"
        ),
    },
    Migration {
        version: "008",
        name: "inbox_document_cleanup",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/008_inbox_document_cleanup.sql"
        ),
    },
    Migration {
        version: "009",
        name: "inbox_local_documents",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/009_inbox_local_documents.sql"
        ),
    },
    Migration {
        version: "010",
        name: "inbox_local_pdf_documents",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/010_inbox_local_pdf_documents.sql"
        ),
    },
    Migration {
        version: "011",
        name: "tools_and_resources",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/011_tools_and_resources.sql"
        ),
    },
    Migration {
        version: "012",
        name: "tool_ascii_name_normalization",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/012_tool_ascii_name_normalization.sql"
        ),
    },
    Migration {
        version: "013",
        name: "tool_registry_imports",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/013_tool_registry_imports.sql"
        ),
    },
    Migration {
        version: "014",
        name: "local_capability_imports",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/014_local_capability_imports.sql"
        ),
    },
    Migration {
        version: "015",
        name: "scenario_evaluation_groups",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/015_scenario_evaluation_groups.sql"
        ),
    },
    Migration {
        version: "016",
        name: "scenario_comparison_matrix",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/016_scenario_comparison_matrix.sql"
        ),
    },
    Migration {
        version: "017",
        name: "inbox_ai_understandings",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/017_inbox_ai_understandings.sql"
        ),
    },
    Migration {
        version: "018",
        name: "scenario_decisions",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/018_scenario_decisions.sql"
        ),
    },
    Migration {
        version: "019",
        name: "upstream_embedding_invalidation",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/019_upstream_embedding_invalidation.sql"
        ),
    },
    Migration {
        version: "020",
        name: "upstream_embedding_dirty_queue",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/020_upstream_embedding_dirty_queue.sql"
        ),
    },
    Migration {
        version: "021",
        name: "capture_sources",
        sql: include_str!("../../../../../packages/storage/migrations/fox/021_capture_sources.sql"),
    },
    Migration {
        version: "022",
        name: "taxonomy",
        sql: include_str!("../../../../../packages/storage/migrations/fox/022_taxonomy.sql"),
    },
    Migration {
        version: "023",
        name: "knowledge_graph",
        sql: include_str!("../../../../../packages/storage/migrations/fox/023_knowledge_graph.sql"),
    },
    Migration {
        version: "024",
        name: "ai_cards",
        sql: include_str!("../../../../../packages/storage/migrations/fox/024_ai_cards.sql"),
    },
    Migration {
        version: "025",
        name: "ai_jobs",
        sql: include_str!("../../../../../packages/storage/migrations/fox/025_ai_jobs.sql"),
    },
    Migration {
        version: "026",
        name: "rankings",
        sql: include_str!("../../../../../packages/storage/migrations/fox/026_rankings.sql"),
    },
    Migration {
        version: "027",
        name: "reference_packs",
        sql: include_str!("../../../../../packages/storage/migrations/fox/027_reference_packs.sql"),
    },
    Migration {
        version: "028",
        name: "extensibility",
        sql: include_str!("../../../../../packages/storage/migrations/fox/028_extensibility.sql"),
    },
    Migration {
        version: "029",
        name: "public_views",
        sql: include_str!("../../../../../packages/storage/migrations/fox/029_public_views.sql"),
    },
    Migration {
        version: "030",
        name: "scenarios",
        sql: include_str!("../../../../../packages/storage/migrations/fox/030_scenarios.sql"),
    },
    Migration {
        version: "031",
        name: "web_content",
        sql: include_str!("../../../../../packages/storage/migrations/fox/031_web_content.sql"),
    },
    Migration {
        version: "032",
        name: "repo_license",
        sql: include_str!("../../../../../packages/storage/migrations/fox/032_repo_license.sql"),
    },
    Migration {
        version: "033",
        name: "inbox_fetch",
        sql: include_str!("../../../../../packages/storage/migrations/fox/033_inbox_fetch.sql"),
    },
    Migration {
        version: "034",
        name: "inbox_repos",
        sql: include_str!("../../../../../packages/storage/migrations/fox/034_inbox_repos.sql"),
    },
    Migration {
        version: "035",
        name: "readme_basis",
        sql: include_str!("../../../../../packages/storage/migrations/fox/035_readme_basis.sql"),
    },
    Migration {
        version: "036",
        name: "solve_rerank_cache",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/036_solve_rerank_cache.sql"
        ),
    },
    Migration {
        version: "037",
        name: "ai_job_spend_authorization",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/037_ai_job_spend_authorization.sql"
        ),
    },
    Migration {
        version: "038",
        name: "repo_archived",
        sql: include_str!("../../../../../packages/storage/migrations/fox/038_repo_archived.sql"),
    },
    Migration {
        version: "039",
        name: "discover_feeds",
        sql: include_str!("../../../../../packages/storage/migrations/fox/039_discover_feeds.sql"),
    },
    Migration {
        version: "040",
        name: "capture_sources_v2",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/040_capture_sources_v2.sql"
        ),
    },
    Migration {
        version: "041",
        name: "capture_reconcile_v2",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/041_capture_inbox_star.sql"
        ),
    },
    Migration {
        version: "042",
        name: "local_captures",
        sql: include_str!("../../../../../packages/storage/migrations/fox/042_local_captures.sql"),
    },
    Migration {
        version: "043",
        name: "local_project_identity",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/043_local_project_identity.sql"
        ),
    },
    Migration {
        version: "044",
        name: "spend_scope_ledger",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/044_spend_scope_ledger.sql"
        ),
    },
    Migration {
        version: "045",
        name: "reading_translation_cache",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/045_reading_translation_cache.sql"
        ),
    },
    Migration {
        version: "046",
        name: "discover_saved_channels",
        sql: include_str!(
            "../../../../../packages/storage/migrations/fox/046_discover_saved_channels.sql"
        ),
    },
];

pub fn latest_migration() -> &'static Migration {
    MIGRATIONS.last().expect("迁移清单不能为空")
}

/// 测试夹具用。业务模块的测试不写凭据列名，账号行集中在这里造。
#[cfg(test)]
pub(crate) fn insert_test_account(path: &Path) {
    let connection = Connection::open(path).expect("应能打开测试库");
    connection
        .execute(
            "INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test')",
            [],
        )
        .expect("应能写入测试账号");
}

/// 第二个测试账号。`updated_at` 固定在很早，避免它变成「最近更新」的账号。
#[cfg(test)]
pub(crate) fn insert_named_test_account(path: &Path, id: &str, login: &str) {
    let connection = Connection::open(path).expect("应能打开测试库");
    connection
        .execute(
            "INSERT INTO github_accounts(id, login, token_ref, updated_at) VALUES (?1, ?2, 'test', '2000-01-01T00:00:00Z')",
            rusqlite::params![id, login],
        )
        .expect("应能写入测试账号");
}

/// 同一个进程里的迁移排队执行。启动时嵌入维护线程和主线程几乎同时打开数据库：
/// 有待执行的迁移（全新的库，或升级后第一次启动）时，两边会同时去建同一张表 / 加同一列，
/// 一边报「database is locked」或「duplicate column name」。失败的如果是主线程，后台队列、旧版 AI 额度闸门、
/// 本地接口就都没起来，而且没有任何提示（2026-10-04 复核审查员 12 次里复现 12 次）。
static MIGRATION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn migrate_database(database_path: &Path) -> Result<MigrationReport, String> {
    let _guard = MIGRATION_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    migrate_database_locked(database_path)
}

fn migrate_database_locked(database_path: &Path) -> Result<MigrationReport, String> {
    if let Some(parent) = database_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("数据库目录创建失败：{}：{error}", parent.display()))?;
    }

    let mut connection = Connection::open(database_path)
        .map_err(|error| format!("SQLite 数据库打开失败：{error}"))?;
    connection
        .busy_timeout(std::time::Duration::from_millis(5000))
        .map_err(|error| format!("SQLite busy_timeout 设置失败：{error}"))?;
    let applied = read_applied(&connection)?;
    refuse_name_mismatch(&applied)?;
    connection
        .execute_batch(
            "
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
PRAGMA busy_timeout = 5000;
",
        )
        .map_err(|error| format!("SQLite 启动参数设置失败：{error}"))?;

    let pending: Vec<&Migration> = MIGRATIONS
        .iter()
        .filter(|migration| {
            !applied
                .iter()
                .any(|(version, _)| version == migration.version)
        })
        .collect();

    if pending.is_empty() {
        validate_version_columns(&connection, latest_migration().version)?;
        return Ok(MigrationReport {
            applied: Vec::new(),
            backup_path: None,
        });
    }

    integrity_check(&connection, "迁移前")?;
    let backup_path = if applied.is_empty() {
        None
    } else {
        Some(backup_database(&connection, database_path)?)
    };

    // 所有待执行的版本一起提交，任一版本出错都回到升级前的结构。
    let tx = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| format!("迁移事务启动失败：{e}"))?;
    let mut applied_now = Vec::new();
    for migration in pending {
        apply_sql(&tx, migration)?;
        applied_now.push(format!("{} {}", migration.version, migration.name));
    }
    integrity_check(&tx, "迁移后")?;
    foreign_keys(&tx)?;
    tx.commit().map_err(|e| format!("迁移提交失败：{e}"))?;

    Ok(MigrationReport {
        applied: applied_now,
        backup_path,
    })
}

fn read_applied(connection: &Connection) -> Result<Vec<(String, String)>, String> {
    let exists = connection
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|error| format!("SQLite 迁移表检查失败：{error}"))?;
    if exists == 0 {
        return Ok(Vec::new());
    }

    let mut statement = connection
        .prepare("SELECT version, name FROM schema_migrations ORDER BY version")
        .map_err(|error| format!("SQLite 迁移记录读取失败：{error}"))?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| format!("SQLite 迁移记录遍历失败：{error}"))?;
    let mut applied = Vec::new();
    for row in rows {
        applied.push(row.map_err(|error| format!("SQLite 迁移记录解析失败：{error}"))?);
    }
    Ok(applied)
}

// 只有在迁移表逐条匹配本版本登记后，才允许按该版本推断账本能力。
fn registered_version(conn: &Connection) -> Result<&'static str, String> {
    let applied = read_applied(conn)?;
    if applied.is_empty()
        || applied.len() > MIGRATIONS.len()
        || applied
            .iter()
            .zip(MIGRATIONS)
            .any(|((v, n), m)| v != m.version || n != m.name)
    {
        return Err("资料库的迁移记录与本版本不符或不连续，已停止恢复。".into());
    }
    let version = MIGRATIONS[applied.len() - 1].version;
    validate_version_columns(conn, version)?;
    Ok(version)
}

pub(crate) fn has_registered_ledger(conn: &Connection) -> Result<bool, String> {
    let supported = registered_version(conn)? >= "044";
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE name='ai_spend_requests' AND type='table')", [], |r|r.get(0)
    ).map_err(|_|"无法核对原库费用记录，已停止恢复。")?;
    if supported != exists {
        return Err("原库费用记录与迁移版本不符，已停止恢复。".into());
    }
    Ok(supported)
}

#[cfg(test)]
pub(crate) fn validate_restore(conn: &Connection) -> Result<(), String> {
    check_restore_schema(conn, false)
}

fn check_restore_schema(conn: &Connection, require_current: bool) -> Result<(), String> {
    if registered_version(conn)? == latest_migration().version {
        crate::storage::schema::verify_schema(conn)?;
    } else if require_current {
        return Err("恢复副本未能保持当前结构，已停止恢复。".into());
    }
    foreign_keys(conn)
}

// 仅用于备份的独立临时副本。实际装入仍保留原版格式，启动时沿用迁移前快照和回退协议。
pub(crate) fn preflight_restore_copy(copy: &mut Connection) -> Result<(), String> {
    let version = registered_version(copy)?;
    copy.pragma_update(None, "foreign_keys", true)
        .map_err(|_| "恢复副本无法启用外键。")?;
    if version != latest_migration().version {
        foreign_keys(copy)?;
        let tx = copy.transaction().map_err(|_| "恢复副本无法开始迁移。")?;
        for migration in MIGRATIONS.iter().filter(|m| m.version > version) {
            apply_sql(&tx, migration)
                .map_err(|_| format!("备份无法完成迁移 {}，已保留原资料库。", migration.version))?;
        }
        tx.commit().map_err(|_| "恢复副本无法完成迁移。")?;
    }
    integrity_check(copy, "恢复副本")?;
    check_restore_schema(copy, true)?;
    // 结构正确也可能有无法归属的待落账回执。仅在已迁移的私有副本执行启动核账，
    // 真实备份保持原样，正常重开时仍由原流程逐单落账。
    crate::spend_guard::ledger::recover_in_connection(copy)
        .map_err(|_| "备份中的费用记录无法核对，已保留原资料库。")?;
    integrity_check(copy, "恢复副本费用核对后")?;
    check_restore_schema(copy, true)
}

fn validate_version_columns(conn: &Connection, version: &str) -> Result<(), String> {
    for (since, sql) in [
        ("039", "SELECT id,input_tokens,output_tokens,spend_authorized_until FROM ai_jobs LIMIT 0"),
        ("039", "SELECT a.note_md,a.read_status,t.name,d.summary_zh FROM annotations a,tags t,repo_ai_documents d LIMIT 0"),
        ("040", "SELECT source_id,body FROM capture_sources LIMIT 0"),
        ("041", "SELECT receipt_id,account_id,repo_id,old_name FROM repository_renames LIMIT 0"),
        ("042", "SELECT c.body,t.url FROM local_captures c JOIN local_origins o ON c.id=o.source_id JOIN local_targets t ON t.id=o.target_id LIMIT 0"),
        ("043", "SELECT t.github_repository_id,u.url FROM local_targets t,local_project_urls u LIMIT 0"),
        ("044", "SELECT request_id,usage_scope,account_id,status,reserved_tokens,input_tokens,output_tokens,reserved_at,sent_at,settled_at,estimated FROM ai_spend_requests LIMIT 0"),
        ("044", "SELECT reserved_tokens,spend_scope FROM ai_jobs LIMIT 0"),
        ("045", "SELECT repo_id,full_name,source_kind,source_path,git_ref,revision,markdown,fetched_at,etag FROM reading_sources LIMIT 0"),
        ("045", "SELECT scope,repo_id,source_kind,source_path,segment_hash,target_language,segmentation_version,prompt_version,translated_json,saved_at FROM reading_translations LIMIT 0"),
        ("046", "SELECT id,owner_key,name,position,source,rules_version,rules_json,revision FROM discover_channels LIMIT 0"),
        ("046", "SELECT channel_id,captured_at,page,items_json FROM discover_channel_snapshots LIMIT 0"),
    ] {
        if version >= since {
            conn.prepare(sql).map_err(|_| format!("资料库缺少迁移 {since} 所需的表或列，已保留原库。"))?;
        }
    }
    Ok(())
}

fn foreign_keys(conn: &Connection) -> Result<(), String> {
    let invalid: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get(0),
        )
        .map_err(|e| format!("外键核对失败：{e}"))?;
    if invalid {
        return Err("资料库存在失去关联的数据，已停止操作。".into());
    }
    Ok(())
}

fn refuse_name_mismatch(applied: &[(String, String)]) -> Result<(), String> {
    for (index, (version, name)) in applied.iter().enumerate() {
        if let Some(expected) = MIGRATIONS
            .iter()
            .find(|migration| migration.version == version)
        {
            if applied.last().is_some_and(|row| row.0.as_str() >= "039")
                && MIGRATIONS.get(index).map(|m| m.version) != Some(version.as_str())
            {
                return Err(format!("迁移记录不连续：{version}。已拒绝打开。"));
            }
            if expected.name != name {
                return Err(format!(
                    "迁移 {version} 的名称是 {name}，期望 {}。已拒绝启动，避免编号撞车被静默跳过。",
                    expected.name
                ));
            }
        } else {
            return Err(format!(
                "无法识别数据库迁移 {version}，本应用只支持至 {}，已拒绝打开。",
                latest_migration().version
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn seed_migrations(conn: &mut Connection, version: &str) {
    for migration in MIGRATIONS.iter().filter(|m| m.version <= version) {
        apply_one(conn, migration).unwrap();
    }
}

#[cfg(test)]
fn apply_one(connection: &mut Connection, migration: &Migration) -> Result<(), String> {
    let tx = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|error| format!("迁移 {} 无法开始事务：{error}", migration.version))?;
    apply_sql(&tx, migration)?;
    tx.commit()
        .map_err(|error| format!("夹具迁移失败：{error}"))
}

fn apply_sql(tx: &Connection, migration: &Migration) -> Result<(), String> {
    let sql = strip_session_pragmas(migration.sql);
    tx.execute_batch(&sql).map_err(|error| {
        format!(
            "迁移 {} {} 执行失败：{error}",
            migration.version, migration.name
        )
    })?;
    let recorded = tx
        .query_row(
            "SELECT name FROM schema_migrations WHERE version = ?1",
            [migration.version],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|error| format!("迁移 {} 版本记录读取失败：{error}", migration.version))?;
    match recorded {
        Some(name) if name == migration.name => {}
        Some(name) => {
            return Err(format!(
                "迁移 {} 写入的名称是 {name}，期望 {}",
                migration.version, migration.name
            ));
        }
        None => {
            return Err(format!(
                "迁移 {} {} 没有写入 schema_migrations",
                migration.version, migration.name
            ));
        }
    }

    Ok(())
}

fn strip_session_pragmas(sql: &str) -> String {
    sql.lines()
        .filter(|line| {
            let trimmed = line.trim().trim_end_matches(';').trim();
            !trimmed.eq_ignore_ascii_case("PRAGMA foreign_keys = ON")
                && !trimmed.eq_ignore_ascii_case("PRAGMA foreign_keys=ON")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn integrity_check(connection: &Connection, stage: &str) -> Result<(), String> {
    let result = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))
        .map_err(|error| format!("{stage} integrity_check 失败：{error}"))?;
    if result != "ok" {
        return Err(format!("{stage} integrity_check 不是 ok：{result}"));
    }
    Ok(())
}

fn backup_database(connection: &Connection, database_path: &Path) -> Result<PathBuf, String> {
    let parent = database_path
        .parent()
        .ok_or_else(|| "数据库路径没有父目录，无法备份".to_owned())?;
    let backup_dir = parent.join("backups");
    fs::create_dir_all(&backup_dir).map_err(|error| format!("迁移备份目录创建失败：{error}"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("备份时间获取失败：{error}"))?
        .as_millis();
    let file_name = database_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("fox-stars-lab.sqlite3");
    let backup_path = backup_dir.join(format!("{file_name}.pre-migration-{stamp}.sqlite3"));
    let escaped = backup_path.to_string_lossy().replace('\'', "''");
    connection
        .execute_batch(&format!("VACUUM INTO '{escaped}'"))
        .map_err(|error| format!("迁移前备份失败：{error}"))?;
    let backup =
        Connection::open(&backup_path).map_err(|error| format!("迁移备份打开失败：{error}"))?;
    integrity_check(&backup, "迁移备份")?;
    foreign_keys(&backup)?;
    Ok(backup_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_scratch::Scratch;

    fn temp_db(_label: &str) -> Scratch {
        Scratch::database()
    }

    fn count_query(path: &Path, sql: &str) -> i64 {
        let connection = Connection::open(path).expect("应能打开测试库");
        connection
            .query_row(sql, [], |row| row.get(0))
            .expect("计数查询应成功")
    }

    #[test]
    fn empty_database_applies_every_migration() {
        let path = temp_db("empty");
        let report = migrate_database(&path).expect("空库应能迁移到 020");
        assert_eq!(report.applied.len(), MIGRATIONS.len());
        assert!(report.backup_path.is_none());

        let connection = Connection::open(&path).expect("应能打开空库结果");
        let versions = read_applied(&connection).expect("应能读取版本");
        assert_eq!(versions.len(), MIGRATIONS.len());
        for migration in MIGRATIONS {
            assert!(
                versions
                    .iter()
                    .any(|(version, name)| version == migration.version && name == migration.name),
                "缺少 {} {}",
                migration.version,
                migration.name
            );
        }
        assert_eq!(
            count_query(
                &path,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'embedding_dirty_queue'"
            ),
            1
        );
    }

    #[test]
    fn web_content_tables_exist_and_second_migrate_is_idempotent() {
        let path = temp_db("web-content");
        let report = migrate_database(&path).expect("空库应能迁到 031");
        assert_eq!(report.applied.len(), MIGRATIONS.len());
        assert_eq!(MIGRATIONS.len(), 46);
        assert!(report
            .applied
            .iter()
            .any(|item| item == "039 discover_feeds"));
        assert_eq!(latest_migration().version, "046");
        assert_eq!(latest_migration().name, "discover_saved_channels");
        assert!(report.applied.iter().any(|item| item == "031 web_content"));
        assert!(report.applied.iter().any(|item| item == "032 repo_license"));
        assert!(report.applied.iter().any(|item| item == "033 inbox_fetch"));
        assert!(report.applied.iter().any(|item| item == "034 inbox_repos"));
        assert!(report.backup_path.is_none());
        for table in [
            "discover_candidates",
            "discover_runs",
            "repo_community_cache",
        ] {
            assert_eq!(
                count_query(
                    &path,
                    &format!(
                        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = '{table}'"
                    )
                ),
                1,
                "{table}"
            );
        }
        assert_eq!(
            count_query(
                &path,
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'idx_discover_candidates_scenario'"
            ),
            1
        );

        let connection = Connection::open(&path).expect("应能打开已迁移的库");
        connection
            .execute(
                "INSERT INTO discover_candidates(scenario_id, full_name, html_url, fetched_at) VALUES ('scn-xhs', 'a/b', 'https://github.com/a/b', '2026-10-03T00:00:00Z')",
                [],
            )
            .expect("应能写入发现候选");
        connection
            .execute(
                "INSERT INTO discover_runs(scenario_id, last_fetched_at) VALUES ('scn-xhs', '2026-10-03T00:00:00Z')",
                [],
            )
            .expect("应能写入发现刷新记录");
        connection
            .execute(
                "INSERT INTO repo_community_cache(repo_id, source, payload_json, fetched_at) VALUES ('r1', 'hn', '[]', '2026-10-03T00:00:00Z')",
                [],
            )
            .expect("应能写入社区缓存");
        let rejected = connection.execute(
            "INSERT INTO repo_community_cache(repo_id, source, payload_json, fetched_at) VALUES ('r1', 'other', '[]', '2026-10-03T00:00:00Z')",
            [],
        );
        assert!(rejected.is_err(), "来源只能是 hn 或 github_issue");
        drop(connection);

        let again = migrate_database(&path).expect("第二次迁移应幂等");
        assert!(again.applied.is_empty());
        assert!(again.backup_path.is_none());
        assert_eq!(
            count_query(&path, "SELECT COUNT(*) FROM discover_candidates"),
            1
        );
        assert_eq!(count_query(&path, "SELECT COUNT(*) FROM discover_runs"), 1);
        assert_eq!(
            count_query(&path, "SELECT COUNT(*) FROM repo_community_cache"),
            1
        );
    }

    #[test]
    fn wrong_migration_name_refuses_startup() {
        let path = temp_db("mismatch");
        migrate_database(&path).expect("先建立 001–020");
        let connection = Connection::open(&path).expect("应能打开库");
        connection
            .execute(
                "UPDATE schema_migrations SET name = 'wrong' WHERE version = '019'",
                [],
            )
            .expect("应能改错名称");
        drop(connection);

        let error = migrate_database(&path).expect_err("名称不符必须拒绝启动");
        assert!(error.contains("019"), "{error}");
        assert!(error.contains("拒绝启动"), "{error}");
    }

    /// 造一个「正好停在 018」的库，并往几张表里放真实形状的数据，其中包括
    /// 「应用已退出，任务中断」的旧失败项（真实库里有 139 个）。
    /// 不再读本机的 dev 库：它已经迁到 029，拿它当 018 夹具，这个测试永远过不了。
    fn build_018_fixture(path: &Path) {
        let mut connection = Connection::open(path).expect("应能创建 018 夹具");
        connection
            .execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")
            .expect("夹具参数应可设置");
        for migration in MIGRATIONS
            .iter()
            .filter(|migration| migration.version <= "018")
        {
            apply_one(&mut connection, migration).expect("夹具迁移应成功");
        }
        connection
            .execute_batch(
                "
INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test');
INSERT INTO repositories(id, account_id, owner, name, full_name, description, language, topics_json, html_url, sync_status, starred_at) VALUES
  ('r1', 'acct', 'a', 'one', 'a/one', '第一个', 'Python', '[\"mcp\"]', 'https://github.com/a/one', 'active', '2026-09-01T00:00:00Z'),
  ('r2', 'acct', 'b', 'two', 'b/two', '第二个', 'TypeScript', '[]', 'https://github.com/b/two', 'active', '2026-09-02T00:00:00Z'),
  ('r3', 'acct', 'c', 'three', 'c/three', '已取消 Star', NULL, '[]', 'https://github.com/c/three', 'removed', '2026-09-03T00:00:00Z');
INSERT INTO repo_ai_documents(repo_id, summary_zh, readme_zh, keywords_json, suggested_tags_json, model, prompt_version, source_hash, generated_at) VALUES
  ('r1', '这是第一个仓库的摘要', '', '[]', '[]', 'test', 'v1', 'hash', '2026-09-01T00:00:00Z');
INSERT INTO inbox_items(id, account_id, original_url, normalized_url, item_type) VALUES
  ('i1', 'acct', 'https://example.com/a', 'https://example.com/a', 'webpage');
INSERT INTO ai_task_runs(id, account_id, task_type, status) VALUES ('run1', 'acct', 'batch_generate_ai_documents', 'failed');
INSERT INTO ai_task_items(id, run_id, repository_id, full_name, status, reason) VALUES
  ('t1', 'run1', 'r1', 'a/one', 'failed', '应用已退出，任务中断，可重试。'),
  ('t2', 'run1', 'r2', 'b/two', 'failed', '模型输出不是可解析的 JSON');
",
            )
            .expect("夹具数据应能写入");
    }

    fn table_counts(path: &Path) -> std::collections::BTreeMap<String, i64> {
        let connection = Connection::open(path).expect("应能打开测试库");
        let names: Vec<String> = {
            let mut statement = connection
                .prepare(
                    "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
                )
                .expect("表清单应可读取");
            statement
                .query_map([], |row| row.get(0))
                .expect("表清单应可遍历")
                .map(|name| name.expect("表名应可读取"))
                .collect()
        };
        names
            .into_iter()
            .map(|name| {
                let count: i64 = connection
                    .query_row(&format!("SELECT COUNT(*) FROM \"{name}\""), [], |row| {
                        row.get(0)
                    })
                    .expect("计数应成功");
                (name, count)
            })
            .collect()
    }

    #[test]
    fn synthetic_018_database_only_appends_newer_migrations_and_keeps_every_row() {
        let path = temp_db("fixture-018");
        build_018_fixture(&path);
        let before = table_counts(&path);
        assert_eq!(before["repositories"], 3);
        assert_eq!(before["ai_task_items"], 2);

        let report = migrate_database(&path).expect("018 库应只追加更新的迁移");
        let expected: Vec<String> = MIGRATIONS
            .iter()
            .filter(|migration| migration.version > "018")
            .map(|migration| format!("{} {}", migration.version, migration.name))
            .collect();
        assert_eq!(report.applied, expected);
        assert!(report.backup_path.is_some(), "有数据的库迁移前必须先备份");

        let after = table_counts(&path);
        for (table, count) in &before {
            // 版本记录表本来就会随迁移增加，下面单独核对
            if table == "schema_migrations" {
                continue;
            }
            assert_eq!(
                after.get(table),
                Some(count),
                "迁移不能改动已有表 {table} 的行数"
            );
        }
        assert_eq!(
            after["schema_migrations"],
            before["schema_migrations"] + report.applied.len() as i64
        );
        // 025 把旧失败项按仓库转成待重试任务：中断的、JSON 出错的各一条
        assert_eq!(after["ai_jobs"], 2);
        assert_eq!(
            count_query(
                &path,
                "SELECT COUNT(*) FROM ai_jobs WHERE error_kind = 'interrupted' AND status = 'queued'"
            ),
            1
        );
        assert_eq!(
            count_query(
                &path,
                "SELECT COUNT(*) FROM ai_jobs WHERE error_kind = 'bad_json'"
            ),
            1
        );

        // 再启动一次：没有新迁移，不应再生成备份
        let again = migrate_database(&path).expect("第二次启动应直接通过");
        assert!(again.applied.is_empty() && again.backup_path.is_none());
    }

    fn license_columns(path: &Path) -> Vec<(String, String, i64, Option<String>)> {
        let connection = Connection::open(path).expect("应能打开测试库");
        let mut statement = connection
            .prepare("PRAGMA table_info(repositories)")
            .expect("应能读取表结构");
        statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            })
            .expect("应能遍历列")
            .map(|row| row.expect("应能读取列"))
            .filter(|column| column.0 == "license_spdx" || column.0 == "license_name")
            .collect()
    }

    #[test]
    fn fresh_database_has_nullable_license_columns_without_defaults() {
        let path = temp_db("license-fresh");
        let report = migrate_database(&path).expect("空库应能迁到 032");
        assert!(report.applied.iter().any(|item| item == "032 repo_license"));
        assert!(report.applied.iter().any(|item| item == "033 inbox_fetch"));
        assert!(report.applied.iter().any(|item| item == "034 inbox_repos"));
        assert!(report.applied.iter().any(|item| item == "035 readme_basis"));
        assert!(report
            .applied
            .iter()
            .any(|item| item == "036 solve_rerank_cache"));
        assert!(report
            .applied
            .iter()
            .any(|item| item == "037 ai_job_spend_authorization"));
        assert!(report
            .applied
            .iter()
            .any(|item| item == "039 discover_feeds"));
        assert_eq!(latest_migration().version, "046");
        assert_eq!(latest_migration().name, "discover_saved_channels");
        let columns = license_columns(&path);
        assert_eq!(columns.len(), 2);
        for name in ["license_spdx", "license_name"] {
            let column = columns
                .iter()
                .find(|column| column.0 == name)
                .unwrap_or_else(|| panic!("缺少列 {name}"));
            assert_eq!(column.1.to_ascii_uppercase(), "TEXT", "{name}");
            assert_eq!(column.2, 0, "{name} 应可空");
            assert!(column.3.is_none(), "{name} 不应有默认值");
        }
    }

    #[test]
    fn upgrade_from_031_keeps_rows_and_leaves_license_null() {
        let path = temp_db("license-upgrade");
        {
            let mut connection = Connection::open(&path).expect("应能创建 031 夹具");
            connection
                .execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "031")
            {
                apply_one(&mut connection, migration).expect("夹具迁移应成功");
            }
            connection
                .execute_batch(
                    "
INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test');
INSERT INTO repositories(id, account_id, owner, name, full_name, topics_json, html_url, sync_status, starred_at) VALUES
  ('r1', 'acct', 'a', 'one', 'a/one', '[]', 'https://github.com/a/one', 'active', '2026-09-01T00:00:00Z'),
  ('r2', 'acct', 'b', 'two', 'b/two', '[]', 'https://github.com/b/two', 'active', '2026-09-02T00:00:00Z');
",
                )
                .expect("夹具数据应能写入");
            assert!(license_columns(&path).is_empty(), "031 的库还没有许可证列");
            assert_eq!(count_query(&path, "SELECT COUNT(*) FROM repositories"), 2);
        }

        let report = migrate_database(&path).expect("031 库应能升到 046");
        assert_eq!(
            report.applied,
            vec![
                "032 repo_license".to_owned(),
                "033 inbox_fetch".to_owned(),
                "034 inbox_repos".to_owned(),
                "035 readme_basis".to_owned(),
                "036 solve_rerank_cache".to_owned(),
                "037 ai_job_spend_authorization".to_owned(),
                "038 repo_archived".to_owned(),
                "039 discover_feeds".to_owned(),
                "040 capture_sources_v2".to_owned(),
                "041 capture_reconcile_v2".to_owned(),
                "042 local_captures".to_owned(),
                "043 local_project_identity".to_owned(),
                "044 spend_scope_ledger".to_owned(),
                "045 reading_translation_cache".to_owned(),
                "046 discover_saved_channels".to_owned(),
            ]
        );
        assert_eq!(count_query(&path, "SELECT COUNT(*) FROM repositories"), 2);
        assert_eq!(
            count_query(
                &path,
                "SELECT COUNT(*) FROM repositories WHERE license_spdx IS NULL AND license_name IS NULL"
            ),
            2
        );
        let connection = Connection::open(&path).expect("应能打开升级后的库");
        let full_name: String = connection
            .query_row(
                "SELECT full_name FROM repositories WHERE id = 'r1'",
                [],
                |row| row.get(0),
            )
            .expect("旧行应还在");
        assert_eq!(full_name, "a/one");
        drop(connection);
    }

    #[test]
    fn upgrade_from_032_adds_inbox_fetch_and_skips_existing_github() {
        let path = temp_db("inbox-fetch-032");
        {
            let mut connection = Connection::open(&path).expect("应能创建 032 夹具");
            connection
                .execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "032")
            {
                apply_one(&mut connection, migration).expect("夹具迁移应成功");
            }
            connection
                .execute_batch(
                    "
INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test');
INSERT INTO inbox_items(id, account_id, original_url, normalized_url, title, item_type, user_note, status, source_context, raw_excerpt) VALUES
  ('g1', 'acct', 'https://github.com/a/b', 'https://github.com/a/b', 'a/b', 'github_repository', '备注', 'ready', '群聊', '原话'),
  ('w1', 'acct', 'https://example.com/a', 'https://example.com/a', 'https://example.com/a', 'webpage', '网页备注', 'pending', '群聊', '网页原话');
",
                )
                .expect("夹具数据应能写入");
            let columns = inbox_fetch_columns(&path);
            assert!(columns.is_empty(), "032 的库还没有读取列");
        }

        let report = migrate_database(&path).expect("032 库应能升到 035");
        assert_eq!(
            report.applied,
            vec![
                "033 inbox_fetch".to_owned(),
                "034 inbox_repos".to_owned(),
                "035 readme_basis".to_owned(),
                "036 solve_rerank_cache".to_owned(),
                "037 ai_job_spend_authorization".to_owned(),
                "038 repo_archived".to_owned(),
                "039 discover_feeds".to_owned(),
                "040 capture_sources_v2".to_owned(),
                "041 capture_reconcile_v2".to_owned(),
                "042 local_captures".to_owned(),
                "043 local_project_identity".to_owned(),
                "044 spend_scope_ledger".to_owned(),
                "045 reading_translation_cache".to_owned(),
                "046 discover_saved_channels".to_owned(),
            ]
        );
        assert_eq!(latest_migration().version, "046");
        assert_eq!(latest_migration().name, "discover_saved_channels");
        assert!(MIGRATIONS
            .iter()
            .any(|migration| migration.version == "033" && migration.name == "inbox_fetch"));
        let columns = inbox_fetch_columns(&path);
        for name in [
            "fetch_status",
            "fetch_error",
            "fetched_at",
            "page_author",
            "page_excerpt",
        ] {
            assert!(columns.iter().any(|column| column == name), "缺少列 {name}");
        }

        let connection = Connection::open(&path).expect("应能打开升级后的库");
        let github: (String, String, String, String, String) = connection
            .query_row(
                "SELECT fetch_status, fetch_error, title, user_note, raw_excerpt FROM inbox_items WHERE id = 'g1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
            )
            .expect("旧的仓库条目应还在");
        assert_eq!(github.0, "skipped");
        assert_eq!(github.1, "");
        assert_eq!(github.2, "a/b");
        assert_eq!(github.3, "备注");
        assert_eq!(github.4, "原话");
        let webpage: (String, String, String) = connection
            .query_row(
                "SELECT fetch_status, fetch_error, ifnull(fetched_at, '') FROM inbox_items WHERE id = 'w1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("旧的网页条目应还在");
        assert_eq!(webpage.0, "pending");
        assert_eq!(webpage.1, "");
        assert_eq!(webpage.2, "");
        let page_repos: String = connection
            .query_row(
                "SELECT page_repos FROM inbox_items WHERE id = 'w1'",
                [],
                |row| row.get(0),
            )
            .expect("旧网页应有 page_repos");
        assert_eq!(page_repos, "[]");
        let rejected = connection.execute(
            "UPDATE inbox_items SET fetch_status = 'nope' WHERE id = 'w1'",
            [],
        );
        assert!(rejected.is_err(), "读取状态只能是规定的四个值");
        drop(connection);

        let again = migrate_database(&path).expect("第二次迁移应幂等");
        assert!(again.applied.is_empty());
        assert_eq!(
            count_query(
                &path,
                "SELECT COUNT(*) FROM inbox_items WHERE id = 'g1' AND fetch_status = 'skipped'"
            ),
            1
        );
    }

    #[test]
    fn upgrade_from_033_adds_empty_page_repos() {
        let path = temp_db("inbox-repos-033");
        {
            let mut connection = Connection::open(&path).expect("应能创建 033 夹具");
            connection
                .execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "033")
            {
                apply_one(&mut connection, migration).expect("夹具迁移应成功");
            }
            connection
                .execute_batch(
                    "
INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test');
INSERT INTO inbox_items(id, account_id, original_url, normalized_url, title, item_type, user_note, status, source_context, raw_excerpt, fetch_status) VALUES
  ('g1', 'acct', 'https://github.com/a/b', 'https://github.com/a/b', 'a/b', 'github_repository', '备注', 'ready', '群聊', '原话', 'skipped'),
  ('w1', 'acct', 'https://mp.weixin.qq.com/s/a', 'https://mp.weixin.qq.com/s/a', '一篇文章', 'webpage', '网页备注', 'pending', '群聊', '网页原话', 'done');
",
                )
                .expect("夹具数据应能写入");
            let columns: Vec<String> = {
                let mut statement = connection
                    .prepare("PRAGMA table_info(inbox_items)")
                    .expect("应能读取表结构");
                statement
                    .query_map([], |row| row.get::<_, String>(1))
                    .expect("应能遍历列")
                    .map(|row| row.expect("应能读取列名"))
                    .collect()
            };
            assert!(
                !columns.iter().any(|name| name == "page_repos"),
                "033 的库还没有 page_repos"
            );
        }

        let report = migrate_database(&path).expect("033 库应能升到 036");
        assert_eq!(
            report.applied,
            vec![
                "034 inbox_repos".to_owned(),
                "035 readme_basis".to_owned(),
                "036 solve_rerank_cache".to_owned(),
                "037 ai_job_spend_authorization".to_owned(),
                "038 repo_archived".to_owned(),
                "039 discover_feeds".to_owned(),
                "040 capture_sources_v2".to_owned(),
                "041 capture_reconcile_v2".to_owned(),
                "042 local_captures".to_owned(),
                "043 local_project_identity".to_owned(),
                "044 spend_scope_ledger".to_owned(),
                "045 reading_translation_cache".to_owned(),
                "046 discover_saved_channels".to_owned(),
            ]
        );
        assert_eq!(latest_migration().version, "046");
        assert_eq!(latest_migration().name, "discover_saved_channels");
        assert!(MIGRATIONS
            .iter()
            .any(|migration| { migration.version == "034" && migration.name == "inbox_repos" }));

        let connection = Connection::open(&path).expect("应能打开升级后的库");
        let column: (String, i64, Option<String>) = connection
            .query_row(
                "SELECT type, \"notnull\", dflt_value FROM pragma_table_info('inbox_items') WHERE name = 'page_repos'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("应有 page_repos 列");
        assert_eq!(column.0.to_ascii_uppercase(), "TEXT");
        assert_eq!(column.1, 1, "page_repos 不可空");
        assert_eq!(column.2.as_deref(), Some("'[]'"));

        let kept: (String, String, String, String, String, String) = connection
            .query_row(
                "SELECT page_repos, fetch_status, title, user_note, source_context, raw_excerpt FROM inbox_items WHERE id = 'w1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
            )
            .expect("旧网页应还在");
        assert_eq!(kept.0, "[]");
        assert_eq!(kept.1, "done");
        assert_eq!(kept.2, "一篇文章");
        assert_eq!(kept.3, "网页备注");
        assert_eq!(kept.4, "群聊");
        assert_eq!(kept.5, "网页原话");
        let github: (String, String) = connection
            .query_row(
                "SELECT page_repos, fetch_status FROM inbox_items WHERE id = 'g1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("旧仓库条目应还在");
        assert_eq!(github.0, "[]");
        assert_eq!(github.1, "skipped");

        let fit = "x".repeat(8000);
        connection
            .execute(
                "UPDATE inbox_items SET page_repos = ?1 WHERE id = 'w1'",
                [fit],
            )
            .expect("8000 个字符应能写入");
        let too_long = "x".repeat(8001);
        let rejected = connection.execute(
            "UPDATE inbox_items SET page_repos = ?1 WHERE id = 'w1'",
            [too_long],
        );
        assert!(rejected.is_err(), "超过 8000 个字符必须被拒绝");
        drop(connection);

        let again = migrate_database(&path).expect("第二次迁移应幂等");
        assert!(again.applied.is_empty());
        assert_eq!(
            count_query(
                &path,
                "SELECT COUNT(*) FROM inbox_items WHERE id = 'w1' AND length(page_repos) = 8000"
            ),
            1
        );
    }

    #[test]
    fn upgrade_from_034_or_035_adds_solve_rerank_cache() {
        fn cache_table(path: &Path) -> i64 {
            count_query(
                path,
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'solve_rerank_cache'",
            )
        }

        let from_034 = temp_db("rerank-from-034");
        {
            let mut connection = Connection::open(&from_034).expect("应能创建 034 夹具");
            connection
                .execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "034")
            {
                apply_one(&mut connection, migration).expect("夹具迁移应成功");
            }
            assert_eq!(cache_table(&from_034), 0, "034 的库还没有精选缓存");
        }
        let report_034 = migrate_database(&from_034).expect("034 库应能升到 036");
        assert_eq!(
            report_034.applied,
            vec![
                "035 readme_basis".to_owned(),
                "036 solve_rerank_cache".to_owned(),
                "037 ai_job_spend_authorization".to_owned(),
                "038 repo_archived".to_owned(),
                "039 discover_feeds".to_owned(),
                "040 capture_sources_v2".to_owned(),
                "041 capture_reconcile_v2".to_owned(),
                "042 local_captures".to_owned(),
                "043 local_project_identity".to_owned(),
                "044 spend_scope_ledger".to_owned(),
                "045 reading_translation_cache".to_owned(),
                "046 discover_saved_channels".to_owned(),
            ]
        );
        assert_eq!(cache_table(&from_034), 1);
        assert_eq!(latest_migration().version, "046");
        assert_eq!(latest_migration().name, "discover_saved_channels");
        let connection = Connection::open(&from_034).expect("应能打开升级后的库");
        connection
            .execute(
                "INSERT INTO solve_rerank_cache(cache_key, result_json) VALUES ('k', '{}')",
                [],
            )
            .expect("应能写入精选缓存");
        drop(connection);
        let again = migrate_database(&from_034).expect("第二次迁移应幂等");
        assert!(again.applied.is_empty());
        assert_eq!(
            count_query(&from_034, "SELECT COUNT(*) FROM solve_rerank_cache"),
            1
        );

        // 卡 29 会占用 035。这里模拟「库里已经记了 035、本分支还没有那份 SQL」也能补上 036。
        let from_035 = temp_db("rerank-from-035");
        {
            let mut connection = Connection::open(&from_035).expect("应能创建 035 夹具");
            connection
                .execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "034")
            {
                apply_one(&mut connection, migration).expect("夹具迁移应成功");
            }
            connection
                .execute(
                    "INSERT INTO schema_migrations(version, name) VALUES ('035', 'readme_basis')",
                    [],
                )
                .expect("应能记上 035");
        }
        let report_035 = migrate_database(&from_035).expect("035 库应能升到 046");
        assert_eq!(
            report_035.applied,
            vec![
                "036 solve_rerank_cache".to_owned(),
                "037 ai_job_spend_authorization".to_owned(),
                "038 repo_archived".to_owned(),
                "039 discover_feeds".to_owned(),
                "040 capture_sources_v2".to_owned(),
                "041 capture_reconcile_v2".to_owned(),
                "042 local_captures".to_owned(),
                "043 local_project_identity".to_owned(),
                "044 spend_scope_ledger".to_owned(),
                "045 reading_translation_cache".to_owned(),
                "046 discover_saved_channels".to_owned(),
            ]
        );
        assert_eq!(cache_table(&from_035), 1);
        let version: String = Connection::open(&from_035)
            .expect("应能打开 035 升级后的库")
            .query_row(
                "SELECT version FROM schema_migrations ORDER BY version DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .expect("应能读到最新迁移");
        assert_eq!(version, "046");
    }

    #[test]
    fn upgrade_from_036_adds_nullable_spend_authorization() {
        let path = temp_db("spend-auth-036");
        {
            let mut connection = Connection::open(&path).expect("应能创建 036 夹具");
            connection
                .execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "036")
            {
                apply_one(&mut connection, migration).expect("夹具迁移应成功");
            }
            connection
                .execute(
                    "INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test')",
                    [],
                )
                .expect("账号应能写入");
            connection
                .execute(
                    "INSERT INTO ai_jobs(id, account_id, job_type, target_type, target_id, status)
                     VALUES ('old', 'acct', 'repo_card', 'repository', 'old', 'queued')",
                    [],
                )
                .expect("旧任务应能写入");
            let columns: Vec<String> = {
                let mut statement = connection
                    .prepare("PRAGMA table_info(ai_jobs)")
                    .expect("应能读取表结构");
                statement
                    .query_map([], |row| row.get::<_, String>(1))
                    .expect("应能遍历列")
                    .map(|row| row.expect("应能读取列名"))
                    .collect()
            };
            assert!(
                !columns.iter().any(|name| name == "spend_authorized_until"),
                "036 的库还没有授权列"
            );
        }

        let report = migrate_database(&path).expect("036 库应能升到 046");
        assert_eq!(
            report.applied,
            vec![
                "037 ai_job_spend_authorization".to_owned(),
                "038 repo_archived".to_owned(),
                "039 discover_feeds".to_owned(),
                "040 capture_sources_v2".to_owned(),
                "041 capture_reconcile_v2".to_owned(),
                "042 local_captures".to_owned(),
                "043 local_project_identity".to_owned(),
                "044 spend_scope_ledger".to_owned(),
                "045 reading_translation_cache".to_owned(),
                "046 discover_saved_channels".to_owned(),
            ]
        );
        assert_eq!(latest_migration().version, "046");
        assert_eq!(latest_migration().name, "discover_saved_channels");
        assert!(MIGRATIONS.iter().any(|migration| {
            migration.version == "037" && migration.name == "ai_job_spend_authorization"
        }));

        let connection = Connection::open(&path).expect("应能打开升级后的库");
        let column: (String, i64, Option<String>) = connection
            .query_row(
                "SELECT type, \"notnull\", dflt_value FROM pragma_table_info('ai_jobs') WHERE name = 'spend_authorized_until'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("应能读到新列");
        assert_eq!(column.0.to_ascii_uppercase(), "TEXT");
        assert_eq!(column.1, 0, "授权列应可空");
        assert!(column.2.is_none(), "授权列不应有默认值");
        let until: Option<String> = connection
            .query_row(
                "SELECT spend_authorized_until FROM ai_jobs WHERE id = 'old'",
                [],
                |row| row.get(0),
            )
            .expect("旧行应还在");
        assert!(until.is_none(), "已有行的授权必须是 NULL");
        drop(connection);
    }

    #[test]
    fn upgrade_from_037_adds_repo_archived() {
        let path = temp_db("repo-archived-037");
        let snapshot_sql = "
SELECT
  id || '|' || account_id || '|' || owner || '|' || name || '|' || full_name || '|' ||
  ifnull(description, '<null>') || '|' || ifnull(language, '<null>') || '|' || topics_json || '|' ||
  html_url || '|' || stars_count || '|' || forks_count || '|' || starred_at || '|' ||
  ifnull(pushed_at, '<null>') || '|' || sync_status || '|' ||
  ifnull(license_spdx, '<null>') || '|' || ifnull(license_name, '<null>')
FROM repositories WHERE id = 'r1'
";
        let snapshot = {
            let mut connection = Connection::open(&path).expect("应能创建 037 夹具");
            connection
                .execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "037")
            {
                apply_one(&mut connection, migration).expect("夹具迁移应成功");
            }
            connection
                .execute_batch(
                    "
INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test');
INSERT INTO repositories(
  id, account_id, owner, name, full_name, description, language, topics_json,
  html_url, stars_count, forks_count, starred_at, pushed_at, sync_status,
  license_spdx, license_name
) VALUES (
  'r1', 'acct', 'octo', 'one', 'octo/one', '说明原文', 'Rust', '[\"cli\"]',
  'https://github.com/octo/one', 42, 3, '2026-09-01T00:00:00Z', '2026-08-01T00:00:00Z', 'active',
  'MIT', 'MIT License'
);
",
                )
                .expect("夹具数据应能写入");
            let has_archived: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('repositories') WHERE name = 'archived'",
                    [],
                    |row| row.get(0),
                )
                .expect("应能读表结构");
            assert_eq!(has_archived, 0, "037 的库还没有 archived");
            let before: String = connection
                .query_row(snapshot_sql, [], |row| row.get(0))
                .expect("应能读升级前的仓库");
            before
        };

        let report = migrate_database(&path).expect("037 库应能升到 046");
        assert_eq!(
            report.applied,
            vec![
                "038 repo_archived".to_owned(),
                "039 discover_feeds".to_owned(),
                "040 capture_sources_v2".to_owned(),
                "041 capture_reconcile_v2".to_owned(),
                "042 local_captures".to_owned(),
                "043 local_project_identity".to_owned(),
                "044 spend_scope_ledger".to_owned(),
                "045 reading_translation_cache".to_owned(),
                "046 discover_saved_channels".to_owned(),
            ]
        );
        assert!(
            report
                .backup_path
                .as_ref()
                .is_some_and(|backup| backup.exists()),
            "有数据的库迁移前必须先备份"
        );
        assert_eq!(latest_migration().version, "046");
        assert_eq!(latest_migration().name, "discover_saved_channels");

        let connection = Connection::open(&path).expect("应能打开升级后的库");
        let column: (String, i64, Option<String>) = connection
            .query_row(
                "SELECT type, \"notnull\", dflt_value FROM pragma_table_info('repositories') WHERE name = 'archived'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("应能读到 archived");
        assert_eq!(column.0.to_ascii_uppercase(), "INTEGER");
        assert_eq!(column.1, 0, "archived 应可空");
        assert!(column.2.is_none(), "archived 不应有默认值");
        let after: String = connection
            .query_row(snapshot_sql, [], |row| row.get(0))
            .expect("旧行应还在");
        assert_eq!(after, snapshot, "除新增 archived 外，原有列一个字都不能变");
        let archived: Option<i64> = connection
            .query_row(
                "SELECT archived FROM repositories WHERE id = 'r1'",
                [],
                |row| row.get(0),
            )
            .expect("应能读 archived");
        assert!(archived.is_none(), "还没同步过的旧行必须是 NULL");
        let integrity: String = connection
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .expect("应能做完整性检查");
        assert_eq!(integrity, "ok");
        drop(connection);
    }

    fn inbox_fetch_columns(path: &Path) -> Vec<String> {
        let connection = Connection::open(path).expect("应能打开测试库");
        let mut statement = connection
            .prepare("PRAGMA table_info(inbox_items)")
            .expect("应能读取表结构");
        statement
            .query_map([], |row| row.get::<_, String>(1))
            .expect("应能遍历列")
            .map(|row| row.expect("应能读取列名"))
            .filter(|name| {
                matches!(
                    name.as_str(),
                    "fetch_status" | "fetch_error" | "fetched_at" | "page_author" | "page_excerpt"
                )
            })
            .collect()
    }

    #[test]
    fn upgrade_from_034_backfills_readme_hash_only_when_readme_is_not_newer() {
        let path = temp_db("readme-basis-034");
        {
            let mut connection = Connection::open(&path).expect("应能创建 034 夹具");
            connection
                .execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "034")
            {
                apply_one(&mut connection, migration).expect("夹具迁移应成功");
            }
            connection
                .execute_batch(
                    "
INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test');
INSERT INTO repositories(id, account_id, owner, name, full_name, topics_json, html_url, sync_status, starred_at) VALUES
  ('early', 'acct', 'a', 'early', 'a/early', '[]', 'https://github.com/a/early', 'active', '2026-01-01T00:00:00Z'),
  ('same', 'acct', 'a', 'same', 'a/same', '[]', 'https://github.com/a/same', 'active', '2026-01-02T00:00:00Z'),
  ('late', 'acct', 'a', 'late', 'a/late', '[]', 'https://github.com/a/late', 'active', '2026-01-03T00:00:00Z'),
  ('empty', 'acct', 'a', 'empty', 'a/empty', '[]', 'https://github.com/a/empty', 'active', '2026-01-04T00:00:00Z'),
  ('nocard', 'acct', 'a', 'nocard', 'a/nocard', '[]', 'https://github.com/a/nocard', 'active', '2026-01-05T00:00:00Z');
INSERT INTO repo_readmes(repo_id, raw_markdown, content_hash, source_path, fetched_at) VALUES
  ('early', '早于卡的说明', 'hash-early', 'README.md', '2026-05-01T00:00:00Z'),
  ('same', '同一时刻的说明', 'hash-same', 'README.md', '2026-06-01T00:00:00Z'),
  ('late', '晚于卡的说明', 'hash-late', 'README.md', '2026-08-01T00:00:00Z'),
  ('empty', '空卡不该回填', 'hash-empty', 'README.md', '2026-01-01T00:00:00Z'),
  ('nocard', '没有卡', 'hash-nocard', 'README.md', '2026-01-01T00:00:00Z');
INSERT INTO repo_ai_documents(repo_id, summary_zh, model, prompt_version, source_hash, generated_at, card_json) VALUES
  ('early', '早', 'm', 'card-v2', 's', '2026-06-01T00:00:00Z', '{\"review_status\":\"suggested\"}'),
  ('same', '同时', 'm', 'card-v2', 's', '2026-06-01T00:00:00Z', '{\"review_status\":\"suggested\"}'),
  ('late', '晚', 'm', 'card-v2', 's', '2026-06-01T00:00:00Z', '{\"review_status\":\"suggested\"}'),
  ('empty', '空', 'm', 'card-v2', 's', '2026-06-01T00:00:00Z', '');
",
                )
                .expect("夹具数据应能写入");
            let columns: Vec<String> = {
                let mut statement = connection
                    .prepare("PRAGMA table_info(repo_ai_documents)")
                    .expect("应能读取表结构");
                statement
                    .query_map([], |row| row.get::<_, String>(1))
                    .expect("应能遍历列")
                    .map(|row| row.expect("应能读取列名"))
                    .collect()
            };
            assert!(
                !columns.iter().any(|name| name == "readme_hash"),
                "034 的库还没有 readme_hash"
            );
            assert!(
                !columns.iter().any(|name| name == "readme_basis"),
                "034 的库还没有 readme_basis"
            );
        }

        let report = migrate_database(&path).expect("034 库应能升到 036");
        assert_eq!(
            report.applied,
            vec![
                "035 readme_basis".to_owned(),
                "036 solve_rerank_cache".to_owned(),
                "037 ai_job_spend_authorization".to_owned(),
                "038 repo_archived".to_owned(),
                "039 discover_feeds".to_owned(),
                "040 capture_sources_v2".to_owned(),
                "041 capture_reconcile_v2".to_owned(),
                "042 local_captures".to_owned(),
                "043 local_project_identity".to_owned(),
                "044 spend_scope_ledger".to_owned(),
                "045 reading_translation_cache".to_owned(),
                "046 discover_saved_channels".to_owned(),
            ]
        );
        assert_eq!(latest_migration().version, "046");
        assert_eq!(latest_migration().name, "discover_saved_channels");
        assert!(MIGRATIONS
            .iter()
            .any(|migration| { migration.version == "035" && migration.name == "readme_basis" }));

        let connection = Connection::open(&path).expect("应能打开升级后的库");
        let hash_of = |id: &str| -> Option<String> {
            connection
                .query_row(
                    "SELECT readme_hash FROM repo_ai_documents WHERE repo_id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .expect("理解卡应还在")
        };
        let basis_of = |id: &str| -> Option<String> {
            connection
                .query_row(
                    "SELECT readme_basis FROM repo_ai_documents WHERE repo_id = ?1",
                    [id],
                    |row| row.get(0),
                )
                .expect("理解卡应还在")
        };
        assert_eq!(hash_of("early").as_deref(), Some("hash-early"));
        assert_eq!(hash_of("same").as_deref(), Some("hash-same"));
        assert!(
            hash_of("late").is_none(),
            "README 晚于卡，不能当成这张卡读过它"
        );
        assert!(hash_of("empty").is_none(), "空卡不算有理解卡，不回填");
        assert!(basis_of("early").is_none(), "摘录回填不了，留给后面惰性补");
        assert!(basis_of("late").is_none());
        let nocard: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM repo_ai_documents WHERE repo_id = 'nocard'",
                [],
                |row| row.get(0),
            )
            .expect("应能计数");
        assert_eq!(nocard, 0, "没有卡的仓库不该被迁出一行");
        let summary: String = connection
            .query_row(
                "SELECT summary_zh FROM repo_ai_documents WHERE repo_id = 'late'",
                [],
                |row| row.get(0),
            )
            .expect("旧卡应还在");
        assert_eq!(summary, "晚");
        drop(connection);

        let again = migrate_database(&path).expect("第二次迁移应幂等");
        assert!(again.applied.is_empty());
    }

    #[test]
    fn upgrade_from_038_adds_discover_feeds() {
        let path = temp_db("discover-feeds-038");
        {
            let mut connection = Connection::open(&path).expect("应能创建 038 夹具");
            connection
                .execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "038")
            {
                apply_one(&mut connection, migration).expect("夹具迁移应成功");
            }
            connection
                .execute(
                    "INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test')",
                    [],
                )
                .expect("应能写入测试账号");
        }

        let report = migrate_database(&path).expect("038 库应能升到 046");
        assert_eq!(
            report.applied,
            vec![
                "039 discover_feeds".to_owned(),
                "040 capture_sources_v2".to_owned(),
                "041 capture_reconcile_v2".to_owned(),
                "042 local_captures".to_owned(),
                "043 local_project_identity".to_owned(),
                "044 spend_scope_ledger".to_owned(),
                "045 reading_translation_cache".to_owned(),
                "046 discover_saved_channels".to_owned(),
            ]
        );
        assert!(
            report
                .backup_path
                .as_ref()
                .is_some_and(|backup| backup.exists()),
            "有数据的库迁移前必须先备份"
        );
        for table in ["discover_feed_items", "discover_feed_runs"] {
            assert_eq!(
                count_query(
                    &path,
                    &format!(
                        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = '{table}'"
                    )
                ),
                1,
                "{table}"
            );
        }

        let again = migrate_database(&path).expect("第二次迁移应幂等");
        assert!(again.applied.is_empty());
    }

    #[test]
    fn upgrade_from_039_preserves_an_existing_x_capture() {
        let path = temp_db("capture-sources-039");
        {
            let mut connection = Connection::open(&path).unwrap();
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "039")
            {
                apply_one(&mut connection, migration).unwrap();
            }
            connection.execute_batch(
                "INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test');
                 INSERT INTO inbox_items(id, account_id, original_url, normalized_url, title,
                    item_type, source_platform, source_context, user_note, fetch_status, raw_excerpt)
                 VALUES ('post', 'acct', 'https://twitter.com/test/status/123', 'https://x.com/test/status/123',
                    '旧帖子', 'webpage', 'x', '原来的出处', '保留的笔记', 'failed', '原来的摘录');"
            ).unwrap();
        }
        let report = migrate_database(&path).unwrap();
        assert_eq!(
            report.applied,
            [
                "040 capture_sources_v2",
                "041 capture_reconcile_v2",
                "042 local_captures",
                "043 local_project_identity",
                "044 spend_scope_ledger",
                "045 reading_translation_cache",
                "046 discover_saved_channels"
            ]
        );
        assert!(report
            .backup_path
            .as_ref()
            .is_some_and(|backup| backup.is_file()));
        let page = crate::inbox_view::list_inbox(&path, None, None, None).unwrap();
        assert_eq!(page.items.len(), 1);
        let post = &page.items[0];
        assert_eq!(post.id, "post");
        assert_eq!(post.title, "旧帖子");
        assert_eq!(post.user_note, "保留的笔记");
        assert_eq!(post.source_context, "原来的出处");
        assert_eq!(post.quote, "原来的摘录");
        assert!(post.can_open_source);
        assert!(!post.has_source_body);
        assert_eq!(post.fetch_status, "failed");
        assert!(migrate_database(&path).unwrap().applied.is_empty());
    }

    #[test]
    fn upgrade_from_040_keeps_local_notes_and_backfills_star_and_retention() {
        let path = temp_db("capture-inbox-star-040");
        {
            let mut connection = Connection::open(&path).unwrap();
            for migration in MIGRATIONS
                .iter()
                .filter(|migration| migration.version <= "040")
            {
                apply_one(&mut connection, migration).unwrap();
            }
            connection.execute_batch(
                "INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test');
                 INSERT INTO repositories(id, account_id, owner, name, full_name, html_url, starred_at, sync_status)
                 VALUES ('acct:42', 'acct', 'fox', 'remote', 'fox/remote', 'https://github.com/fox/remote', '2026-10-01', 'active'),
                        ('acct:43', 'acct', 'fox', 'gone', 'fox/gone', 'https://github.com/fox/gone', '2026-10-01', 'removed'),
                        ('imported:abc', 'acct', 'fox', 'local', 'fox/local', 'https://github.com/fox/local', '2026-10-01', 'active');
                 INSERT INTO annotations(repo_id, account_id, note_md) VALUES ('imported:abc', 'acct', '原有备注');"
            ).unwrap();
        }
        let report = migrate_database(&path).unwrap();
        assert_eq!(
            report.applied,
            [
                "041 capture_reconcile_v2",
                "042 local_captures",
                "043 local_project_identity",
                "044 spend_scope_ledger",
                "045 reading_translation_cache",
                "046 discover_saved_channels"
            ]
        );
        assert!(report
            .backup_path
            .as_ref()
            .is_some_and(|backup| backup.is_file()));
        let connection = Connection::open(&path).unwrap();
        let read = |id: &str| {
            connection
                .query_row(
                    "SELECT github_repository_id, github_starred, retained_locally, sync_status
                 FROM repositories WHERE id = ?1",
                    [id],
                    |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get::<_, bool>(1)?,
                            row.get::<_, bool>(2)?,
                            row.get::<_, String>(3)?,
                        ))
                    },
                )
                .unwrap()
        };
        assert_eq!(
            read("acct:42"),
            (Some("42".to_owned()), true, false, "active".to_owned())
        );
        assert_eq!(
            read("acct:43"),
            (Some("43".to_owned()), false, false, "removed".to_owned())
        );
        assert_eq!(
            read("imported:abc"),
            (None, false, true, "active".to_owned())
        );
        let note: String = connection
            .query_row(
                "SELECT note_md FROM annotations WHERE repo_id = 'imported:abc'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(note, "原有备注");
        drop(connection);
        assert!(migrate_database(&path).unwrap().applied.is_empty());
    }

    #[test]
    #[ignore = "会写入 dev 库并生成迁移备份，只在 FOX_STARS_MIGRATE_DEV=1 时运行"]
    fn migrate_live_dev_database_when_explicitly_requested() {
        if std::env::var("FOX_STARS_MIGRATE_DEV").ok().as_deref() != Some("1") {
            panic!("拒绝迁移：未设置 FOX_STARS_MIGRATE_DEV=1");
        }
        let path = PathBuf::from(
            "/Users/fixture-user/Library/Application Support/com.foxwork.fox-stars-lab.dev/fox-stars-lab.sqlite3",
        );
        assert!(path.to_string_lossy().contains(".dev"));
        assert!(!path
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "com.foxwork.fox-stars-lab"));
        let before = (
            count_query(
                &path,
                "SELECT COUNT(*) FROM repositories WHERE sync_status = 'active'",
            ),
            count_query(&path, "SELECT COUNT(*) FROM repo_readmes"),
            count_query(&path, "SELECT COUNT(*) FROM repo_ai_documents"),
            count_query(&path, "SELECT COUNT(*) FROM repo_ai_citations"),
            count_query(&path, "SELECT COUNT(*) FROM inbox_items"),
            count_query(&path, "SELECT COUNT(*) FROM tools"),
        );
        let report = migrate_database(&path).expect("dev 库应能追加迁移");
        let after = (
            count_query(
                &path,
                "SELECT COUNT(*) FROM repositories WHERE sync_status = 'active'",
            ),
            count_query(&path, "SELECT COUNT(*) FROM repo_readmes"),
            count_query(&path, "SELECT COUNT(*) FROM repo_ai_documents"),
            count_query(&path, "SELECT COUNT(*) FROM repo_ai_citations"),
            count_query(&path, "SELECT COUNT(*) FROM inbox_items"),
            count_query(&path, "SELECT COUNT(*) FROM tools"),
        );
        assert_eq!(before, after);
        assert!(report
            .backup_path
            .as_ref()
            .is_some_and(|backup| backup.exists()));
        let version = count_query(
            &path,
            "SELECT MAX(CAST(version AS INTEGER)) FROM schema_migrations",
        );
        assert_eq!(version, 32);
    }

    #[test]
    #[ignore = "会写 dev 库的分类、建议卡和榜单，只在 FOX_STARS_REFRESH_DEV=1 时运行"]
    fn refresh_live_dev_knowledge_and_rankings() {
        if std::env::var("FOX_STARS_REFRESH_DEV").ok().as_deref() != Some("1") {
            panic!("拒绝：未设置 FOX_STARS_REFRESH_DEV=1");
        }
        let path = PathBuf::from(
            "/Users/fixture-user/Library/Application Support/com.foxwork.fox-stars-lab.dev/fox-stars-lab.sqlite3",
        );
        assert!(path.to_string_lossy().contains(".dev"));
        let seeded = crate::v2_ops::seed_taxonomy(&path).expect("分类种子");
        let classified = crate::v2_ops::rule_classify(&path).expect("规则分类");
        let cards = crate::v2_ops::import_summary_cards(&path).expect("旧摘要转卡");
        let queued = crate::v2_ops::enqueue_missing_cards(&path).expect("缺卡入队");
        crate::v2_ops::set_daily_budget(&path, 200_000).expect("预算");
        let rankings = crate::rankings_live::refresh_default_sources(&path).expect("榜单刷新");
        eprintln!("seeded={seeded} classified={classified} cards={cards} queued={queued} rankings={rankings}");
        assert!(!crate::v2_ops::source_enabled(&path, "github_trending_html").expect("trending"));
    }
}

#[cfg(test)]
mod collision {
    use super::*;
    #[test]
    fn foreign_capture_041_and_invalid_receipts_stop_without_rewriting_history() {
        for foreign in [true, false] {
            let dir = crate::test_scratch::Scratch::directory();
            let path = dir.join("test.db");
            let mut c = Connection::open(&path).unwrap();
            for m in MIGRATIONS.iter().filter(|m| m.version < "041") {
                apply_one(&mut c, m).unwrap();
            }
            if foreign {
                c.execute_batch(
                    r#"-- 对账记录 GitHub 的状态，资料库可见性还取决于用户是否明确留存。
ALTER TABLE repositories ADD COLUMN github_repository_id TEXT;
ALTER TABLE repositories ADD COLUMN github_starred INTEGER NOT NULL DEFAULT 1
  CHECK (github_starred IN (0, 1));
ALTER TABLE repositories ADD COLUMN retained_locally INTEGER NOT NULL DEFAULT 0
  CHECK (retained_locally IN (0, 1));

UPDATE repositories
SET github_repository_id = CASE
      WHEN substr(id, 1, length(account_id) + 1) = account_id || ':'
       AND length(substr(id, length(account_id) + 2)) > 0
       AND substr(id, length(account_id) + 2) NOT GLOB '*[^0-9]*'
      THEN substr(id, length(account_id) + 2)
    END,
    github_starred = (sync_status = 'active' AND id NOT LIKE 'imported:%'),
    retained_locally = (sync_status = 'active' AND id LIKE 'imported:%');
CREATE UNIQUE INDEX idx_repositories_github_identity
  ON repositories(account_id, github_repository_id);

-- 请求前先记录目标，以便在断网或重启后按同一个 GitHub ID 核对和继续。
ALTER TABLE inbox_items ADD COLUMN star_github_repository_id TEXT;
ALTER TABLE inbox_items ADD COLUMN star_import_error TEXT NOT NULL DEFAULT ''
  CHECK (length(star_import_error) <= 500);
CREATE INDEX idx_inbox_items_star_target
  ON inbox_items(account_id, star_github_repository_id);

CREATE TABLE capture_star_imports (
  account_id TEXT NOT NULL REFERENCES github_accounts(id) ON DELETE CASCADE,
  github_repository_id TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('pending', 'starred_pending_sync', 'follow_up', 'imported')),
  PRIMARY KEY (account_id, github_repository_id)
);

INSERT INTO schema_migrations(version, name) VALUES ('041', 'capture_inbox_star');
"#,
                )
                .unwrap();
            } else {
                c.execute_batch("INSERT INTO github_accounts(id,login,token_ref) VALUES('acct','fox','test');
                INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json) VALUES('legacy','acct','sync_stars','succeeded','stars-rename:v1:bad','{}');").unwrap();
            }
            drop(c);
            let before = std::fs::read(&path).unwrap();
            let error = migrate_database(&path).unwrap_err();
            assert!(error.contains("041"), "{error}");
            if foreign {
                assert_eq!(std::fs::read(&path).unwrap(), before);
            }
            let c = Connection::open(&path).unwrap();
            assert_eq!(
                c.query_row(
                    "SELECT count(*) FROM sqlite_master WHERE name='repository_renames'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                0
            );
            if !foreign {
                assert_eq!(
                    c.query_row("SELECT count(*) FROM jobs WHERE id='legacy'", [], |r| r
                        .get::<_, i64>(0))
                        .unwrap(),
                    1
                );
            }
            drop(c);
        }
    }
}

#[cfg(test)]
mod data_upgrade;
