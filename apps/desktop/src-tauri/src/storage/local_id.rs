use super::SqlStep;
use rusqlite::Transaction;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) enum LocalId {
    Candidate,
    Tag,
}

impl LocalId {
    pub(super) fn next(&self, tx: &Transaction<'_>) -> Result<String, String> {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("本地时间读取失败：{error}"))?
            .as_nanos();
        self.available_at(tx, timestamp)
    }

    // 一个时钟刻度可写入多条记录。沿用原 ID 格式，在持有写锁时避开已有键和本批次的新键。
    pub(super) fn available_at(
        &self,
        tx: &Transaction<'_>,
        mut timestamp: u128,
    ) -> Result<String, String> {
        let (prefix, used) = match self {
            Self::Candidate => (
                "gh_candidate",
                tx.prepare_cached("SELECT 1 FROM github_recommendation_candidates WHERE id = ?1"),
            ),
            Self::Tag => ("tag", tx.prepare_cached("SELECT 1 FROM tags WHERE id = ?1")),
        };
        let mut used = used.at("准备核对本地主键")?;
        loop {
            let id = format!("{prefix}_{timestamp}");
            if !used.exists([&id]).at("核对本地主键")? {
                return Ok(id);
            }
            timestamp = timestamp.checked_add(1).ok_or("本地主键已耗尽")?;
        }
    }
}
