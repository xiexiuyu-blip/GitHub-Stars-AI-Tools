//! 完整分页交给这里。只有事务成功提交，窗口和后处理才会收到结果。
mod changes;
pub(crate) mod import;
mod restore;
mod sources;
mod store;
pub(crate) use sources::github_name;
pub(crate) use store::store_one;

use crate::{
    github::StarredRepository, storage::AppStorage, sync_complete_message, StarSyncCommit,
    StarSyncSummary, TaskProgressEvent,
};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) struct Receipt {
    pub created_ids: Vec<String>,
    pub updated_count: usize,
    pub removed_count: usize,
    pub active_count: usize,
}

struct Snapshot<'a> {
    rows: BTreeMap<&'a str, &'a StarredRepository>,
    names: HashMap<String, &'a str>,
}

pub(super) fn github_id<'a>(account: &str, id: &'a str) -> Option<&'a str> {
    let number = id.strip_prefix(account)?.strip_prefix(':')?;
    let parsed = number.parse::<u64>().ok()?;
    (parsed != 0 && parsed.to_string() == number).then_some(number)
}

impl<'a> Snapshot<'a> {
    fn validate(account: &str, rows: &'a [StarredRepository]) -> Result<Self, String> {
        let mut snapshot = Self {
            rows: BTreeMap::new(),
            names: HashMap::new(),
        };
        for row in rows {
            if row.account_id != account || github_id(account, &row.id).is_none() {
                return Err("收藏记录的账号或仓库 ID 不一致，请重新同步。".into());
            }
            if row.owner.is_empty()
                || row.name.is_empty()
                || row.owner.contains('/')
                || row.name.contains('/')
                || !row
                    .full_name
                    .eq_ignore_ascii_case(&format!("{}/{}", row.owner, row.name))
            {
                return Err("收藏记录的仓库名称不完整，请重新同步。".into());
            }
            // 翻页重叠时一仓只计一次。遇到相互矛盾的结果不能按遍历顺序取胜者。
            if snapshot
                .rows
                .insert(&row.id, row)
                .is_some_and(|old| old != row)
                || snapshot
                    .names
                    .insert(row.full_name.to_ascii_lowercase(), &row.id)
                    .is_some_and(|id| id != row.id)
            {
                return Err("同一批收藏中的仓库 ID 和名称有冲突，请重新同步。".into());
            }
        }
        Ok(snapshot)
    }
}

pub(super) fn compute_removed_repository_ids(
    existing_states: &HashMap<String, String>,
    incoming_ids: &HashSet<&str>,
) -> Vec<String> {
    existing_states
        .iter()
        .filter(|(id, status)| status.as_str() == "active" && !incoming_ids.contains(id.as_str()))
        .map(|(id, _)| id.clone())
        .collect()
}

pub(super) fn commit_snapshot(
    storage: &AppStorage,
    account: &str,
    rows: &[StarredRepository],
) -> Result<Receipt, String> {
    let snapshot = Snapshot::validate(account, rows)?;
    store::commit(storage.database_path(), account, &snapshot)
}

pub(super) fn finish(
    storage: &AppStorage,
    account_id: String,
    account_login: String,
    request_id: Option<u32>,
    rows: &[StarredRepository],
    emit_done: impl FnOnce(TaskProgressEvent),
    follow: impl FnOnce(&[String], &mut dyn FnMut()),
    emit_scenarios: impl Fn(&StarSyncCommit),
) -> Result<StarSyncSummary, String> {
    let receipt = commit_snapshot(storage, &account_id, rows)?;
    let created_count = receipt.created_ids.len();
    let scanned_count = created_count + receipt.updated_count;
    let mut completed = TaskProgressEvent::succeeded(
        "sync-stars",
        "sync",
        scanned_count,
        scanned_count,
        sync_complete_message(receipt.active_count, created_count, receipt.removed_count),
    );
    completed.sync_commit = request_id.map(|request_id| StarSyncCommit {
        request_id,
        account_id: account_id.clone(),
        created_count,
    });
    let commit = completed.sync_commit.clone();
    emit_done(completed);
    let mut scenarios_changed = false;
    follow(&receipt.created_ids, &mut || {
        scenarios_changed = true;
        if let Some(commit) = &commit {
            emit_scenarios(commit);
        }
    });
    Ok(StarSyncSummary {
        account_id,
        account_login,
        scenarios_changed,
        active_count: receipt.active_count,
        created_count,
        updated_count: receipt.updated_count,
        removed_count: receipt.removed_count,
        scanned_count,
    })
}
