use super::{load, snapshot, Action, Snapshot, STALE};
use crate::{
    durable_followups::{
        locks,
        steps::{self, Phase, Target},
        store::Step,
    },
    github::ReadmeDocument,
    jobs, scenarios, v2_ops,
};
use rusqlite::TransactionBehavior;
use std::path::Path;

fn check(s: &Snapshot, action: Action, version: &str) -> Result<(), String> {
    let p = &s.progress;
    let step = match action {
        Action::Readme => &p.readme,
        Action::Classify => &p.classify,
        Action::Queue => &p.queue,
        Action::Card => &p.card,
    };
    if version != p.version || !step.retryable {
        return Err(STALE.into());
    }
    Ok(())
}
pub(crate) fn retry(
    path: &Path,
    account: &str,
    id: &str,
    action: Action,
    version: &str,
    fetch: impl FnOnce(&str, &str) -> Result<Option<ReadmeDocument>, String>,
) -> Result<(), String> {
    let _lock = locks::acquire(path, Some(id))?.ok_or("正在处理收藏，请稍后再试")?;
    let s = load(path, account, id)?;
    check(&s, action, version)?;
    if action == Action::Card {
        // 只复用该项目已失败的行，不新增授权、清空用量或重做确认卡。
        let mut conn = v2_ops::open_db(path)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| STALE)?;
        let ctl = jobs::read_control(&jobs::queue_control_path(path));
        let fresh = snapshot(&tx, &ctl, account, id)?;
        check(&fresh, action, version)?;
        let job = fresh.job.ok_or(STALE)?;
        if v2_ops::retry_failed_row(&tx, &job.id, &jobs::day_ago_db_time())? != 1 {
            return Err(STALE.into());
        }
        tx.commit().map_err(|_| "重新排队失败")?;
        super::changed(id);
        return Ok(());
    }
    let work = s.work.ok_or(STALE)?;
    let target = Target {
        session: None,
        path,
        account,
        repo: id,
        name: &s.name,
        batch: &work.batch,
    };
    let result = match action {
        Action::Readme => {
            if steps::has_readme(&v2_ops::open_db(path)?, id)? {
                target.apply(Phase::Readme, |_| Ok((Step::Done, false)))
            } else {
                match fetch(id, &s.name) {
                    Ok(Some(doc)) => target.readme(&doc),
                    Ok(None) => target.apply(Phase::Readme, |_| {
                        Ok((Step::Skipped("仓库没有 README".into()), false))
                    }),
                    Err(error) if error == super::SWITCHED => return Err(error),
                    Err(_) => target.apply(Phase::Readme, |_| {
                        Ok((
                            Step::Retry("暂时读不到项目说明，请检查网络后重试".into()),
                            false,
                        ))
                    }),
                }
            }
        }
        Action::Classify => {
            target.classify(scenarios::seed_for_account(path, Some(account)).is_ok())
        }
        Action::Queue => target.queue(),
        Action::Card => return Err(STALE.into()),
    };
    result
        .map_err(|_| "这一步没有完成，请稍后再试")?
        .ok_or(STALE)?;
    Ok(())
}
