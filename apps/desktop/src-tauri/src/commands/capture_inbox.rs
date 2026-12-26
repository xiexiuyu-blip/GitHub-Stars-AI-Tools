use crate::{
    auth, capture, card_handler, github, readme_follow, run_background_task, storage::AppStorage,
    v2_ops, ReadmeFetcher,
};
#[cfg(test)]
use crate::{capture_source, inbox_view};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StarInboxRepositoryRequest {
    account_id: String,
    item_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ImportStatus {
    Imported,
    Unstarred,
    StarredPendingSync,
    Failed,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StarInboxRepositoryResult {
    status: ImportStatus,
    repository_id: Option<String>,
    github_repository_id: Option<String>,
    full_name: Option<String>,
    github_starred: bool,
    retained_locally: bool,
    error: Option<String>,
}

#[tauri::command]
pub(crate) async fn star_inbox_repository(
    app_handle: tauri::AppHandle,
    request: StarInboxRepositoryRequest,
) -> Result<StarInboxRepositoryResult, String> {
    run_background_task("收藏收集箱项目", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        star_inbox_for_account(&storage, &request, verified_token)
    })
    .await
}

#[tauri::command]
pub(crate) async fn reconcile_inbox_repository(
    app_handle: tauri::AppHandle,
    request: StarInboxRepositoryRequest,
) -> Result<StarInboxRepositoryResult, String> {
    run_background_task("补本机同步", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        import_for_account(&storage, &request, verified_token, Action::Reconcile)
    })
    .await
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Star,
    Reconcile,
}

fn star_inbox_for_account(
    storage: &AppStorage,
    request: &StarInboxRepositoryRequest,
    authenticate: impl FnOnce(&str) -> Result<String, String>,
) -> Result<StarInboxRepositoryResult, String> {
    import_for_account(storage, request, authenticate, Action::Star)
}

fn import_for_account(
    storage: &AppStorage,
    request: &StarInboxRepositoryRequest,
    authenticate: impl FnOnce(&str) -> Result<String, String>,
    action: Action,
) -> Result<StarInboxRepositoryResult, String> {
    let token = authenticate(&request.account_id)?;
    reconcile(
        action,
        storage.database_path(),
        &request.account_id,
        &request.item_id,
        &GitHubStarRemote(&token),
        |repo_id| {
            follow_new_inbox_repository(storage, &request.account_id, &repo_id, &|id, name| {
                github::fetch_readme(&token, id, name)
            })
        },
    )
}

fn verified_token(account_id: &str) -> Result<String, String> {
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    if user.id.to_string() != account_id {
        return Err("当前 GitHub 账号与收集箱所属账号不一致，请切换账号后重试。".to_owned());
    }
    Ok(token)
}

fn follow_new_inbox_repository(
    storage: &AppStorage,
    account_id: &str,
    repo_id: &String,
    fetch: ReadmeFetcher<'_>,
) -> Result<(), String> {
    crate::durable_followups::Runner {
        storage,
        account: account_id,
        fetch: Some(fetch),
        now: &std::time::Instant::now,
        limits: readme_follow::FetchLimits::for_new_stars(),
        committed: &|_, _| {},
    }
    .resume_one(repo_id)
}

enum RepositoryLookup<'a> {
    Name(&'a str),
    Id(u64),
}

trait StarRemote {
    fn repository(
        &self,
        account: &str,
        lookup: RepositoryLookup<'_>,
    ) -> Result<github::StarredRepository, String>;
    fn is_starred(&self, full_name: &str) -> Result<bool, String>;
    fn star(&self, full_name: &str) -> Result<(), auth::PutError>;
}

struct GitHubStarRemote<'a>(&'a str);

impl StarRemote for GitHubStarRemote<'_> {
    fn repository(
        &self,
        account: &str,
        lookup: RepositoryLookup<'_>,
    ) -> Result<github::StarredRepository, String> {
        match lookup {
            RepositoryLookup::Name(name) => github::fetch_repository(self.0, account, name),
            RepositoryLookup::Id(id) => github::fetch_repository_by_id(self.0, account, id),
        }
    }

    fn is_starred(&self, full_name: &str) -> Result<bool, String> {
        github::repository_is_starred(self.0, full_name)
    }

    fn star(&self, full_name: &str) -> Result<(), auth::PutError> {
        github::star_repository(self.0, full_name)
    }
}

