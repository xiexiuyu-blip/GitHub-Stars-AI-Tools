use super::AppStorage;
use rusqlite::{Connection, OpenFlags, Params, Row, Transaction, TransactionBehavior};
use std::time::Duration;

pub(super) trait SqlStep<T> {
    fn at(self, step: &str) -> Result<T, String>;
}

impl<T> SqlStep<T> for rusqlite::Result<T> {
    fn at(self, step: &str) -> Result<T, String> {
        self.map_err(|error| format!("{step}：{error}"))
    }
}

impl AppStorage {
    pub(super) fn read<T>(
        &self,
        read: impl FnOnce(&Transaction<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        let _use = self.generation.enter()?;
        let mut connection =
            Connection::open_with_flags(&self.database_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .at("SQLite 数据库打开失败")?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .at("SQLite 设置读取等待失败")?;
        let tx = connection.transaction().at("SQLite 开始读取事务失败")?;
        self.check_session_in(&tx, None)?;
        let result = read(&tx)?;
        tx.commit().at("SQLite 结束读取事务失败")?;
        Ok(result)
    }

    pub(super) fn write<T>(
        &self,
        write: impl FnOnce(&Transaction<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        let _use = self.generation.enter()?;
        let mut connection =
            Connection::open_with_flags(&self.database_path, OpenFlags::SQLITE_OPEN_READ_WRITE)
                .at("SQLite 数据库打开失败")?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .at("SQLite 设置写入等待失败")?;
        connection
            .pragma_update(None, "foreign_keys", true)
            .at("SQLite 启用外键失败")?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .at("SQLite 开始写入事务失败")?;
        self.check_session_in(&tx, None)?;
        let result = write(&tx)?;
        tx.commit().at("SQLite 提交写入事务失败")?;
        Ok(result)
    }
}

pub(super) fn query_rows<T>(
    db: &Connection,
    sql: &str,
    bindings: impl Params,
    step: &str,
    map: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, String> {
    let mut statement = db.prepare(sql).at(step)?;
    let rows = statement.query_map(bindings, map).at(step)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().at(step)
}
