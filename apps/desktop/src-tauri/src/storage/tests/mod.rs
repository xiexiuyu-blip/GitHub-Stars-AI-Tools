//! 只在独立临时目录建库；夹具连接启用外键，不走桌面数据目录或网络。
use super::AppStorage;
use crate::github::StarredRepository;
use crate::test_scratch::Scratch;
use rusqlite::{params, Connection};

mod accounts;
mod annotations;
mod b2_unicode;
mod contracts;
mod embeddings;
mod ledger_backup;
mod library;
mod projection;
mod recommendations;
mod search;
mod sync;
mod win01_upgrade;

fn temp_storage() -> (Scratch, AppStorage) {
    let scratch = Scratch::database();
    let storage = AppStorage::for_test(scratch.to_path_buf());
    storage.migrate().expect("迁移临时测试库");
    (scratch, storage)
}

fn connection(storage: &AppStorage) -> Connection {
    let db = Connection::open(storage.database_path()).expect("打开临时测试库");
    db.pragma_update(None, "foreign_keys", true)
        .expect("启用外键约束");
    db
}

fn seed_account(db: &Connection, account: &str) {
    db.execute(
        "INSERT INTO github_accounts (id, login, token_ref) VALUES (?1, ?1, 'test')",
        [account],
    )
    .expect("写入测试账号");
}

fn seed_repository(
    db: &Connection,
    id: &str,
    account: &str,
    full_name: &str,
    description: Option<&str>,
    language: Option<&str>,
    starred_at: &str,
) {
    let (owner, name) = full_name
        .split_once('/')
        .expect("测试全名包含所有者和仓库名");
    db.execute(
        "INSERT INTO repositories
        (id, account_id, owner, name, full_name, description, language, html_url, starred_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            id,
            account,
            owner,
            name,
            full_name,
            description,
            language,
            format!("https://example.invalid/{full_name}"),
            starred_at
        ],
    )
    .expect("写入测试仓库");
}

// 同一套提交逻辑覆盖许可证、归档、改名和 Gist 恢复，不再保留按名称覆盖的旧写入器。
impl AppStorage {
    pub fn list_repository_sync_states(
        &self,
        account_id: &str,
    ) -> Result<std::collections::HashMap<String, String>, String> {
        self.read(|db| {
            Ok(super::query_rows(
                db,
                "SELECT id, sync_status FROM repositories WHERE account_id = ?1",
                [account_id],
                "SQLite 仓库同步状态解析失败",
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
            .into_iter()
            .collect())
        })
    }

    fn sync_fixture(&self, rows: &[StarredRepository]) -> Result<(), String> {
        crate::repository_snapshot::commit_snapshot(self, "1001", rows).map(|_| ())
    }
}
mod trial;
