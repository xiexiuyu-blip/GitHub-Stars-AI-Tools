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
    let valid: bool = c
        .query_row(
            "SELECT count(*)=1 AND min(id)=?1 AND min(connection_status)='connected'
        FROM github_accounts WHERE updated_at=(SELECT max(updated_at) FROM github_accounts)",
            [account],
            |r| r.get(0),
        )
        .map_err(|_| "账号状态读取失败。")?;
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
    let mut c = v2_ops::open_db(path)?;
    current(&c, account)?;
    let url: String = c
        .query_row(
            "SELECT url FROM local_targets WHERE id=?1 AND kind='项目'",
            [target],
            |r| r.get(0),
        )
        .map_err(|_| "本机没有这条项目记录。")?;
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
    identity::confirm_after_read(remote, account, id, name)?;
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
    crate::local_captures::confirm_project(&tx, target, &url, id)?;
    tx.commit().map_err(|_| "关联项目失败。")?;
    Ok(item)
}