struct InboxStarTarget {
    bound_name: Option<String>,
    original_url: String,
    normalized_url: String,
    github_id: Option<String>,
    import_state: Option<String>,
    repository_id: Option<String>,
    retained_locally: bool,
    github_starred: bool,
}

fn load_star_target(
    connection: &Connection,
    account: &str,
    item: &str,
) -> Result<InboxStarTarget, String> {
    connection
        .query_row(
            "SELECT i.normalized_url, COALESCE(i.star_github_repository_id,r.github_repository_id), op.state, r.id,
                    COALESCE(r.retained_locally, 0), COALESCE(r.github_starred, 0), i.original_url, r.full_name
             FROM inbox_items i
             LEFT JOIN capture_star_imports op
               ON op.account_id = i.account_id AND op.github_repository_id = i.star_github_repository_id
             LEFT JOIN repositories r ON r.account_id = i.account_id AND (r.id = i.repository_id OR
                 (i.repository_id IS NULL AND r.github_repository_id = i.star_github_repository_id))
             WHERE i.account_id = ?1 AND i.id = ?2 AND i.item_type = 'github_repository'",
            params![account, item],
            |row| Ok(InboxStarTarget {
                original_url: row.get(6)?,
                bound_name: row.get(7)?,
                normalized_url: row.get(0)?,
                github_id: row.get(1)?,
                import_state: row.get(2)?,
                repository_id: row.get(3)?,
                retained_locally: row.get(4)?,
                github_starred: row.get(5)?,
            }),
        )
        .optional()
        .map_err(|error| format!("收集箱项目读取失败：{error}"))?
        .ok_or_else(|| "当前收集箱中没有这条 GitHub 项目。".to_owned())
}

mod identity;
pub(crate) mod local;

#[cfg(test)]
fn import_inbox_repository(
    path: &Path,
    account: &str,
    item: &str,
    remote: &dyn StarRemote,
    follow: impl FnOnce(String) -> Result<(), String>,
) -> Result<StarInboxRepositoryResult, String> {
    reconcile(Action::Star, path, account, item, remote, follow)
}

