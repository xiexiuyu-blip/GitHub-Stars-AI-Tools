//! 缺一份资料只撤该来源。公开身份失效时在同一事务中逐项移除跨频道的公开副本。
use super::*;
use std::{collections::HashSet, path::PathBuf, sync::Weak};

// 每个请求只接收自己在途期间的撤回。旧名称可能在回包后才解析出稳定 ID。
#[derive(Default)]
struct Withdrawn {
    ids: HashSet<String>,
    names: HashSet<String>,
}
static FLIGHTS: Mutex<Vec<(PathBuf, Weak<Mutex<Withdrawn>>)>> = Mutex::new(Vec::new());
pub(crate) struct Flight(Arc<Mutex<Withdrawn>>);
impl Flight {
    // 频道和推荐一次替换整组，任何一项撤回都不能把旧结果写回。
    pub(crate) fn check(&self) -> Result<(), String> {
        if self.0.lock().map_err(|_| EXPIRED)?.names.is_empty() {
            Ok(())
        } else {
            Err(EXPIRED.into())
        }
    }
    pub(in crate::reading) fn check_project(
        &self,
        name: &str,
        id: Option<&str>,
    ) -> Result<(), String> {
        let withdrawn = self.0.lock().map_err(|_| EXPIRED)?;
        if withdrawn.names.contains(&name.to_ascii_lowercase())
            || id.is_some_and(|id| withdrawn.ids.contains(id))
        {
            Err(EXPIRED.into())
        } else {
            Ok(())
        }
    }
}
pub(crate) fn watch(path: &Path) -> Result<Flight, String> {
    let mut flights = FLIGHTS.lock().map_err(|_| EXPIRED)?;
    flights.retain(|(_, f)| f.strong_count() != 0);
    let flight = Flight(Arc::default());
    flights.push((path.to_owned(), Arc::downgrade(&flight.0)));
    Ok(flight)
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
    flight.check_project(&r.full_name, r.repo_id.as_deref())?;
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
    if whole {
        // 直到提交后才允许登记新请求。先标记，再移除活动文档，防止解析中的旧快照重新登记。
        let flights = FLIGHTS.lock().map_err(|_| EXPIRED)?;
        for (_, request) in flights.iter().filter(|(p, _)| p == path) {
            if let Some(mark) = request.upgrade() {
                let mut withdrawn = mark.lock().map_err(|_| EXPIRED)?;
                withdrawn.names.insert(r.full_name.to_ascii_lowercase());
                if let Some(id) = &r.repo_id {
                    withdrawn.ids.insert(id.clone());
                }
            }
        }
        source::retire(path, r, true)?;
        crate::discover_nl_search::reset();
        tx.commit().map_err(|_| ERROR)?;
    } else {
        source::retire(path, r, false)?;
        tx.commit().map_err(|_| ERROR)?;
    }
    Ok(())
}
