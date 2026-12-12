use super::*;
use crate::durable_followups::authorization;
use serde_json::json;

#[test]
fn explicitly_started_scan_covers_only_the_connected_accounts_backfill() {
    let db = new_lab();
    db.step(&incoming());
    db.sql("INSERT INTO categories(id,account_id,slug,name_zh,sort_order) VALUES ('cat','1001','content-creation','内容创作',1)");
    let path = db.0.database_path();
    let ctl = jobs::queue_control_path(path);
    let settings = json!({"ai":{"provider":"openai","model":"fake"}});
    let status = card_handler::start_full_scan(path, &settings, true).unwrap();
    assert_eq!(status.daily_budget_tokens, 0);
    let scan = status.full_scan.unwrap();
    assert_eq!((scan.total, scan.remaining, status.queued), (1, 1, 1));
    let env = Late { db, ctl };
    let job = env.claim().unwrap();
    assert_eq!(job.target_id, NEW);
    let extra = jobs::reserve_card_retry(
        env.db.0.database_path(),
        &job.id,
        job.attempts,
        job.reserved,
        0,
        10,
        25000,
    )
    .unwrap();
    assert!(extra > 0);
    assert_eq!(env.usage(), 0);
    assert_eq!(
        authorization::scan_tokens(&env.db.conn(), &scan.started_at).unwrap(),
        job.reserved + extra
    );
    assert_eq!(env.execute(Some(job), Action::Valid), (true, 1, true));
    let status = card_handler::automation_status(env.db.0.database_path(), &settings).unwrap();
    assert_eq!(status.last_full_scan.unwrap().tokens_used, 110);
    assert_eq!(env.usage(), 0);
    assert!(env.claim().is_none());
}

#[test]
fn retry_reserves_follow_the_parent_even_with_a_legacy_random_id() {
    for legacy in [false, true] {
        let env = Late::ready();
        if legacy {
            env.db
                .sql("UPDATE ai_jobs SET id='deadbeef01234567' WHERE status='queued'");
        }
        env.enable();
        let job = env.claim().unwrap();
        let extra = jobs::reserve_card_retry(
            env.db.0.database_path(),
            &job.id,
            job.attempts,
            job.reserved,
            0,
            10,
            25000,
        )
        .unwrap();
        assert!(extra > 0);
        assert_eq!(env.usage(), 110 + job.reserved + extra);
        assert_eq!(env.execute(Some(job), Action::Valid), (true, 1, true));
        assert_eq!(env.usage(), 220);
        assert_eq!(
            env.db
                .conn()
                .query_row("SELECT count(*) FROM ai_jobs", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            2
        );
    }
}

#[test]
fn an_inactive_account_cannot_enqueue_readme_changes() {
    let env = Late::first();
    resume(&env.db, &|id, _| {
        let mut d = doc(id);
        d.raw_markdown = "自动制作海报、封面，支持多图排版、批量修改尺寸。".repeat(80);
        Ok(Some(d))
    });
    env.switch();
    let evaluate = || {
        crate::readme_follow::enqueue_changed(env.db.0.database_path())
            .unwrap()
            .queued
    };
    assert_eq!(evaluate(), 0);
    env.db
        .sql("UPDATE github_accounts SET updated_at='2032' WHERE id='1001'");
    assert_eq!(evaluate(), 1);
    assert_eq!(evaluate(), 0);
    env.db.step(&[repo(2, NAME)]);
    assert_eq!(
        env.db
            .conn()
            .query_row(
                "SELECT count(*) FROM ai_jobs WHERE status='cancelled' AND target_id='1001:9'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}

#[test]
fn legacy_missing_scope_never_assigns_a_foreign_repo_to_the_current_account() {
    let db = new_lab();
    db.step(&incoming());
    let path = db.0.database_path();
    assert_eq!(crate::v2_ops::enqueue_missing_cards(path).unwrap(), 1);
    assert_eq!(counts(&db).2, 1);
    db.sql("UPDATE github_accounts SET updated_at='2031' WHERE id='2002'");
    assert_eq!(crate::v2_ops::enqueue_missing_cards(path).unwrap(), 1);
    let cross:i64=db.conn().query_row("SELECT count(*) FROM ai_jobs j JOIN repositories r ON r.id=j.target_id WHERE j.account_id<>r.account_id",[],|r|r.get(0)).unwrap();
    assert_eq!(cross, 0);
}