fn reconcile(
    action: Action,
    path: &Path,
    account: &str,
    item: &str,
    remote: &dyn StarRemote,
    follow_up: impl FnOnce(String) -> Result<(), String>,
) -> Result<StarInboxRepositoryResult, String> {
    let lock = github::star_reconciliation_lock(path, account)?;
    let _guard = lock
        .lock()
        .map_err(|_| "GitHub 收藏操作暂不可用。".to_owned())?;
    let mut connection = v2_ops::open_db(path)?;
    if v2_ops::account_id(&connection)? != account {
        return Err("收集箱账号已切换，请刷新后重试。".to_owned());
    }
    let target = load_star_target(&connection, account, item)?;
    let link = capture::source_url_link(&target.normalized_url)
        .filter(|link| link.kind == "github_repo")
        .ok_or_else(|| "请选择 GitHub 项目首页。".to_owned())?;
    if !capture::source_url_link(&target.original_url).is_some_and(|original| {
        original.kind == "github_repo"
            && original
                .normalized_url
                .eq_ignore_ascii_case(&link.normalized_url)
    }) {
        return Err("原始链接不是该 GitHub 项目的首页。".into());
    }
    let name = link
        .normalized_url
        .strip_prefix("https://github.com/")
        .ok_or_else(|| "GitHub 项目地址无效。".to_owned())?;
    let unbound = target.github_id.is_none();
    let inferred = if unbound {
        if target.repository_id.is_some() {
            return Err("本机条目缺少稳定的 GitHub 项目 ID。".into());
        }
        let candidate = crate::inbox_identity::candidate(&connection, account, item)?;
        if action == Action::Reconcile && candidate.is_none() {
            return Err("没有可唯一核实的本机项目身份，原有资料未改动。".into());
        }
        candidate
    } else {
        None
    };
    let lookup = match &target.github_id {
        Some(id) => RepositoryLookup::Id(
            id.parse()
                .map_err(|_| "待同步的 GitHub 项目 ID 无效。".to_owned())?,
        ),
        None => RepositoryLookup::Name(name),
    };
    let pending_sync = matches!(
        target.import_state.as_deref(),
        Some("starred_pending_sync" | "follow_up")
    );
    // 未绑定候选只能核对。中断后的旧 Star 也不能在一次调用内既核对取消又补发 PUT。
    let action = if inferred.is_some()
        || pending_sync
        || target.import_state.as_deref() == Some("pending")
    {
        Action::Reconcile
    } else {
        action
    };
    let mut result = StarInboxRepositoryResult {
        status: if pending_sync {
            ImportStatus::StarredPendingSync
        } else {
            ImportStatus::Failed
        },
        repository_id: target.repository_id,
        github_repository_id: target.github_id.clone(),
        full_name: None,
        github_starred: target.import_state.as_deref() == Some("starred_pending_sync")
            || target.github_starred,
        retained_locally: target.retained_locally,
        error: None,
    };

    let mut unconfirmed_put = false;
    let operation = (|| {
        let mut repository = remote.repository(account, lookup)?;
        let github_id = repository
            .github_repository_id()
            .filter(|id| {
                repository.account_id == account
                    && target
                        .github_id
                        .as_deref()
                        .or(inferred.as_deref())
                        .map_or(true, |stored| stored == *id)
                    && (inferred.is_none() || repository.full_name.eq_ignore_ascii_case(name))
            })
            .ok_or_else(|| "GitHub 返回的项目 ID 与要收藏的项目不一致。".to_owned())?
            .to_owned();
        result.github_repository_id = Some(github_id.clone());
        result.full_name = Some(repository.full_name.clone());
        let already_starred = remote.is_starred(&repository.full_name)?;
        if v2_ops::account_id(&connection)? != account {
            return Err("账号已切换".into());
        }
        if action == Action::Reconcile {
            repository =
                identity::confirm_after_read(remote, account, &github_id, &repository.full_name)?;
        }
        let will_put = action == Action::Star && !already_starred;
        if will_put
            && target.github_id.is_some()
            && !repository
                .full_name
                .eq_ignore_ascii_case(target.bound_name.as_deref().unwrap_or(name))
        {
            return Err("项目名称已变更，未执行收藏。请核对新的项目首页。".into());
        }
        remember_import_target(
            &mut connection,
            account,
            item,
            &github_id,
            unbound.then_some(inferred.as_deref()),
            will_put,
        )?;
        if action == Action::Reconcile && !already_starred {
            result.repository_id =
                identity::record_unstarred(&mut connection, account, &github_id, item)?;
            result.retained_locally = result.repository_id.is_some();
            result.status = ImportStatus::Unstarred;
            result.github_starred = false;
            return Ok(());
        }
        if will_put {
            result.github_starred = false;
            result.status = ImportStatus::Failed;
            match remote.star(&repository.full_name) {
                Ok(()) => {}
                Err(auth::PutError::Rejected(reason)) => {
                    let tx = write_transaction(&mut connection)?;
                    tx.execute(
                        "UPDATE capture_star_imports SET state='unstarred'
                        WHERE account_id=?1 AND github_repository_id=?2 AND state='pending'",
                        params![account, github_id],
                    )
                    .map_err(|e| e.to_string())?;
                    tx.commit().map_err(|e| e.to_string())?;
                    return Err(reason);
                }
                Err(auth::PutError::Unconfirmed(reason)) => {
                    unconfirmed_put = true;
                    return Err(reason);
                }
            }
        }
        result.github_starred = true;
        result.status = ImportStatus::StarredPendingSync;
        save_remote_confirmation(&mut connection, account, &github_id, item, !already_starred)?;
        if !already_starred {
            let id = github_id
                .parse()
                .map_err(|_| "待同步的 GitHub 项目 ID 无效。".to_owned())?;
            repository = remote.repository(account, RepositoryLookup::Id(id))?;
            if repository.account_id != account
                || repository.github_repository_id() != Some(github_id.as_str())
            {
                return Err("GitHub 返回的项目 ID 与已收藏的项目不一致。".to_owned());
            }
            result.full_name = Some(repository.full_name.clone());
        }

        let (repo_id, needs_follow_up) = store_imported_repository(
            &mut connection,
            &repository,
            &github_id,
            item,
            already_starred,
        )?;
        result.repository_id = Some(repo_id.clone());
        result.retained_locally = true;
        if needs_follow_up {
            follow_up(repo_id.clone())?;
        }
        complete_import(
            &mut connection,
            account,
            &github_id,
            &repo_id,
            item,
            needs_follow_up,
        )?;
        result.status = ImportStatus::Imported;
        Ok::<(), String>(())
    })();

    if let Err(error) = operation {
        let error: String = error.chars().take(500).collect();
        if v2_ops::account_id(&connection)? != account {
            return Err("账号已切换".into());
        }
        let failed =
            action == Action::Star && result.status == ImportStatus::Failed && !unconfirmed_put;
        if let Err(save_error) = connection.execute(
            "UPDATE inbox_items
             SET star_import_error = ?1,
                 status = CASE WHEN ?2 AND status NOT IN ('archived', 'ready')
                               THEN 'failed' ELSE status END
             WHERE account_id = ?3 AND id = ?4",
            params![error, failed, account, item],
        ) {
            eprintln!("收集箱操作结果保存失败：{save_error}");
        }
        if unconfirmed_put {
            return Err("收藏结果未确认，请补本机同步核对。".into());
        }
        result.error = Some(error);
    }
    Ok(result)
}

