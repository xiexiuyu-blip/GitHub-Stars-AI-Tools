//! 缺一份资料只撤该来源。公开身份失效时在同一事务中逐项移除跨频道的公开副本。
use super::*;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Weak,
    },
};

// 只跟踪有在途请求的库。跨来源和历史名称的旧回包在写事务内再检查一次。
static FLIGHTS: Mutex<Vec<(PathBuf, Weak<AtomicBool>)>> = Mutex::new(Vec::new());
pub(crate) struct Flight(Arc<AtomicBool>);
impl Flight {
    pub(crate) fn check(&self) -> Result<(), String> {
        if self.0.load(Ordering::Acquire) {
            Err(EXPIRED.into())
        } else {
            Ok(())
        }
    }
}
pub(crate) fn watch(path: &Path) -> Result<Flight, String> {
    let mut flights = FLIGHTS.lock().map_err(|_| EXPIRED)?;
    flights.retain(|(_, f)| f.strong_count() != 0);
    if let Some(mark) = flights
        .iter()
        .find(|(p, _)| p == path)
        .and_then(|(_, f)| f.upgrade())
    {
        return Ok(Flight(mark));
    }
    let mark = Arc::new(AtomicBool::new(false));
    flights.push((path.to_owned(), Arc::downgrade(&mark)));
    Ok(Flight(mark))
}
pub(super) fn remove(
    path: &Path,
    r: &SourceRef,
    whole: bool,
    flight: &Flight,
    epoch: u64,
) -> Result<(), String> {
    let mut db = open_db(path)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| ERROR)?;
    if epoch != generation() {
        return Err(EXPIRED.into());
    }
    flight.check()?;
    // 引用可由界面提供。不能仅凭一个拼接出来的名称和 ID 清除另一项目。
    let known: Option<String> = tx
        .query_row(
            "SELECT repo_id FROM reading_sources WHERE full_name=?1 LIMIT 1",
            [&r.full_name],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| ERROR)?;
    let mut target = r.clone();
    if let Some(id) = known {
        if r.repo_id.as_ref().is_some_and(|other| other != &id) {
            return Err(EXPIRED.into());
        }
        target.repo_id = Some(id);
    } else if let Some(id) = &r.repo_id {
        let other: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM reading_sources WHERE repo_id=?1)",
                [id],
                |row| row.get(0),
            )
            .map_err(|_| ERROR)?;
        if other {
            return Err(EXPIRED.into());
        }
    }
    let r = &target;
    tx.execute(
        "DELETE FROM reading_sources WHERE (repo_id=?1 OR (?1 IS NULL AND full_name=?2))
        AND (?3 OR source_kind=?4)",
        params![r.repo_id, r.full_name, whole, r.kind()],
    )
    .map_err(|_| ERROR)?;
    if whole {
        crate::discover_channels::remove_project(&tx, r)?;
        tx.execute(
            "DELETE FROM discover_feed_items WHERE full_name=?1 COLLATE NOCASE",
            [&r.full_name],
        )
        .map_err(|_| ERROR)?;
    }
    source::retire(path, r, whole)?;
    if whole {
        let mut flights = FLIGHTS.lock().map_err(|_| EXPIRED)?;
        flight.0.store(true, Ordering::Release);
        flights.retain(|(p, _)| p != path);
        crate::discover_nl_search::reset();
        tx.commit().map_err(|_| ERROR)?;
    } else {
        tx.commit().map_err(|_| ERROR)?;
    }
    Ok(())
}
