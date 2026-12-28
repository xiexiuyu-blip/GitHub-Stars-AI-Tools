//! 首张卡已结算后补到 README，必须让真正的变更评估、认领和请求边界一起受测。
use super::*;
use crate::{
    ai::AiRequestConfig,
    card_handler::{self, RepoCardHandler},
    card_pipeline::{LlmClient, LlmError, LlmReply, LlmRequest},
    jobs::{self, JobHandler, JobRecord},
};
use std::{path::PathBuf, sync::Arc};
const DAILY: u64 = 100_000;
struct Late {
    db: Lab,
    ctl: PathBuf,
}

impl Late {
    fn claim(&self) -> Option<JobRecord> {
        let ctl = jobs::read_control(&self.ctl);
        let now = jobs::now_db_time();
        let gate = jobs::BudgetGate {
            paused: ctl.paused,
            unlimited: ctl.full_scan_active(&now),
            daily_budget_tokens: ctl.daily_budget_tokens,
            full_scan_periods: ctl
                .full_scan
                .iter()
                .map(|s| jobs::FullScanPeriod {
                    started_at: s.started_at.clone(),
                    finished_at: now.clone(),
                })
                .collect(),
        };
        let types = [jobs::ClaimCandidate {
            job_type: "repo_card".into(),
            spends_tokens: true,
        }];
        jobs::claim_next(&mut self.db.conn(), &now, &types, &gate).unwrap()
    }
    fn first() -> Self {
        let db = new_lab();
        let ctl = jobs::queue_control_path(db.0.database_path());
        let start = jobs::shift_db_time(&jobs::now_db_time(), -60).unwrap();
        jobs::begin_full_scan(&ctl, &start, 2).unwrap();
        jobs::set_daily_budget(&ctl, DAILY).unwrap();
        let env = Self { db, ctl };
        let db = &env.db;
        assert_eq!(
            run(&db.0, &incoming(), "sync", &|_, _| Err("timeout".into())).created_count,
            1
        );
        assert!(matches!(work(db, NEW).readme, Step::Retry(_)));
        let first = env.claim().unwrap();
        assert_eq!(first.target_id, NEW);
        let success = jobs::JobSuccess {
            estimated_tokens: 0,
            input_tokens: 100,
            output_tokens: 10,
            provider: "fixture".into(),
            model: "fake".into(),
            prompt_version: "old".into(),
            input_hash: "original".into(),
            skipped: false,
        };
        jobs::finish_job(
            db.0.database_path(),
            &first,
            &jobs::now_db_time(),
            Ok(success),
            0.,
        )
        .unwrap();
        db.sql(r#"INSERT INTO repo_ai_documents(repo_id,summary_zh,model,prompt_version,source_hash,generated_at,one_liner_zh,card_json)
       VALUES('1001:9','fixture','fake','old','original','2026-01-01','first','{"review_status":"suggested","form":"app"}');
       INSERT INTO categories(id,account_id,slug,name_zh,sort_order) VALUES ('cat','1001','content-creation','内容创作',1);"#);
        jobs::set_daily_budget(&env.ctl, 0).unwrap();
        env
    }
    fn replenish(&self) {
        let s = run(&self.db.0, &incoming(), "sync", &|id, _| {
            let mut d = doc(id);
            d.raw_markdown = "自动制作海报、封面，支持多图排版、批量修改尺寸。".repeat(80);
            Ok(Some(d))
        });
        assert_eq!(s.created_count, 0);
        assert_eq!(work(&self.db, NEW).readme, Step::Done);
    }
    fn ready() -> Self {
        let env = Self::first();
        env.replenish();
        env.replenish();
        assert_eq!(counts(&env.db), (1, 1, 2, 1));
        assert_eq!(env.db.conn().query_row("SELECT count(*) FROM ai_jobs WHERE target_id='1001:9' AND status='queued' AND priority=5 AND spend_authorized_until IS NULL",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        env
    }
    fn close(&self) {
        jobs::stop_full_scan(&self.db.conn(), &self.ctl, &jobs::now_db_time()).unwrap();
    }
    fn enable(&self) {
        jobs::set_daily_budget(&self.ctl, DAILY).unwrap();
    }
    fn switch(&self) {
        self.db
            .sql("UPDATE github_accounts SET updated_at='2031' WHERE id='2002'");
    }
    fn usage(&self) -> i64 {
        jobs::daily_tokens_used(
            &self.db.conn(),
            &jobs::read_control(&self.ctl),
            &jobs::now_db_time(),
        )
        .unwrap()
    }
    fn execute(&self, job: Option<JobRecord>, action: Action) -> (bool, usize, bool) {
        let Some(job) = job else {
            return (false, 0, false);
        };
        let hits = Arc::new(AtomicUsize::new(0));
        let model = Model {
            hits: hits.clone(),
            action,
            ctl: self.ctl.clone(),
        };
        let handler = RepoCardHandler::with_client_factory(
            Arc::new(|| {
                Ok(AiRequestConfig {
                    provider: "openai-compatible".into(),
                    api_key: "stub".into(),
                    base_url: None,
                    model: "test".into(),
                })
            }),
            Arc::new(move || Box::new(model.clone())),
        );
        let path = self.db.0.database_path();
        let result = handler.run(&job, path);
        let success = result.is_ok();
        jobs::finish_job(path, &job, &jobs::now_db_time(), result, 0.).unwrap();
        (true, hits.load(Ordering::SeqCst), success)
    }
}

#[derive(Clone, Copy)]
enum Action {
    Valid,
    Repair,
    LowerBudget,
}
#[derive(Clone)]
struct Model {
    hits: Arc<AtomicUsize>,
    action: Action,
    ctl: PathBuf,
}
impl LlmClient for Model {
    fn complete_json(&self, _: &LlmRequest) -> Result<LlmReply, LlmError> {
        let n = self.hits.fetch_add(1, Ordering::SeqCst);
        let invalid = n == 0 && !matches!(self.action, Action::Valid);
        if invalid && matches!(self.action, Action::LowerBudget) {
            jobs::set_daily_budget(&self.ctl, 0).unwrap();
        }
        let content = if invalid {
            "invalid".to_string()
        } else {
            serde_json::json!({
               "one_liner_zh":"制作海报与封面的工具","what_it_is":"批量为文章制作封面图片。",
               "form":"cli","primary_category":"content-creation","secondary_categories":[],
               "capabilities":[{"name_zh":"制作封面图"}],"problems_solved":["批量制作海报"],
               "how_to_try":"阅读项目安装说明","maturity":"usable","zh_friendly":true,
               "confidence":0.8,"keywords":["封面","海报","排版","批量","图片","设计"],
               "scenario_tags":[],"scenario_evidence":{}
            })
            .to_string()
        };
        Ok(LlmReply {
            content,
            input_tokens: Some(100),
            output_tokens: Some(10),
            model: Some("fake".into()),
        })
    }
}

mod scan;

#[test]
fn old_window_does_not_authorize_a_late_readme() {
    let env = Late::ready();
    assert_eq!(env.execute(env.claim(), Action::Valid), (false, 0, false));
}
#[test]
fn account_switch_blocks_late_claim() {
    let env = Late::ready();
    env.close();
    env.enable();
    env.switch();
    assert_eq!(env.execute(env.claim(), Action::Valid), (false, 0, false));
}
#[test]
fn zero_without_scan_and_pause_block_claim() {
    let env = Late::ready();
    env.close();
    assert!(env.claim().is_none());
    env.enable();
    jobs::set_paused(&env.ctl, true).unwrap();
    assert!(env.claim().is_none());
}
#[test]
fn after_claim_recheck_and_release_unspent_reservation() {
    for cause in ["switch", "pause", "unstar", "cancel", "zero"] {
        let env = Late::ready();
        env.enable();
        let job = env.claim().unwrap();
        match cause {
            "switch" => env.switch(),
            "pause" => jobs::set_paused(&env.ctl, true).unwrap(),
            "unstar" => {
                env.db.step(&[repo(2, NAME)]);
            }
            "cancel" => crate::v2_ops::cancel_job(env.db.0.database_path(), &job.id).unwrap(),
            _ => {
                jobs::set_daily_budget(&env.ctl, 0).unwrap();
            }
        }
        let retry = jobs::reserve_card_retry(
            env.db.0.database_path(),
            &job.id,
            job.attempts,
            job.reserved,
            0,
            10,
            25000,
        );
        assert_eq!(
            env.execute(Some(job), Action::Valid),
            (true, 0, false),
            "{cause}"
        );
        assert!(retry.is_err(), "{cause}");
        assert_eq!(env.usage(), 110, "{cause}");
    }
}
#[test]
fn only_ineligible_jobs_left_close_the_window() {
    let env = Late::ready();
    jobs::settle_full_scan(&env.db.conn(), &env.ctl, &jobs::now_db_time()).unwrap();
    let ctl = jobs::read_control(&env.ctl);
    assert!(ctl.full_scan.is_none());
    let last = ctl.last_full_scan.unwrap();
    assert_eq!(
        (last.reason.as_str(), last.remaining, last.tokens_used),
        ("completed", 0, 0)
    );
    assert!(env.claim().is_none());
    assert_eq!(env.usage(), 110);
}
#[test]
fn normal_daily_spend_and_repair_are_charged_once() {
    for (action, hits, success, usage) in [
        (Action::Valid, 1, true, 220),
        (Action::Repair, 2, true, 330),
        (Action::LowerBudget, 1, false, 220),
    ] {
        let env = Late::ready();
        env.enable();
        let job = env.claim().unwrap();
        assert_eq!(env.usage(), 110 + job.reserved);
        assert_eq!(env.execute(Some(job), action), (true, hits, success));
        assert_eq!(env.usage(), usage);
        env.replenish();
        assert_eq!(counts(&env.db).2, 2);
        env.close();
        assert_eq!(env.usage(), usage);
    }
}
#[test]
fn confirmed_first_card_is_untouched() {
    let env = Late::first();
    env.db.sql("UPDATE repo_ai_documents SET card_json=json_set(card_json,'$.review_status','confirmed') WHERE repo_id='1001:9'");
    env.replenish();
    assert_eq!(counts(&env.db).2, 1);
    let kept:bool=env.db.conn().query_row("SELECT source_hash='original' AND json_extract(card_json,'$.review_status')='confirmed' FROM repo_ai_documents WHERE repo_id='1001:9'",[],|r|r.get(0)).unwrap();
    assert!(kept);
}

#[test]
fn legacy_ordinary_rows_keep_explicit_grants_but_not_earlier_windows() {
    for priority in [3, 5] {
        let env = Late::ready();
        // 首段入队时使用无前缀随机 ID。移除新待办，验证旧库不需要补建记录。
        env.db.sql(&format!(
            "DELETE FROM jobs WHERE idempotency_key GLOB 'stars-follow:v1:*';
            UPDATE ai_jobs SET id='aabbccddeeff1234',priority={priority} WHERE status='queued'"
        ));
        assert!(env.claim().is_none());
        env.close();
        card_handler::request_regenerate(
            env.db.0.database_path(),
            &serde_json::json!({"ai":{"provider":"openai","model":"fake"}}),
            NEW,
            true,
        )
        .unwrap();
        env.switch();
        assert!(env.claim().is_none());
        env.db
            .sql("UPDATE github_accounts SET updated_at='2032' WHERE id='1001'");
        let job = env.claim().unwrap();
        assert_eq!(job.id, "aabbccddeeff1234");
        assert_eq!(env.execute(Some(job), Action::Valid), (true, 1, true));
    }
}