fn write_transaction(connection: &mut Connection) -> Result<Transaction<'_>, String> {
    connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| format!("收集箱写入失败：{error}"))
}

fn remember_import_target(
    connection: &mut Connection,
    account: &str,
    item: &str,
    github_id: &str,
    unbound_candidate: Option<Option<&str>>,
    will_put: bool,
) -> Result<(), String> {
    let tx = write_transaction(connection)?;
    if let Some(expected) = unbound_candidate {
        if crate::inbox_identity::candidate(&tx, account, item)?.as_deref() != expected {
            return Err("本机项目身份已变更，请重新核对。".into());
        }
    }
    if v2_ops::account_id(&tx)? != account {
        return Err("账号已切换".into());
    }
    let changed = tx
        .execute(
            "UPDATE inbox_items SET star_github_repository_id = ?1,
             status = CASE WHEN ?4 THEN 'pending' ELSE status END
         WHERE account_id = ?2 AND id = ?3 AND status <> 'archived'
           AND (star_github_repository_id IS NULL OR star_github_repository_id = ?1)
           AND (repository_id IS NULL OR repository_id = ?2 || ':' || ?1)",
            params![github_id, account, item, will_put],
        )
        .map_err(|error| format!("待同步项目保存失败：{error}"))?;
    if changed != 1 {
        return Err("收集条目的项目已变更，请重新打开收集箱。".to_owned());
    }
    tx.execute(
        "INSERT INTO capture_star_imports(account_id, github_repository_id, state) VALUES (?1, ?2, 'pending')
         ON CONFLICT(account_id,github_repository_id) DO UPDATE SET state='pending' WHERE ?3",
        params![account, github_id, will_put],
    ).map_err(|error| format!("待同步记录创建失败：{error}"))?;
    tx.commit()
        .map_err(|error| format!("待同步记录提交失败：{error}"))
}

fn save_remote_confirmation(
    connection: &mut Connection,
    account: &str,
    github_id: &str,
    item: &str,
    newly_starred: bool,
) -> Result<(), String> {
    let tx = write_transaction(connection)?;
    tx.execute(
        "UPDATE capture_star_imports
         SET state = 'starred_pending_sync'
         WHERE account_id = ?1 AND github_repository_id = ?2
           AND (state IN ('pending','unstarred') OR (?3 AND state = 'imported'))",
        params![account, github_id, newly_starred],
    )
    .map_err(|error| format!("GitHub 收藏结果保存失败：{error}"))?;
    tx.execute(
        "UPDATE inbox_items SET status = 'pending', star_import_error = ''
         WHERE account_id = ?1 AND id = ?2 AND status = 'failed' AND star_import_error <> ''",
        params![account, item],
    )
    .map_err(|error| format!("收集箱重试状态保存失败：{error}"))?;
    tx.commit()
        .map_err(|error| format!("GitHub 收藏结果提交失败：{error}"))
}

