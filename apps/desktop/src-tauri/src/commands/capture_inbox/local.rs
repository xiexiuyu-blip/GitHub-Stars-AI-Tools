use super::*;
pub(crate) fn star(
    storage: &AppStorage,
    account: &str,
    target: &str,
    repair: bool,
) -> Result<StarInboxRepositoryResult, String> {
    let token = verified_token(account)?;
    let remote = GitHubStarRemote(&token);
    let item = bind(storage.database_path(), account, target, &remote)?;
    reconcile(
        if repair {
            Action::Reconcile
        } else {
            Action::Star
        },
        storage.database_path(),
        account,
        &item,
        &remote,
        |repo| {
            follow_new_inbox_repository(storage, account, &repo, &|id, name| {
                github::fetch_readme(&token, id, name)
            })
        },
    )
}

fn current(c: &Connection, account: &str) -> Result<(), String> {
    let valid = crate::local_captures::delivery::connected(c)?.as_deref() == Some(account);
    if !valid {
        return Err("请先连接当前 GitHub 账号。".into());
    }
    Ok(())
}

// 只关联项目首页。原文、备注和推荐人都不进入账号侧。
pub(super) fn bind(
    path: &Path,
    account: &str,
    target: &str,
    remote: &dyn StarRemote,
) -> Result<String, String> {
    let c = v2_ops::open_db(path)?;
    current(&c, account)?;
    let stored: Option<String> = c
        .query_row(
            "SELECT url FROM local_targets WHERE id=?1 AND kind='项目'",
            [target],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| "未能核对本机项目记录。")?;
    let url = if let Some(url) = stored {
        url
    } else {
        // 改名重收只保留原始推荐地址。点击收藏后，先用回执中的稳定 ID 复核本次预览。
        let (_, number) = crate::local_captures::active_discovery_alias(&c, target)?
            .ok_or("本机没有这条项目记录。")?;
        let repo = remote.repository(account, RepositoryLookup::Id(number))?;
        current(&c, account)?;
        let url = format!("https://github.com/{}", repo.full_name.to_ascii_lowercase());
        let current = capture::source_url_link(&url).map(crate::local_captures::candidates::target);
        if repo.account_id != account
            || repo.github_repository_id() != Some(number.to_string().as_str())
            || current.is_none_or(|t| t.kind != "项目" || t.id != target)
        {
            return Err("项目身份或名称已变化，请刷新后重试。".into());
        }
        url
    };
    let name = url
        .strip_prefix("https://github.com/")
        .filter(|_| {
            capture::source_url_link(&url)
                .is_some_and(|l| l.kind == "github_repo" && l.normalized_url == url)
        })
        .ok_or("请选择项目首页。")?;
    let repo = remote.repository(account, RepositoryLookup::Name(name))?;
    let id = repo
        .github_repository_id()
        .filter(|_| repo.account_id == account && repo.full_name.eq_ignore_ascii_case(name))
        .ok_or("项目已改名，请核对新地址。")?;
    current(&c, account)?;
    identity::confirm_after_read(remote, account, id, name)?;
    bind_identity(c, account, name, id, Some(target))
}

pub(crate) fn from_reading(
    storage: &AppStorage,
    account: &str,
    source: &crate::reading::source::Snapshot,
    repair: bool,
) -> Result<StarInboxRepositoryResult, String> {
    let path = storage.database_path();
    let c = v2_ops::open_db(path)?;
    current(&c, account)?;
    let token = verified_token(account)?;
    let remote = GitHubStarRemote(&token);
    identity::confirm_after_read(&remote, account, &source.repo_id, &source.full_name)?;
    let item = bind_identity(c, account, &source.full_name, &source.repo_id, None)?;
    reconcile(
        if repair {
            Action::Reconcile
        } else {
            Action::Star
        },
        path,
        account,
        &item,
        &remote,
        |repo| {
            follow_new_inbox_repository(storage, account, &repo, &|id, name| {
                github::fetch_readme(&token, id, name)
            })
        },
    )
}

pub(super) fn bind_identity(
    mut c: Connection,
    account: &str,
    name: &str,
    id: &str,
    target: Option<&str>,
) -> Result<String, String> {
    let url = format!("https://github.com/{name}");
    let tx = write_transaction(&mut c)?;
    current(&tx, account)?;
    tx.execute("INSERT INTO inbox_items(id,account_id,original_url,normalized_url,title,item_type)
        VALUES(lower(hex(randomblob(16))),?1,?2,?2,?3,'github_repository') ON CONFLICT(account_id,normalized_url) DO NOTHING",
        params![account,url,name]).map_err(|_|"无法关联收集箱。")?;
    let item:String=tx.query_row("SELECT id FROM inbox_items WHERE account_id=?1 AND normalized_url=?2 AND status<>'archived'",params![account,url],|r|r.get(0)).map_err(|_|"请先取消账号收集箱中该条目的归档。")?;
    let old = load_star_target(&tx, account, &item)?;
    let known = if old.github_id.is_some() {
        old.github_id
    } else {
        crate::inbox_identity::candidate(&tx, account, &item)?
    };
    if known.as_deref().is_some_and(|saved| saved != id) {
        return Err("原链接已指向其他项目，请核对。".into());
    }
    tx.execute(
        "UPDATE inbox_items SET star_github_repository_id=?1 WHERE id=?2",
        params![id, item],
    )
    .map_err(|_| "无法记录项目身份。")?;
    if let Some(target) = target {
        crate::local_captures::confirm_project(&tx, target, &url, id)?;
    }
    tx.commit().map_err(|_| "关联项目失败。")?;
    Ok(item)
}
