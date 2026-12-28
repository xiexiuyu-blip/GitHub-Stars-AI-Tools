use super::{store, Runner};
use crate::{auth, github, readme_follow::FetchLimits, v2_ops::open_db, AppStorage};

/// 仅在恢复、迁移成功后运行，不扫描缺卡历史，也不调用旧仓全库刷新。
pub(crate) fn start(storage: AppStorage) {
    let Ok(storage) = storage.bind_github() else {
        return;
    };
    std::thread::spawn(move || {
        let Ok(_guard) = crate::acquire_background_task("恢复收藏后续步骤") else {
            return;
        };
        if let Err(error) = recover(
            &storage,
            |account| {
                let token = auth::require_github_token().map_err(|_| "等待重新连接 GitHub")?;
                let user = auth::verify_github_token(&token).map_err(|_| "等待账号验证成功")?;
                if user.id.to_string() != account {
                    return Err("GitHub 账号已切换".into());
                }
                Ok(token)
            },
            github::fetch_readme,
            &|_, _| {},
        ) {
            eprintln!("收藏后续步骤留待下次同步：{error}");
        }
    });
}

pub(crate) fn recover(
    storage: &AppStorage,
    verify: impl FnOnce(&str) -> Result<String, String>,
    fetch: impl Fn(&str, &str, &str) -> Result<Option<github::ReadmeDocument>, String> + Sync,
    committed: &(dyn Fn(&str, super::Phase) + Sync),
) -> Result<(), String> {
    let _use = storage.generation().enter()?;
    let Some(user) = storage.get_recent_github_account()? else {
        return Ok(());
    };
    let account = user.id.to_string();
    let conn = open_db(storage.database_path())?;
    if !store::current(&conn, &account)? {
        return Ok(());
    }
    let targets = store::targets(&conn, &account)?;
    if targets.is_empty() {
        return Ok(());
    }
    let mut remote = false;
    for (id, _) in targets {
        if !super::steps::has_readme(&conn, &id)?
            && store::progress(&conn, &account, &id)?.is_some_and(|w| w.readme.pending())
        {
            remote = true;
            break;
        }
    }
    drop(conn); // 后续会等待网络，不持 SQLite 连接；工作凭证仅阻止旧任务跨世代。
    let verified = remote.then(|| verify(&account)).transpose();
    let request = |id: &str, name: &str| match &verified {
        Ok(Some(token)) => fetch(token, id, name),
        _ => Err("等待账号验证成功".into()),
    };
    let runner = Runner {
        storage,
        account: &account,
        fetch: if matches!(verified, Ok(Some(_))) {
            Some(&request)
        } else {
            None
        },
        now: &std::time::Instant::now,
        limits: FetchLimits::for_new_stars(),
        committed,
    };
    runner.resume()?;
    verified.map(|_| ())
}