fn store_imported_repository(
    connection: &mut Connection,
    repository: &github::StarredRepository,
    github_id: &str,
    item: &str,
    already_starred: bool,
) -> Result<(String, bool), String> {
    let tx = write_transaction(connection)?;
    let account = &repository.account_id;
    if v2_ops::account_id(&tx)? != *account {
        return Err("账号已切换".into());
    }
    let state: String = tx.query_row(
        "SELECT state FROM capture_star_imports WHERE account_id = ?1 AND github_repository_id = ?2",
        params![account, github_id],
        |row| row.get(0),
    ).map_err(|error| format!("待同步记录读取失败：{error}"))?;
    let (repo_id, created) =
        crate::repository_snapshot::store_one(&tx, repository, already_starred)?;
    let needs_follow_up = created
        || state == "follow_up"
        || crate::durable_followups::store::progress(&tx, account, &repo_id)?
            .is_some_and(|w| w.batch == repo_id && w.queue.pending());
    tx.execute(
        "UPDATE repositories SET retained_locally = 1 WHERE id = ?1 AND account_id = ?2",
        params![repo_id, account],
    )
    .map_err(|error| format!("本机留存保存失败：{error}"))?;
    tx.execute(
        "UPDATE inbox_items SET repository_id = ?1
         WHERE account_id = ?2 AND star_github_repository_id = ?3 AND id = ?4",
        params![repo_id, account, github_id, item],
    )
    .map_err(|error| format!("收集出处关联失败：{error}"))?;
    tx.execute("UPDATE capture_source_links SET repository_id=?1 WHERE repository_id IS NULL AND needs_review=0
          AND source_id IN (SELECT id FROM inbox_items WHERE account_id=?2)
          AND target_url IN (SELECT normalized_url FROM inbox_items WHERE account_id=?2 AND id=?3)
          AND NOT EXISTS (SELECT 1 FROM kg_edges e,json_each(e.evidence_json) j WHERE e.account_id=?2 AND e.id LIKE 'sync-source:%' AND e.src_id=capture_source_links.source_id AND j.value=capture_source_links.target_url)",params![repo_id,account,item]).map_err(|e|e.to_string())?;
    if needs_follow_up {
        tx.execute(
            "UPDATE capture_star_imports SET state = 'follow_up'
             WHERE account_id = ?1 AND github_repository_id = ?2",
            params![account, github_id],
        )
        .map_err(|error| format!("新项目后续任务保存失败：{error}"))?;
    }
    tx.commit()
        .map_err(|error| format!("单仓入库提交失败：{error}"))?;
    Ok((repo_id, needs_follow_up))
}

fn complete_import(
    connection: &mut Connection,
    account: &str,
    github_id: &str,
    repo_id: &str,
    item: &str,
    needs_follow_up: bool,
) -> Result<(), String> {
    let tx = write_transaction(connection)?;
    if needs_follow_up {
        if let Some(mut work) = crate::durable_followups::store::progress(&tx, account, repo_id)? {
            if work.queue.pending() {
                card_handler::enqueue_new_stars_in(&tx, &[repo_id.to_owned()])?;
                work.queue = crate::durable_followups::store::Step::Done;
                work.save(&tx, account, false)?;
            }
        }
    }
    tx.execute(
        "UPDATE capture_star_imports SET state = 'imported'
         WHERE account_id = ?1 AND github_repository_id = ?2",
        params![account, github_id],
    )
    .map_err(|error| format!("收集箱入库状态保存失败：{error}"))?;
    tx.execute(
        "UPDATE inbox_items SET status = CASE WHEN status = 'archived' THEN status ELSE 'ready' END,
                 star_import_error = '', updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE account_id = ?1 AND star_github_repository_id = ?2 AND id = ?3",
        params![account, github_id, item],
    ).map_err(|error| format!("收集箱条目状态更新失败：{error}"))?;
    tx.commit()
        .map_err(|error| format!("收集入库结果提交失败：{error}"))
}

#[cfg(test)]
mod tests;
