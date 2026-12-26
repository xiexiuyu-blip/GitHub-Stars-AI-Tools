//! 对实际迁移、备份和启动恢复入口做配对验证，只操作本次创建的临时库。
use crate::{backup, db::migrations, jobs};
use backup::BackupKind;
use rusqlite::{types::Value, Connection, OpenFlags};
use std::{fs, path::Path};

mod exchange;

fn seed_history(db: &Path, version: u32) {
    let mut conn = Connection::open(db).unwrap();
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;")
        .unwrap();
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../packages/storage/migrations/fox");
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|f| f.extension().is_some_and(|ext| ext == "sql"))
        .collect();
    files.sort();
    let tx = conn.transaction().unwrap();
    for (n, file) in (1..=version).zip(files) {
        assert!(file
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with(&format!("{n:03}_")));
        tx.execute_batch(&fs::read_to_string(file).unwrap())
            .unwrap();
    }
    assert_eq!(
        tx.query_row("SELECT count(*) FROM schema_migrations", [], |r| r
            .get::<_, u32>(0))
            .unwrap(),
        version
    );
    tx.execute_batch(include_str!("win01_seed.sql")).unwrap();
    if version < 41 {
        tx.execute_batch(r#"INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
          VALUES ('rename','acct','sync_stars','succeeded','stars-rename:v1:42','{"released":{"acct:42":"fox/old"}}')"#).unwrap();
    } else {
        tx.execute_batch("INSERT INTO repository_renames VALUES('stars-rename:v1:42','acct','acct:42','fox/old');
            INSERT INTO capture_star_imports VALUES ('acct','42','imported');
            UPDATE inbox_items SET star_github_repository_id='42' WHERE id='post'").unwrap();
    }
    if version >= 40 {
        tx.execute_batch(r#"INSERT INTO capture_sources VALUES ('post','web','一篇推荐原文','["https://example.invalid/tool"]');
            INSERT INTO capture_source_links(source_id,target_url) VALUES ('post','https://example.invalid/tool');
            INSERT INTO capture_source_receipts VALUES ('acct','request','fixture-hash','post')"#).unwrap();
    }
    if version >= 42 {
        tx.execute_batch("INSERT INTO local_captures(id,title,body,source_url,platform,channel,note)
            VALUES ('l1','本机标题','不依赖账号的正文','https://example.invalid/local','web','paste','独立备注');
            INSERT INTO local_targets(id,kind,url,label) VALUES ('t1','项目','https://example.invalid/tool','工具');
            INSERT INTO local_origins VALUES ('l1','t1'); INSERT INTO local_receipts VALUES ('req','fixture-hash','l1');
            ").unwrap();
        if version >= 43 {
            tx.execute_batch(
                "UPDATE local_targets SET github_repository_id='42' WHERE id='t1';
                INSERT INTO local_project_urls VALUES ('l1','https://example.invalid/old')",
            )
            .unwrap();
        }
    }
    tx.commit().unwrap();
}

fn strings(conn: &Connection, sql: &str) -> Vec<String> {
    conn.prepare(sql)
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn tables(conn: &Connection) -> Vec<String> {
    strings(
        conn,
        "SELECT name FROM pragma_table_list WHERE schema='main' AND type IN ('table','virtual')
        AND name NOT GLOB 'sqlite_*' ORDER BY name",
    )
}

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn columns(conn: &Connection, table: &str) -> Vec<String> {
    conn.prepare(&format!("SELECT * FROM {} LIMIT 0", quoted(table)))
        .unwrap()
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn rows(conn: &Connection, table: &str, projection: &[String], filter: &str) -> Vec<Vec<Value>> {
    let order = (1..=projection.len())
        .map(|i| format!("{i} COLLATE BINARY"))
        .collect::<Vec<_>>()
        .join(",");
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {} FROM {} {filter} ORDER BY {order}",
            projection.join(","),
            quoted(table)
        ))
        .unwrap();
    stmt.query_map([], |r| (0..projection.len()).map(|i| r.get(i)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// 枚举本次旧版实际存在的每张业务表和每一列（含生成列），逐行比较 SQLite 类型和值。
/// 只显式建模迁移 041 的改名回执、追加的迁移行和恢复合同规定的两项消费授权差异。
fn compare(before: &Path, after: &Path, version: u32, upgrading: bool, revoked: bool) {
    let read = |p: &Path| Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let (a, b) = (read(before), read(after));
    for c in [&a, &b] {
        assert_eq!(strings(c, "PRAGMA integrity_check"), ["ok"]);
        assert!(!c
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap());
    }
    let old_tables = tables(&a);
    if !upgrading {
        assert_eq!(old_tables, tables(&b));
    }
    for table in old_tables {
        let old = columns(&a, &table);
        let new = columns(&b, &table);
        if upgrading {
            assert!(old.iter().all(|col| new.contains(col)), "{table} 缺少旧列");
        } else {
            assert_eq!(old, new, "{table} 列有变化");
        }
        let output = old.iter().map(|c| quoted(c)).collect::<Vec<_>>();
        let expected = old.iter().zip(&output).map(|(c,name)| match (revoked, table.as_str(), c.as_str()) {
            (true,"ai_jobs","spend_authorized_until") => "NULL".to_owned(),
            (true,"jobs","payload_json") => "CASE WHEN type='summarize' AND idempotency_key GLOB 'spend-batch:v1:*' THEN json_set(payload_json,'$.revokedByRestore',1) ELSE payload_json END".to_owned(),
            _ => name.clone(),
        }).collect::<Vec<_>>();
        let source_filter = if upgrading && version < 41 && table == "jobs" {
            "WHERE idempotency_key NOT GLOB 'stars-rename:v1:*'"
        } else {
            ""
        };
        let target_filter = if upgrading && table == "schema_migrations" {
            format!("WHERE version <= '{version:03}'")
        } else {
            String::new()
        };
        assert!(
            rows(&a, &table, &expected, source_filter) == rows(&b, &table, &output, &target_filter),
            "{version:03} / {table} 逐列比较不相等"
        );
    }
    if upgrading && version < 41 {
        assert_eq!(strings(&b,"SELECT receipt_id||':'||account_id||':'||repo_id||':'||old_name FROM repository_renames"),
            ["stars-rename:v1:42:acct:acct:42:fox/old"]);
        assert_eq!(strings(&b,"SELECT github_repository_id||':'||github_starred||':'||retained_locally FROM repositories"), ["42:1:0"]);
    }
}

fn exercise(version: u32) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp
        .path()
        .join("测 试 O'Brien")
        .join("com.foxwork.fox-stars-lab.verify");
    fs::create_dir_all(&dir).unwrap();
    let db = dir.join(super::super::SQLITE_DATABASE_FILE_NAME);
    let backups = dir.join("中文 备份");
    seed_history(&db, version);
    let old = backup::create_backup(&db, &backups, BackupKind::Manual).unwrap();
    let original = backups.join(&old.file_name);
    compare(&db, &original, version, false, false);

    let migration = migrations::migrate_database(&db).unwrap();
    assert_eq!(migration.applied.len(), (46 - version) as usize);
    if version == 46 {
        assert!(migration.backup_path.is_none());
    } else {
        compare(
            &original,
            &migration.backup_path.unwrap(),
            version,
            false,
            false,
        );
    }
    compare(&original, &db, version, version < 46, false);
    // 保存真实的覆盖前状态：与被恢复的旧快照行数相同、笔记与费用数不同。
    Connection::open(&db)
        .unwrap()
        .execute_batch(
            "BEGIN IMMEDIATE; UPDATE annotations SET note_md='升级后修改';
        UPDATE ai_jobs SET output_tokens=output_tokens+11 WHERE id='used'; COMMIT",
        )
        .unwrap();
    let preserved = backup::create_backup(&db, &backups, BackupKind::Manual).unwrap();
    let preserved = backups.join(preserved.file_name);
    compare(&db, &preserved, 46, false, false);
    let control = jobs::queue_control_path(&db);
    jobs::set_daily_budget(&control, 9000).unwrap();
    backup::request_restore(&dir, &backups, &old.file_name, 46).unwrap();
    let report = backup::apply_pending_restore(&dir, &backups, || {
        jobs::reset_spending_authorization(&control)?;
        backup::sync_authorization_file(&control)
    })
    .unwrap()
    .unwrap();
    assert!(report.ok);
    compare(
        &preserved,
        &backups.join(report.pre_restore_file_name.unwrap()),
        46,
        false,
        false,
    );
    compare(&original, &db, version, false, true);
    assert_eq!(jobs::read_control(&control).daily_budget_tokens, 0);
    let replay = migrations::migrate_database(&db).unwrap();
    assert_eq!(replay.applied.len(), (46 - version) as usize);
    compare(&original, &db, version, version < 46, true);
    assert_eq!(
        strings(
            &Connection::open(&db).unwrap(),
            "SELECT max(version) FROM schema_migrations"
        ),
        ["046"]
    );
    let again = migrations::migrate_database(&db).unwrap();
    assert!(again.applied.is_empty() && again.backup_path.is_none());
    assert!(
        backup::apply_pending_restore(&dir, &backups, || panic!("不能重复恢复"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn win01_039_to_044() {
    exercise(39);
}
#[test]
fn win01_040_to_044() {
    exercise(40);
}
#[test]
fn win01_041_to_044() {
    exercise(41);
}
#[test]
fn win01_042_to_044() {
    exercise(42);
}
#[test]
fn win01_043_to_044() {
    exercise(43);
}

#[test]
fn win01_sidecar_names_preserve_native_filename_bytes() {
    let name = crate::test_scratch::non_unicode_filename();
    assert!(name.to_str().is_none());
    let files = super::super::sqlite_database_files(Path::new(&name));
    let suffixes = ["", "-wal", "-shm", "-journal"];
    assert_eq!(files.len(), suffixes.len());
    for (file, suffix) in files.iter().zip(suffixes) {
        let mut expected = name.clone();
        expected.push(suffix);
        assert_eq!(file.as_os_str(), expected);
    }
}

#[test]
fn win01_044_to_045() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("preimage.db");
    seed_history(&db, 44);
    let old = backup::create_backup(&db, tmp.path(), BackupKind::Manual).unwrap();
    {
        let mut c = Connection::open(&db).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(include_str!(
            "../../../../../../packages/storage/migrations/fox/045_reading_translation_cache.sql"
        ))
        .unwrap();
        tx.commit().unwrap();
    }
    compare(&tmp.path().join(old.file_name), &db, 44, true, false);
    let c = Connection::open(&db).unwrap();
    assert_eq!(
        strings(&c, "SELECT max(version) FROM schema_migrations"),
        ["045"]
    );
    migrations::validate_restore(&c).unwrap();
    exercise(44);
}
#[test]
fn win01_045_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("reopen.db");
    seed_history(&db, 45);
    for _ in 0..2 {
        migrations::validate_restore(&Connection::open(&db).unwrap()).unwrap()
    }
    exercise(45);
}

#[test]
fn win01_045_to_046() {
    exercise(45);
}
#[test]
fn win01_046_reopen() {
    exercise(46);
}

#[test]
fn win01_044_to_046() {
    exercise(44);
}
