use crate::{
    auth, capture, capture_source, card_handler, github, inbox_fetch, inbox_view, readme_follow,
    run_background_task, scenarios,
    storage::{upsert_starred_repository, AppStorage, StarUpsert},
    v2_ops, PostSyncFlow, PostSyncSteps, ReadmeFetcher,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[tauri::command]
pub(crate) fn commit_capture_batch(
    app_handle: tauri::AppHandle,
    text: String,
    source_context: Option<String>,
) -> Result<v2_ops::CaptureCommit, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    v2_ops::commit_capture(
        storage.database_path(),
        &text,
        source_context.as_deref().unwrap_or(""),
    )
}

#[tauri::command]
pub(crate) fn save_capture_source(
    app_handle: tauri::AppHandle,
    request: capture_source::SourceInput,
) -> Result<capture_source::SavedSource, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::save_source(storage.database_path(), request, "paste_batch")
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn get_capture_source(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<capture_source::SourceView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::get_source(storage.database_path(), &id)
}

#[tauri::command]
pub(crate) fn save_capture_source_body(
    app_handle: tauri::AppHandle,
    id: String,
    text: String,
) -> Result<capture_source::SourceView, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::save_body(storage.database_path(), &id, &text)
}

#[tauri::command]
pub(crate) fn collect_capture_candidates(
    app_handle: tauri::AppHandle,
    id: String,
    urls: Vec<String>,
) -> Result<capture_source::CollectedCandidates, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    capture_source::collect_candidates(storage.database_path(), &id, &urls)
}

#[tauri::command]
pub(crate) fn preview_capture(
    app_handle: tauri::AppHandle,
    text: String,
) -> Result<inbox_view::CapturePreview, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::preview_capture(storage.database_path(), &text)
}

#[tauri::command]
pub(crate) fn list_inbox(
    app_handle: tauri::AppHandle,
    status: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<inbox_view::InboxPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::list_inbox(storage.database_path(), status.as_deref(), limit, offset)
}

/// 读取收集箱里还没读过的公开链接。不登录、不带令牌，也不在启动时自动跑。
#[tauri::command]
pub(crate) async fn fetch_inbox_pending(
    app_handle: tauri::AppHandle,
    id: Option<String>,
) -> Result<inbox_fetch::FetchSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        inbox_fetch::fetch_pending(
            storage.database_path(),
            &inbox_fetch::SafePageFetcher,
            id.as_deref(),
            20,
        )
    })
    .await
    .map_err(|_| "收集箱读取失败".to_owned())?
}

#[tauri::command]
pub(crate) fn set_inbox_status(
    app_handle: tauri::AppHandle,
    id: String,
    status: String,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::set_inbox_status(storage.database_path(), &id, &status)
}

#[tauri::command]
pub(crate) fn set_inbox_note(
    app_handle: tauri::AppHandle,
    id: String,
    note: String,
) -> Result<(), String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    inbox_view::set_inbox_note(storage.database_path(), &id, &note)
}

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
    run_background_task("收藏收集箱仓库", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        star_inbox_for_account(&storage, &request, verified_token)
    })
    .await
}

fn star_inbox_for_account(
    storage: &AppStorage,
    request: &StarInboxRepositoryRequest,
    authenticate: impl FnOnce(&str) -> Result<String, String>,
) -> Result<StarInboxRepositoryResult, String> {
    let token = authenticate(&request.account_id)?;
    import_inbox_repository(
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
    let mut follow = PostSyncFlow {
        storage,
        account_id,
        emit: &|_| {},
        fetch,
        now: &std::time::Instant::now,
        new_star_limits: readme_follow::FetchLimits::for_new_stars(),
        limits: readme_follow::FetchLimits::for_sync(),
    };
    let repo_ids = std::slice::from_ref(repo_id);
    follow.fetch_new_star_readmes(repo_ids);
    scenarios::classify_new_repositories(storage.database_path(), repo_ids)?;
    Ok(())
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
    fn star(&self, full_name: &str) -> Result<(), String>;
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

    fn star(&self, full_name: &str) -> Result<(), String> {
        github::star_repository(self.0, full_name)
    }
}

struct InboxStarTarget {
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
            "SELECT i.normalized_url, i.star_github_repository_id, op.state, r.id,
                    COALESCE(r.retained_locally, 0), COALESCE(r.github_starred, 0)
             FROM inbox_items i
             LEFT JOIN capture_star_imports op
               ON op.account_id = i.account_id AND op.github_repository_id = i.star_github_repository_id
             LEFT JOIN repositories r ON r.id = i.repository_id AND r.account_id = i.account_id
             WHERE i.account_id = ?1 AND i.id = ?2 AND i.item_type = 'github_repository'",
            params![account, item],
            |row| Ok(InboxStarTarget {
                normalized_url: row.get(0)?,
                github_id: row.get(1)?,
                import_state: row.get(2)?,
                repository_id: row.get(3)?,
                retained_locally: row.get(4)?,
                github_starred: row.get(5)?,
            }),
        )
        .optional()
        .map_err(|error| format!("收集箱仓库读取失败：{error}"))?
        .ok_or_else(|| "当前收集箱中没有这条 GitHub 仓库。".to_owned())
}

