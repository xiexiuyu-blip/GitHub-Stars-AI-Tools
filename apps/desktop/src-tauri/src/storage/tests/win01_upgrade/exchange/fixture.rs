//! DATA-01.6 只在测试的临时目录读写，不启动应用或使用已登录身份。
use super::super::{compare, seed_history, strings};
use super::digest;
use crate::{
    backup,
    db::migrations,
    discover_channels::rules::Rules,
    discover_nl_search::Project,
    jobs,
    reading::{cache, prompts, scheduler::model, segments, source::Snapshot},
    storage::SQLITE_DATABASE_FILE_NAME,
};
use rusqlite::{Connection, OpenFlags};
use std::{fs, path::Path};

const NOTE: &str = r"试过，资料在 /样本/中文 笔记 和 D:\演练\试用 记录";
const CACHE: &str = r#"["离线说明"]"#;

fn reading_snapshot(c: &Connection) -> Snapshot {
    c.query_row(
        "SELECT * FROM reading_sources WHERE repo_id='42' AND source_kind='readme'",
        [],
        |row| {
            Ok(Snapshot {
                repo_id: row.get(0)?,
                full_name: row.get(1)?,
                source_kind: row.get(2)?,
                source_path: row.get(3)?,
                git_ref: row.get(4)?,
                revision: row.get(5)?,
                original_markdown: row.get(6)?,
                fetched_at: row.get(7)?,
                etag: row.get(8)?,
            })
        },
    )
    .unwrap()
}

// 通过实际分段和读取契约确认恢复后的缓存仍可命中，避免只验证行数。
fn check_cache(c: &Connection) {
    let snapshot = reading_snapshot(c);
    assert_eq!(snapshot.original_markdown, "# Offline guide");
    let layout = segments::parse(&snapshot);
    assert_eq!(layout.segments.len(), 1);
    let segment = &layout.segments[0];
    let raw = cache::get(c, &snapshot, &segment.hash).unwrap().unwrap();
    assert_eq!(raw, CACHE);
    let values: Vec<String> = serde_json::from_str(&raw).unwrap();
    assert!(model::checked(segment, &values).is_some());

    let (name, rules, items): (String, String, String) = c.query_row(
        "SELECT name,rules_json,items_json FROM discover_channels
         JOIN discover_channel_snapshots ON id=channel_id WHERE owner_key='local' AND rules_version=1",
        [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)),
    ).unwrap();
    assert_eq!(name, "离线工具");
    assert_eq!(
        serde_json::from_str::<Rules>(&rules).unwrap().language,
        "rust"
    );
    let items: Vec<Project> = serde_json::from_str(&items).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].repo_id, snapshot.repo_id);
    assert_eq!(items[0].full_name, snapshot.full_name);
}

