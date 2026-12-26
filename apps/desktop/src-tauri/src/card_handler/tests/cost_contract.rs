use super::*;
#[test]
fn cost_contract_exposes_raw_preview_without_authorizing() {
    let db = TempDb::new("preview");
    prepare_many_runnable(&db, 10);
    let status =
        serde_json::to_value(automation_status(db.path(), &fs_settings()).unwrap()).unwrap();
    assert_eq!(open_jobs(&db), 0);
    assert_eq!(status["spendPreview"]["estimateTokens"], 90000);
    assert_eq!(status["spendPreview"]["stopTokens"], 360000);
}
#[test]
fn cost_contract_daily_zero_does_not_fund_rerank() {
    let dir = crate::spend_guard::testing::Dir::new();
    let _scope = dir.use_in_this_thread();
    jobs::begin_full_scan(
        &jobs::queue_control_path(dir.path()),
        &jobs::now_db_time(),
        10,
    )
    .unwrap();
    assert!(
        crate::spend_guard::solve_rerank(|| crate::spend_guard::check_before_request("测试"))
            .is_err()
    );
}
#[test]
fn cost_contract_cancelled_rerank_reconciles_same_request() {
    let dir = crate::spend_guard::testing::Dir::new();
    dir.control(r#"{"onDemandDailyBudgetTokens":50000}"#);
    let _scope = dir.use_in_this_thread();
    let _permit =
        crate::spend_guard::solve_rerank(|| crate::spend_guard::check_before_request("测试"))
            .unwrap();
    crate::spend_guard::before_send().unwrap();
    let c = open_db(dir.path()).unwrap();
    c.execute(
        "UPDATE ai_spend_requests SET status='cancelled' WHERE status='sent'",
        [],
    )
    .unwrap();
    crate::spend_guard::record_after_request("fake", "test", "p", "c", Some((700, 300))).unwrap();
    let result: (i64, String, i64) = c
        .query_row(
            "SELECT count(*),status,sum(input_tokens+output_tokens) FROM ai_spend_requests",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(result, (1, "cancelled".into(), 1000));
}
fn launch(db: &TempDb) -> crate::spend_contract::Preview {
    let p = automation_status(db.path(), &fs_settings())
        .unwrap()
        .spend_preview
        .unwrap();
    confirm_scan(db.path(), &fs_settings(), true, Some(&p.preview_id)).unwrap();
    p
}
fn claim(db: &TempDb) -> Option<JobRecord> {
    let ctl = jobs::read_control(&jobs::queue_control_path(db.path()));
    let now = jobs::now_db_time();
    let gate = jobs::BudgetGate {
        paused: ctl.paused,
        unlimited: ctl.full_scan_active(&now),
        daily_budget_tokens: ctl.daily_budget_tokens,
        full_scan_periods: ctl
            .full_scan
            .map(|s| jobs::FullScanPeriod {
                started_at: s.started_at,
                finished_at: now.clone(),
            })
            .into_iter()
            .collect(),
    };
    jobs::claim_next(
        &mut db.open(),
        &now,
        &[jobs::ClaimCandidate {
            job_type: "repo_card".into(),
            spends_tokens: true,
        }],
        &gate,
    )
    .unwrap()
}
#[test]
fn shared_samples_preview_and_execution_match() {
    let samples: Vec<Value> =
        serde_json::from_str(include_str!("../../../../src/lib/spend-samples.json")).unwrap();
    for v in samples {
        let db = TempDb::new("samples");
        let c = db.open();
        for n in 0..v["count"].as_i64().unwrap() {
            insert_repo(&c, &format!("acct:{n}"), "active");
        }
        let unit = v["sample"].as_i64().unwrap();
        if unit > 0 {
            for n in 0..50 {
                c.execute("INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,input_tokens) VALUES(?1,'acct','repo_card','repository',?1,'succeeded',?2)",params![format!("s{n}"),unit]).unwrap();
            }
        }
        let p = launch(&db);
        assert_eq!(p.estimate_tokens, v["estimateTokens"].as_i64().unwrap());
        let ctl = jobs::read_control(&jobs::queue_control_path(db.path()));
        let started = ctl.full_scan.map(|v| v.started_at).unwrap_or_else(|| {
            let last = ctl.last_full_scan.unwrap();
            assert_eq!(last.reason, "ceiling");
            last.started_at
        });
        assert_eq!(
            crate::spend_contract::limit(&c, &started).unwrap(),
            v["stopTokens"].as_i64()
        );
        assert_eq!(claim(&db).is_some(), p.stop_tokens >= 12000);
    }
}
#[test]
fn same_count_different_ids_expiry_and_replay_are_refused() {
    let db = TempDb::new("stale");
    let c = db.open();
    insert_repo(&c, "acct:1", "active");
    let preview = |at: &str| {
        crate::spend_contract::preview(&c, at)
            .unwrap()
            .unwrap()
            .preview_id
    };
    let send = |v: &str| confirm_scan(db.path(), &fs_settings(), true, Some(v));
    let now = jobs::now_db_time();
    assert!(send(&preview(&jobs::shift_db_time(&now, -301).unwrap())).is_err());
    let before = preview(&now);
    c.execute("UPDATE repositories SET sync_status='removed'", [])
        .unwrap();
    insert_repo(&c, "acct:2", "active");
    assert!(send(&before).is_err());
    assert_eq!(open_jobs(&db), 0);
    let p = launch(&db);
    let start = send(&p.preview_id).unwrap().full_scan.unwrap().started_at;
    let control = jobs::queue_control_path(db.path());
    assert_eq!(
        jobs::read_control(&control).full_scan.unwrap().started_at,
        start
    );
    jobs::stop_full_scan(&c, &control, &jobs::now_db_time()).unwrap();
    assert!(send(&p.preview_id).is_err());
    assert!(claim(&db).is_none());
}
#[test]
fn batch_freezes_job_ids_and_atomic_last_slot() {
    let db = TempDb::new("slot");
    let c = db.open();
    for n in 1..=3 {
        insert_repo(&c, &format!("acct:{n}"), "active");
    }
    let p = launch(&db);
    let first = claim(&db).expect("首笔支出应由本批认领");
    let start = jobs::read_control(&jobs::queue_control_path(db.path()))
        .full_scan
        .unwrap()
        .started_at;
    let spent = p.stop_tokens - 12000;
    assert_eq!(c.execute(
        "UPDATE ai_jobs SET status='failed',finished_at=started_at,input_tokens=?1 WHERE id=?2 AND status='running'",
        params![spent, first.id],
    ).unwrap(), 1);
    assert_eq!(authorization::scan_tokens(&c, &start).unwrap(), spent);
    insert_repo(&c, "acct:4", "active");
    c.execute("INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,priority,created_at) VALUES('late','acct','repo_card','repository','acct:4','queued',0,'2001')",[]).unwrap();
    let barrier = std::sync::Barrier::new(2);
    let run = || {
        barrier.wait();
        claim(&db)
    };
    let mut claimed = thread::scope(|s| {
        let a = s.spawn(run);
        let b = run();
        [a.join().unwrap(), b]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
    });
    assert_eq!(claimed.len(), 1);
    let j = claimed.remove(0);
    assert_ne!(j.id, "late");
    assert!(authorization::before_request(db.path(), &j).is_ok());
    assert!(jobs::reserve_card_retry(db.path(), &j.id, j.attempts, 12000, 0, 700, 12000).is_err());
    c.execute(
        "UPDATE repositories SET sync_status='removed' WHERE id=?1",
        [&j.target_id],
    )
    .unwrap();
    assert!(authorization::before_request(db.path(), &j).is_err());
}

#[test]
fn restart_repairs_failed_settlement_exactly_once() {
    let db = TempDb::new("settle");
    let c = db.open();
    insert_repo(&c, "acct:1", "active");
    launch(&db);
    let j = claim(&db).unwrap();
    c.execute_batch("CREATE TRIGGER reject_finish BEFORE UPDATE OF input_tokens ON ai_jobs BEGIN SELECT raise(ABORT,'write fail'); END;").unwrap();
    let now = jobs::now_db_time();
    let r = Ok(JobSuccess {
        estimated_tokens: 0,
        input_tokens: 700,
        output_tokens: 300,
        model: "test".into(),
        provider: "fake".into(),
        prompt_version: "v1".into(),
        input_hash: "h".into(),
        skipped: false,
    });
    assert!(jobs::finish_job(db.path(), &j, &now, r, 0.).is_err());
    assert!(jobs::spend_blocked_by_unsettled(&c).unwrap());
    assert!(jobs::recover_running_jobs(&db.open(), &now).is_err());
    c.execute_batch("DROP TRIGGER reject_finish").unwrap();
    for _ in 0..2 {
        jobs::recover_running_jobs(&db.open(), &now).unwrap();
        assert!(!jobs::spend_blocked_by_unsettled(&c).unwrap());
        assert_eq!(
            cell_i64(&c, "SELECT sum(input_tokens+output_tokens) FROM ai_jobs"),
            1000
        );
        assert_eq!(open_jobs(&db), 0);
    }
}
#[test]
fn cancelled_late_reply_is_idempotent() {
    let db = TempDb::new("cancel");
    let c = db.open();
    insert_repo(&c, "acct:1", "active");
    launch(&db);
    let j = claim(&db).unwrap();
    c.execute(
        "UPDATE ai_jobs SET status='cancelled',finished_at=updated_at WHERE status='running'",
        [],
    )
    .unwrap();
    for _ in 0..2 {
        let r = Ok(JobSuccess {
            estimated_tokens: 0,
            input_tokens: 17000,
            output_tokens: 300,
            model: "test".into(),
            provider: "fake".into(),
            prompt_version: "v1".into(),
            input_hash: "h".into(),
            skipped: false,
        });
        assert!(!jobs::finish_job(db.path(), &j, &jobs::now_db_time(), r, 0.).unwrap());
        assert_eq!(
            cell_i64(
                &c,
                "SELECT sum(input_tokens+output_tokens) FROM ai_jobs WHERE status='cancelled'"
            ),
            17300
        );
    }
}
#[test]
fn two_replies_preserve_seven_hundred_and_three_hundred_after_save_failure() {
    for (budget, requests, tokens) in [(12000, 1, 700), (80000, 2, 1000)] {
        let db = TempDb::new("repair-cost");
        prepare_runnable(&db);
        let c = db.open();
        jobs::set_daily_budget(&jobs::queue_control_path(db.path()), budget).unwrap();
        c.execute_batch("INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status) VALUES('job-1','acct','repo_card','repository','r1','queued');
 CREATE TRIGGER fail_save BEFORE INSERT ON repo_ai_documents BEGIN SELECT raise(ABORT,'no space');END;").unwrap();
        let (handler, calls) = scripted(
            Ok(ok_config()),
            vec![
                reply("{", "test", 600, 100),
                reply(&valid_json(), "test", 200, 100),
            ],
        );
        let j = claim(&db).unwrap();
        assert_eq!(j.reserved, 12000);
        let r = handler.run(&j, db.path());
        assert!(r.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), requests);
        jobs::finish_job(db.path(), &j, &jobs::now_db_time(), r, 0.).unwrap();
        assert_eq!(
            cell_i64(&c, "SELECT sum(input_tokens+output_tokens) FROM ai_jobs"),
            tokens
        );
    }
}
#[test]
fn one_off_repeated_confirm_does_not_extend_or_cover_neighbor() {
    for minute in [29, 31] {
        let db = TempDb::new("single");
        let mut c = db.open();
        seed_confirmed(&c, "acct:1");
        insert_repo(&c, "acct:2", "active");
        enqueue_new_stars(db.path(), &["acct:2".into()]).unwrap();
        let now = jobs::now_db_time();
        let start = || request_regenerate(db.path(), &configured_ai(), "acct:1", true).unwrap();
        start();
        let until = || {
            c.query_row(
                "SELECT spend_authorized_until FROM ai_jobs WHERE target_id='acct:1'",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap()
        };
        let original = until();
        start();
        assert_eq!(original, until());
        let gate = jobs::BudgetGate {
            paused: false,
            unlimited: false,
            daily_budget_tokens: 0,
            full_scan_periods: vec![],
        };
        let candidate = jobs::ClaimCandidate {
            job_type: "repo_card".into(),
            spends_tokens: true,
        };
        let claimed = jobs::claim_next(
            &mut c,
            &jobs::shift_db_time(&now, 60 * minute).unwrap(),
            &[candidate],
            &gate,
        )
        .unwrap();
        assert_eq!(
            claimed.map(|j| j.target_id),
            (minute == 29).then(|| "acct:1".to_owned())
        );
    }
}

mod expired_redo;
mod ownership;
mod queue_sends;

#[test]
fn b2_cost_contract_v3_restart_read_and_confirm_exact_members() {
    let db = TempDb::new("v3-upgrade");
    let c = db.open();
    seed_catalog(&c);
    for id in ["r1", "r2", "r3"] {
        insert_repo(&c, id, "active");
        insert_readme(&c, id);
        insert_card(&c, id, &valid_json(), 2, "old");
    }
    confirm_card(db.path(), "r3").unwrap();
    c.execute_batch("UPDATE repo_ai_documents SET prompt_version='card-v3',one_liner_zh='旧版说明';
    INSERT INTO annotations(repo_id,account_id,note_md,read_status) VALUES('r1','acct','试用哨兵','in_use');").unwrap();
    let store = crate::storage::AppStorage::for_test(db.path().to_owned());
    let detail = |id: &str| crate::library_view::get_library_detail(db.path(), id).unwrap();
    let original = detail("r1").trial.unwrap();
    let saved = store
        .save_trial_record(&crate::storage::trial::TrialChange {
            original,
            note: None,
            tags: Some(vec!["人工标签".into()]),
        })
        .unwrap();
    let kept = read_card_json(&c, "r3").unwrap();
    drop(c);
    jobs::set_daily_budget(&jobs::queue_control_path(db.path()), 100_000).unwrap();
    for _ in 0..2 {
        jobs::recover_running_jobs(&db.open(), &jobs::now_db_time()).unwrap();
        assert_eq!(
            automation_status(db.path(), &fs_settings())
                .unwrap()
                .needs_organizing,
            2
        );
        assert!(serde_json::to_string(&detail("r1"))
            .unwrap()
            .contains("旧版说明"));
        for scope in ["missing", "outdated"] {
            assert_eq!(enqueue_cards_for_scope(db.path(), scope).unwrap(), 0);
        }
        assert!(claim(&db).is_none());
    }
    assert_eq!(cell_i64(&db.open(), "SELECT count(*) FROM ai_jobs"), 0);
    let p = launch(&db);
    assert_eq!(p.count, 2);
    let (handler, calls) = scripted(
        Ok(ok_config()),
        vec![
            reply(&valid_json(), "fixture", 100, 20),
            reply(&valid_json(), "fixture", 100, 20),
        ],
    );
    let mut ran = Vec::new();
    while let Some(job) = claim(&db) {
        assert!(ran.len() < 2);
        ran.push(job.target_id.clone());
        let result = handler.run(&job, db.path()).unwrap();
        assert!(!result.skipped);
        assert!(jobs::finish_job(db.path(), &job, &now_stamp(), Ok(result), 0.).unwrap());
    }
    ran.sort();
    assert_eq!(ran, ["r1", "r2"]);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        cell_i64(
            &db.open(),
            "SELECT count(*) FROM repo_ai_documents WHERE prompt_version='card-v4'"
        ),
        2
    );
    assert_eq!(read_card_json(&db.open(), "r3").unwrap(), kept);
    assert_eq!(detail("r1").trial.unwrap(), saved);
    assert_eq!(
        cell_string(
            &db.open(),
            "SELECT read_status FROM annotations WHERE repo_id='r1'"
        ),
        "in_use"
    );
}

#[test]
fn b2_cost_contract_v4_typical_initial_request_fits_single_reservation() {
    let db = TempDb::new("prompt-budget");
    prepare_runnable(&db);
    let request =
        card_pipeline::build_prompt(&card_pipeline::load_card_input(&db.open(), "r1").unwrap());
    let input = crate::spend_guard::estimate_tokens(&request.system)
        + crate::spend_guard::estimate_tokens(&request.user);
    let total = input + u64::from(request.max_output_tokens);
    eprintln!("v4 sample estimated input {input}, total {total}");
    assert!(total <= jobs::CLAIM_RESERVE_TOKENS as u64);
}
