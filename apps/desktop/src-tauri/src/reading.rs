//! 公开阅读只传项目引用。正文、版本和图片候选均由后端取得。
pub(crate) mod cache;
pub(crate) mod media;
pub(crate) mod network;
pub(crate) mod source;
mod transport;

use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

pub(crate) fn digest(bytes: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(crate) fn now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}
pub(crate) fn account(path: &Path) -> Result<Option<String>, String> {
    crate::local_captures::delivery::connected(&crate::v2_ops::open_db(path)?)
}

static GENERATION: AtomicU64 = AtomicU64::new(1);
pub(crate) fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}
pub(crate) fn invalidate() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    source::reset();
    crate::discover_nl_search::reset();
}

pub(crate) mod prompts;
pub(crate) mod protect;
pub(crate) mod segments;

pub(crate) mod scheduler;

#[cfg(test)]
pub(crate) mod browser;