fn append_mac(c: &Connection) {
    c.execute(
        "UPDATE annotations SET note_md=?1 WHERE repo_id='acct:42'",
        [NOTE],
    )
    .unwrap();
    c.execute_batch(r#"
        INSERT INTO local_captures(id,title,body,source_url,platform,channel,note)
        VALUES ('l2','第二篇原帖','合成正文','https://example.invalid/second','web','paste','不同出处');
        INSERT INTO local_origins VALUES ('l2','t1');
        INSERT INTO ai_spend_requests(request_id,usage_scope,account_id,status,reserved_tokens,
            input_tokens,output_tokens,reserved_at,sent_at,settled_at)
        VALUES ('read1','read','acct','succeeded',0,81,19,'2026-01-01','2026-01-01','2026-01-01');
        INSERT INTO reading_sources VALUES ('42','fox/tool','readme','docs/README.md','main','fixture','# Offline guide',1800000000,NULL);
        INSERT INTO discover_channels VALUES ('ch','local','离线工具',0,'github',1,
            '{"keywords":["tool"],"language":"rust","target_os":"","form_hint":"","pushed_within_days":0,"exclude_keywords":[]}',1);
        INSERT INTO discover_channel_snapshots VALUES ('ch',1800000000,1,
            '[{"repoId":"42","fullName":"fox/tool","htmlUrl":"https://github.com/fox/tool","starsCount":37,"topics":[],"fetchedAt":1800000000,"checks":[]}]');
        "#).unwrap();
    let layout = segments::parse(&reading_snapshot(c));
    c.execute(
        "INSERT INTO reading_translations VALUES
        ('public','42','readme','docs/README.md',?1,'zh-CN',?2,?3,?4,1800000000)",
        [
            layout.segments[0].hash.as_str(),
            cache::SEGMENTATION,
            prompts::TRANSLATE_PROMPT_VERSION,
            CACHE,
        ],
    )
    .unwrap();
}

fn append_windows(c: &Connection) {
    c.execute_batch(r#"
        INSERT INTO tags(id,account_id,name,color) VALUES ('win-tag','acct','回传','#123456');
        INSERT INTO repo_tags(repo_id,tag_id) VALUES ('acct:42','win-tag');
        INSERT INTO local_captures(id,title,body,source_url,platform,channel,note)
        VALUES ('l3','回传原帖','新增记录','https://example.invalid/win','web','paste','Windows 写入');
        INSERT INTO local_origins VALUES ('l3','t1');
        UPDATE ai_jobs SET spend_authorized_until='2999-01-01' WHERE id='single';
        UPDATE jobs SET payload_json=json_remove(payload_json,'$.revokedByRestore') WHERE id='batch';
        "#).unwrap();
}

fn check(c: &Connection, marker: &str, returned: bool, revoked: bool) {
    assert_eq!(
        strings(c, "SELECT max(version) FROM schema_migrations"),
        ["046"]
    );
    assert_eq!(
        strings(c, "SELECT note_md FROM annotations WHERE repo_id='acct:42'"),
        [NOTE]
    );
    assert_eq!(strings(c,"SELECT name FROM tags JOIN repo_tags ON tag_id=id WHERE repo_id='acct:42' ORDER BY tag_id"),
        if returned {vec!["试过","回传"]} else {vec!["试过"]});
    assert_eq!(
        strings(c, "SELECT body FROM capture_sources WHERE source_id='post'"),
        ["一篇推荐原文"]
    );
    assert_eq!(
        strings(c, "SELECT user_note FROM inbox_items WHERE id='post'"),
        ["推荐备注"]
    );
    assert_eq!(strings(c,"SELECT local_captures.note FROM local_captures JOIN local_origins o ON o.source_id=local_captures.id JOIN local_targets t ON t.id=o.target_id WHERE t.github_repository_id='42' ORDER BY o.source_id"),
        if returned {vec!["独立备注","不同出处","Windows 写入"]} else {vec!["独立备注","不同出处"]});
    assert_eq!(
        strings(
            c,
            "SELECT input_tokens||'+'||output_tokens FROM ai_jobs WHERE id='used'"
        ),
        ["700+300"]
    );
    assert_eq!(strings(c,"SELECT input_tokens||'+'||output_tokens FROM ai_spend_requests WHERE status='succeeded'"),["81+19"]);
    check_cache(c);
    assert_eq!(
        strings(c, "SELECT old_name FROM repository_renames"),
        ["fox/old"]
    );
    assert_eq!(
        strings(
            c,
            "SELECT title FROM local_captures WHERE id=(SELECT max(id) FROM local_captures)"
        ),
        [marker]
    );
    assert_eq!(
        strings(
            c,
            "SELECT coalesce(spend_authorized_until,'off') FROM ai_jobs WHERE id='single'"
        ),
        [if revoked { "off" } else { "2999-01-01" }]
    );
    assert_eq!(strings(c,"SELECT CAST(coalesce(json_extract(payload_json,'$.revokedByRestore'),0) AS TEXT) FROM jobs WHERE id='batch'"),
       [if revoked {"1"} else {"0"}]);
}

pub(super) fn export(dir: &Path, out: &Path, marker: &str, returned: bool) -> String {
    let db = dir.join(SQLITE_DATABASE_FILE_NAME);
    if !returned {
        seed_history(&db, 46);
    }
    let mut c = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    c.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    let main_before = digest(&db);
    let tx = c.transaction().unwrap();
    if returned {
        append_windows(&tx)
    } else {
        append_mac(&tx)
    }
    tx.execute(
        "UPDATE local_captures SET title=?1 WHERE id=(SELECT max(id) FROM local_captures)",
        [marker],
    )
    .unwrap();
    tx.commit().unwrap();
    // 保持连接打开并验证主文件没变，证明生产备份读到了 WAL 中最后一次提交。
    assert_eq!(main_before, digest(&db));
    assert!(
        fs::metadata(dir.join(format!("{SQLITE_DATABASE_FILE_NAME}-wal")))
            .unwrap()
            .len()
            > 32
    );
    let item = backup::create_backup(&db, out, backup::BackupKind::Manual).unwrap();
    let path = out.join(&item.file_name);
    compare(&db, &path, 46, false, false);
    check(
        &Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap(),
        marker,
        returned,
        false,
    );
    item.file_name
}

pub(super) fn restore(dir: &Path, original: &Path, marker: &str, returned: bool) {
    let db = dir.join(SQLITE_DATABASE_FILE_NAME);
    let backup_dir = dir.join("中文 备份");
    fs::create_dir(&backup_dir).unwrap();
    let name = original.file_name().unwrap().to_str().unwrap();
    let copy = backup_dir.join(name);
    fs::copy(original, &copy).unwrap();
    assert_eq!(digest(original), digest(&copy));
    // 目标有自己的库、非零双桶及停止偏好，恢复后授权不得重放。
    migrations::migrate_database(&db).unwrap();
    let control = jobs::queue_control_path(&db);
    jobs::set_daily_budget(&control, 90000).unwrap();
    jobs::set_on_demand_budget(&control, 80000).unwrap();
    jobs::begin_full_scan(&control, "2026-12-26T04:00:00.000Z", 3).unwrap();
    jobs::set_all_paid_paused(&control, true).unwrap();
    let old = jobs::read_control(&control);
    assert!(
        old.daily_budget_tokens > 0
            && old.on_demand_daily_budget_tokens > 0
            && old.full_scan.is_some()
    );
    backup::request_restore(dir, &backup_dir, name, 46).unwrap();
    let report = backup::apply_pending_restore(dir, &backup_dir, || {
        jobs::reset_spending_authorization(&control)?;
        backup::sync_authorization_file(&control)
    })
    .unwrap()
    .unwrap();
    assert!(report.ok);
    compare(original, &db, 46, false, true);
    let now = jobs::read_control(&control);
    assert_eq!(
        (now.daily_budget_tokens, now.on_demand_daily_budget_tokens),
        (0, 0)
    );
    assert!(now.pause_all_paid_ai && now.full_scan.is_none());
    assert!(
        backup::apply_pending_restore(dir, &backup_dir, || panic!("重复恢复"))
            .unwrap()
            .is_none()
    );
    assert!(migrations::migrate_database(&db)
        .unwrap()
        .applied
        .is_empty());
    check(&Connection::open(&db).unwrap(), marker, returned, true);
}
