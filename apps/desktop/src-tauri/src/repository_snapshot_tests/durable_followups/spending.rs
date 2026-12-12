use super::*;
use crate::{
    ai::AiRequestConfig,
    card_handler::RepoCardHandler,
    card_pipeline::{LlmClient, LlmError, LlmErrorKind, LlmReply, LlmRequest},
    jobs::{self, JobHandler},
};
use std::sync::Arc;

struct Model(Arc<AtomicUsize>);
impl LlmClient for Model {
    fn complete_json(&self, _: &LlmRequest) -> Result<LlmReply, LlmError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(LlmError {
            kind: LlmErrorKind::Timeout,
            message: "替身停止".into(),
        })
    }
}

#[test]
fn recheck_before_model_and_retry_counts_reservation_in_older_window() {
    let db = new_lab();
    let path = db.0.database_path();
    let ctl = jobs::queue_control_path(path);
    let start = jobs::shift_db_time(&jobs::now_db_time(), -20).unwrap();
    jobs::begin_full_scan(&ctl, &start, 1).unwrap();
    db.step(&incoming());
    resume(&db, &|id, _| Ok(Some(doc(id))));
    let now = jobs::now_db_time();
    let gate = jobs::BudgetGate {
        paused: false,
        unlimited: true,
        daily_budget_tokens: 100000,
        full_scan_periods: vec![jobs::FullScanPeriod {
            started_at: start,
            finished_at: now.clone(),
        }],
    };
    let types = [jobs::ClaimCandidate {
        job_type: "repo_card".into(),
        spends_tokens: true,
    }];
    let job = jobs::claim_next(&mut db.conn(), &now, &types, &gate)
        .unwrap()
        .unwrap();
    assert_eq!(
        jobs::daily_tokens_used(&db.conn(), &jobs::read_control(&ctl), &now).unwrap(),
        job.reserved
    );
    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    let handler = RepoCardHandler::with_client_factory(
        Arc::new(|| {
            Ok(AiRequestConfig {
                provider: "openai-compatible".into(),
                api_key: "stub".into(),
                model: "test".into(),
                base_url: None,
            })
        }),
        Arc::new(move || Box::new(Model(count.clone()))),
    );
    jobs::set_daily_budget(&ctl, 0).unwrap();
    assert!(handler.run(&job, path).is_err());
    assert!(
        jobs::reserve_card_retry(path, &job.id, job.attempts, job.reserved, 0, 10, 25000).is_err()
    );
    jobs::set_daily_budget(&ctl, 100000).unwrap();
    jobs::set_paused(&ctl, true).unwrap();
    assert!(handler.run(&job, path).is_err());
    jobs::set_paused(&ctl, false).unwrap();
    db.sql("UPDATE github_accounts SET updated_at='2031' WHERE id='2002'");
    assert!(handler.run(&job, path).is_err());
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    db.sql("UPDATE github_accounts SET updated_at='2032' WHERE id='1001'");
    assert!(handler.run(&job, path).is_err());
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "有额度时确实走到同一个模型替身"
    );
}

#[test]
fn only_a_later_scan_can_cover_the_new_job() {
    let db = new_lab();
    db.step(&incoming());
    resume(&db, &|id, _| Ok(Some(doc(id))));
    let now = jobs::now_db_time();
    db.sql("UPDATE ai_jobs SET created_at='2020-01-01T00:00:00.000Z'");
    let gate = jobs::BudgetGate {
        paused: false,
        unlimited: true,
        daily_budget_tokens: 0,
        full_scan_periods: vec![jobs::FullScanPeriod {
            started_at: jobs::shift_db_time(&now, -1).unwrap(),
            finished_at: now.clone(),
        }],
    };
    let types = [jobs::ClaimCandidate {
        job_type: "repo_card".into(),
        spends_tokens: true,
    }];
    assert_eq!(
        jobs::claim_next(&mut db.conn(), &now, &types, &gate)
            .unwrap()
            .unwrap()
            .target_id,
        NEW
    );
}