fn import_inbox_repository(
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
        .ok_or_else(|| "请选择 GitHub 仓库首页。".to_owned())?;
    let name = link
        .normalized_url
        .strip_prefix("https://github.com/")
        .ok_or_else(|| "GitHub 仓库地址无效。".to_owned())?;
    let lookup = match &target.github_id {
        Some(id) => RepositoryLookup::Id(
            id.parse()
                .map_err(|_| "待同步的 GitHub 仓库 ID 无效。".to_owned())?,
        ),
        None => RepositoryLookup::Name(name),
    };
    let pending_sync = matches!(
        target.import_state.as_deref(),
        Some("starred_pending_sync" | "follow_up")
    );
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

    let operation = (|| {
        let mut repository = remote.repository(account, lookup)?;
        let github_id = repository
            .github_repository_id()
            .filter(|id| {
                repository.account_id == account
                    && target
                        .github_id
                        .as_deref()
                        .map_or(true, |stored| stored == *id)
            })
            .ok_or_else(|| "GitHub 返回的仓库 ID 与要收藏的仓库不一致。".to_owned())?
            .to_owned();
        result.github_repository_id = Some(github_id.clone());
        result.full_name = Some(repository.full_name.clone());
        remember_import_target(&mut connection, account, item, &github_id)?;

        let already_starred = remote.is_starred(&repository.full_name)?;
        if !already_starred {
            result.github_starred = false;
            result.status = ImportStatus::Failed;
            remote.star(&repository.full_name)?;
        }
        result.github_starred = true;
        result.status = ImportStatus::StarredPendingSync;
        save_remote_confirmation(&mut connection, account, &github_id, item, !already_starred)?;
        if !already_starred {
            let id = github_id
                .parse()
                .map_err(|_| "待同步的 GitHub 仓库 ID 无效。".to_owned())?;
            repository = remote.repository(account, RepositoryLookup::Id(id))?;
            if repository.account_id != account
                || repository.github_repository_id() != Some(github_id.as_str())
            {
                return Err("GitHub 返回的仓库 ID 与已收藏的仓库不一致。".to_owned());
            }
            result.full_name = Some(repository.full_name.clone());
        }

        let (repo_id, needs_follow_up) =
            store_imported_repository(&mut connection, &repository, &github_id, already_starred)?;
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
            needs_follow_up,
        )?;
        result.status = ImportStatus::Imported;
        Ok::<(), String>(())
    })();

    if let Err(error) = operation {
        let error: String = error.chars().take(500).collect();
        let failed = result.status == ImportStatus::Failed;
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
) -> Result<(), String> {
    let tx = write_transaction(connection)?;
    let changed = tx
        .execute(
            "UPDATE inbox_items SET star_github_repository_id = ?1
         WHERE account_id = ?2 AND id = ?3
           AND (star_github_repository_id IS NULL OR star_github_repository_id = ?1)",
            params![github_id, account, item],
        )
        .map_err(|error| format!("待同步仓库保存失败：{error}"))?;
    if changed != 1 {
        return Err("收集条目的仓库已变更，请重新打开收集箱。".to_owned());
    }
    tx.execute(
        "INSERT OR IGNORE INTO capture_star_imports(account_id, github_repository_id, state) VALUES (?1, ?2, 'pending')",
        params![account, github_id],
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
           AND (state = 'pending' OR (?3 AND state = 'imported'))",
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
    already_starred: bool,
) -> Result<(String, bool), String> {
    let tx = write_transaction(connection)?;
    let account = &repository.account_id;
    let state: String = tx.query_row(
        "SELECT state FROM capture_star_imports WHERE account_id = ?1 AND github_repository_id = ?2",
        params![account, github_id],
        |row| row.get(0),
    ).map_err(|error| format!("待同步记录读取失败：{error}"))?;
    let (repo_id, created) =
        upsert_starred_repository(&tx, repository, StarUpsert::Inbox { already_starred })?;
    let needs_follow_up = created || state == "follow_up";
    tx.execute(
        "UPDATE repositories SET retained_locally = 1 WHERE id = ?1 AND account_id = ?2",
        params![repo_id, account],
    )
    .map_err(|error| format!("本机留存保存失败：{error}"))?;
    tx.execute(
        "UPDATE inbox_items SET repository_id = ?1
         WHERE account_id = ?2 AND star_github_repository_id = ?3",
        params![repo_id, account, github_id],
    )
    .map_err(|error| format!("收集出处关联失败：{error}"))?;
    if needs_follow_up {
        tx.execute(
            "UPDATE capture_star_imports SET state = 'follow_up'
             WHERE account_id = ?1 AND github_repository_id = ?2",
            params![account, github_id],
        )
        .map_err(|error| format!("新仓库后续任务保存失败：{error}"))?;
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
    needs_follow_up: bool,
) -> Result<(), String> {
    let tx = write_transaction(connection)?;
    if needs_follow_up {
        card_handler::enqueue_new_stars_in_transaction(&tx, &[repo_id.to_owned()])?;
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
         WHERE account_id = ?1 AND star_github_repository_id = ?2",
        params![account, github_id],
    ).map_err(|error| format!("收集箱条目状态更新失败：{error}"))?;
    tx.commit()
        .map_err(|error| format!("收集入库结果提交失败：{error}"))
}

#[cfg(test)]
mod tests;
