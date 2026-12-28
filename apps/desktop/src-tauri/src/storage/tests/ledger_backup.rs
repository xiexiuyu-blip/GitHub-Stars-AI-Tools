//! ARCH-03-3.LEDGER-01 / BACKUP-01。只调用本地存储 API；不用 worker、网络或凭据。
use crate::{
    backup::{self, BackupKind},
    capture_source::{self, SourceInput},
    card_handler,
    db::migrations,
    github::StarredRepository,
    inbox_view, jobs, library_view, repository_snapshot, spend_contract,
    storage::AppStorage,
    test_scratch::Scratch,
    v2_ops,
};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::{json, Value};
use std::path::Path;

const ACCOUNT: &str = "1001";
const REPO: &str = "1001:42";
const BATCH_REPO: &str = "1001:43";
const FEEDBACK: &str = "人工反馈：O'Brien，100% 可用";
const POST: &str = "https://example.invalid/post";
const ORIGINAL_TARGET: &str = "https://github.com/fixture/original";

fn fixture() -> (Scratch, AppStorage) {
    let db = Scratch::database();
    migrations::migrate_database(&db).unwrap();
    migrations::insert_named_test_account(&db, ACCOUNT, "fixture");
    let storage = AppStorage::for_test(db.to_path_buf());
    sync(&storage, &[(REPO, "original")]);
    (db, storage)
}

fn sync(storage: &AppStorage, rows: &[(&str, &str)]) {
    let repos: Vec<_> = rows
        .iter()
        .map(|&(id, name)| {
            let full_name = format!("fixture/{name}");
            StarredRepository {
                id: id.into(),
                account_id: ACCOUNT.into(),
                owner: "fixture".into(),
                name: name.into(),
                html_url: format!("https://github.com/{full_name}"),
                full_name,
                description: None,
                language: None,
                topics_json: "[]".into(),
                stars_count: 1,
                forks_count: 0,
                starred_at: "2026-01-01T00:00:00Z".into(),
                pushed_at: None,
                license_spdx: None,
                license_name: None,
                archived: None,
            }
        })
        .collect();
    repository_snapshot::commit_snapshot(storage, ACCOUNT, &repos).unwrap();
}

fn scalar(c: &Connection, sql: &str) -> i64 {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn integrity(c: &Connection) {
    let messages: Vec<String> = c
        .prepare("PRAGMA integrity_check")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(messages, ["ok"]);
    assert_eq!(
        scalar(c, "SELECT count(*) FROM pragma_foreign_key_check"),
        0
    );
}

fn check_feedback(c: &Connection) {
    assert_eq!(scalar(c, "SELECT count(*) FROM usage_log"), 1);
    let count: i64 = c
        .query_row(
            "SELECT count(*) FROM usage_log WHERE account_id=?1 AND entity_type='repository'
             AND entity_id=?2 AND verdict='useful' AND note=?3 AND via='ui'",
            params![ACCOUNT, REPO, FEEDBACK],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}

fn job_state(c: &Connection, id: &str, repo: &str) -> (String, i64, i64, i64) {
    c.query_row(
        "SELECT status,attempts,input_tokens,output_tokens FROM ai_jobs
         WHERE id=?1 AND account_id=?2 AND target_type='repository' AND target_id=?3 AND job_type='repo_card'",
        params![id, ACCOUNT, repo],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .unwrap()
}

fn preview(path: &Path, settings: &Value) -> spend_contract::Preview {
    let p = card_handler::automation_status(path, settings)
        .unwrap()
        .spend_preview
        .unwrap();
    assert_eq!(p.account_id, ACCOUNT);
    assert_eq!(p.count, 1);
    p
}

struct Batch {
    preview: spend_contract::Preview,
    start: String,
    job: String,
}

impl Batch {
    fn confirm(path: &Path, settings: &Value, p: spend_contract::Preview, repo: &str) -> Self {
        let scan = card_handler::confirm_scan(path, settings, true, Some(&p.preview_id))
            .unwrap()
            .full_scan
            .unwrap();
        assert_eq!((scan.total, scan.remaining), (1, 1));
        let job = v2_ops::open_db(path).unwrap().query_row(
            "SELECT id FROM ai_jobs WHERE account_id=?1 AND target_id=?2 AND job_type='repo_card'
             AND target_type='repository' AND status='queued'",
            params![ACCOUNT, repo],
            |r| r.get(0),
        ).unwrap();
        Self {
            preview: p,
            start: scan.started_at,
            job,
        }
    }

    fn check(&self, c: &Connection, repo: &str, revoked: bool) {
        assert_eq!(
            scalar(
                c,
                "SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'spend-batch:v1:*'"
            ),
            1
        );
        assert_eq!(
            scalar(
                c,
                "SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'spend-member:v1:*'"
            ),
            1
        );
        let (receipt, member): (String, String) = c.query_row(
            "SELECT b.payload_json,m.payload_json FROM jobs b JOIN jobs m ON m.account_id=b.account_id
             WHERE b.idempotency_key='spend-batch:v1:'||?1 AND b.account_id=?2
               AND m.idempotency_key='spend-member:v1:'||?1||':'||?3
               AND b.type='summarize' AND m.type='summarize' AND b.status='succeeded' AND m.status='succeeded'",
            params![self.start, ACCOUNT, self.job],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap();
        let receipt: Value = serde_json::from_str(&receipt).unwrap();
        assert_eq!(receipt["preview"], json!(&self.preview));
        assert_eq!(receipt["start"], self.start);
        assert_eq!(
            receipt["until"],
            jobs::shift_db_time(&self.start, jobs::FULL_SCAN_SECS).unwrap()
        );
        assert_eq!(
            receipt["revokedByRestore"],
            if revoked { json!(1) } else { Value::Null }
        );
        assert_eq!(
            serde_json::from_str::<Value>(&member).unwrap(),
            json!({"job": self.job, "repo": repo})
        );
        assert_eq!(
            spend_contract::limit(c, &self.start).unwrap(),
            Some(if revoked {
                -1
            } else {
                self.preview.stop_tokens
            })
        );
    }
}

// 两个夹具均从空控制文件开始，没有先前结束的全量时段。
fn claim_card(
    c: &mut Connection,
    now: &str,
    control: &jobs::QueueControl,
) -> Option<jobs::JobRecord> {
    let gate = jobs::BudgetGate {
        paused: control.paused,
        daily_budget_tokens: control.daily_budget_tokens,
        unlimited: control.full_scan_active(now),
        full_scan_periods: control
            .full_scan
            .iter()
            .map(|s| jobs::FullScanPeriod {
                started_at: s.started_at.clone(),
                finished_at: now.to_owned(),
            })
            .collect(),
    };
    jobs::claim_next(
        c,
        now,
        &[jobs::ClaimCandidate {
            job_type: "repo_card".into(),
            spends_tokens: true,
        }],
        &gate,
    )
    .unwrap()
}

fn billed(input_tokens: u64, output_tokens: u64) -> jobs::JobSuccess {
    jobs::JobSuccess {
        estimated_tokens: 0,
        input_tokens,
        output_tokens,
        provider: "fixture".into(),
        model: "offline".into(),
        prompt_version: "fixture".into(),
        input_hash: "fixture".into(),
        skipped: false,
    }
}

#[test]
fn ledger_01_confirmation_and_interrupted_settlement_reconcile_once() {
    let (db, _storage) = fixture();
    let settings = json!({"ai":{"provider":"fixture","model":"offline"}});
    let mut c = v2_ops::open_db(&db).unwrap();
    // usage_log 是用户反馈。同一反馈重复提交不能创建第二行，更不能触发整理或计费。
    for _ in 0..2 {
        v2_ops::log_usage(&db, REPO, "useful", FEEDBACK, "ui").unwrap();
    }
    let p = preview(&db, &settings);
    let confirm = |yes, token: &str| card_handler::confirm_scan(&db, &settings, yes, Some(token));
    assert!(confirm(false, &p.preview_id).unwrap_err().contains("确认"));
    let expired_at = jobs::shift_db_time(&jobs::now_db_time(), -301).unwrap();
    let expired = spend_contract::preview(&c, &expired_at).unwrap().unwrap();
    assert_eq!(
        confirm(true, &expired.preview_id).unwrap_err(),
        spend_contract::STALE
    );
    check_feedback(&c);
    assert_eq!(scalar(&c, "SELECT count(*) FROM ai_jobs"), 0);

    // 在收据写入之后、写成员时中断：确认事务不得泄漏任务、收据或控制文件授权。
    c.execute_batch(
        "CREATE TRIGGER interrupt_member BEFORE INSERT ON jobs
        WHEN NEW.idempotency_key GLOB 'spend-member:v1:*'
        BEGIN SELECT RAISE(ABORT,'fixture-member'); END;",
    )
    .unwrap();
    assert_eq!(
        confirm(true, &p.preview_id).unwrap_err(),
        spend_contract::STALE
    );
    let ctl = jobs::queue_control_path(&db);
    assert!(jobs::read_control(&ctl).full_scan.is_none());
    assert_eq!(scalar(&c, "SELECT count(*) FROM ai_jobs"), 0);
    assert_eq!(
        scalar(
            &c,
            "SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'spend-*'"
        ),
        0
    );
    c.execute_batch("DROP TRIGGER interrupt_member").unwrap();

    let batch = Batch::confirm(&db, &settings, p, REPO);
    batch.check(&c, REPO, false);
    let start = batch.start.as_str();
    let id = batch.job.as_str();
    assert_eq!(job_state(&c, id, REPO), ("queued".into(), 0, 0, 0));
    let authorized = jobs::read_control(&ctl);
    assert_eq!(authorized.daily_budget_tokens, 0);
    let job = claim_card(&mut c, start, &authorized).unwrap();
    assert_eq!(job.id, id);
    assert_eq!(job.reserved, jobs::CLAIM_RESERVE_TOKENS);
    assert_eq!(
        job_state(&c, id, REPO),
        ("running".into(), 1, jobs::CLAIM_RESERVE_TOKENS, 0)
    );

    c.execute_batch("CREATE TRIGGER interrupt_settle BEFORE UPDATE OF input_tokens ON ai_jobs
        WHEN NEW.status IN ('succeeded','failed') BEGIN SELECT RAISE(ABORT,'fixture-settlement'); END;").unwrap();
    let outcome = billed(700, 300);
    let error = jobs::finish_job(&db, &job, start, Ok(outcome.clone()), 0.0).unwrap_err();
    assert!(error.contains("fixture-settlement"), "{error}");
    let check_unsettled = |c: &Connection| {
        assert!(jobs::spend_blocked_by_unsettled(c).unwrap());
        let due: i64 = c.query_row(
            "SELECT count(*) FROM jobs WHERE idempotency_key='spend-due:v1:'||json_extract(payload_json,'$.claim') AND account_id=?2
             AND type='summarize' AND status='pending' AND json_extract(payload_json,'$.id')=?1
             AND json_extract(payload_json,'$.nonce')=?4 AND json_extract(payload_json,'$.confirmed')=1
             AND json_extract(payload_json,'$.attempt')=1 AND json_extract(payload_json,'$.reserved')=?3
             AND json_extract(payload_json,'$.input')=700 AND json_extract(payload_json,'$.output')=300
             AND json_extract(payload_json,'$.keep')=0",
            params![id, ACCOUNT, jobs::CLAIM_RESERVE_TOKENS, job.claim_nonce],
            |r| r.get(0),
        ).unwrap();
        assert_eq!(due, 1);
        assert_eq!(
            job_state(c, id, REPO),
            ("running".into(), 1, jobs::CLAIM_RESERVE_TOKENS, 0)
        );
        check_feedback(c);
    };
    check_unsettled(&c);
    drop(c);

    // 第一次重开仍不可写：原预留、补记凭据和阻塞状态必须一起保留。
    {
        let c = v2_ops::open_db(&db).unwrap();
        let error = jobs::recover_running_jobs(&c, start).unwrap_err();
        assert!(error.contains("fixture-settlement"), "{error}");
        check_unsettled(&c);
        c.execute_batch("DROP TRIGGER interrupt_settle").unwrap();
    }
    // 本次回执给出了输入、输出；重复启动及迟到的同一回包都不得再收费。
    for _ in 0..2 {
        let mut c = v2_ops::open_db(&db).unwrap();
        assert_eq!(jobs::recover_running_jobs(&c, start).unwrap(), 0);
        assert!(!jobs::spend_blocked_by_unsettled(&c).unwrap());
        assert_eq!(
            scalar(
                &c,
                "SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'spend-due:v1:*'"
            ),
            0
        );
        assert!(!jobs::finish_job(&db, &job, start, Ok(outcome.clone()), 0.0).unwrap());
        assert!(claim_card(&mut c, start, &authorized).is_none());
        assert_eq!(job_state(&c, id, REPO), ("failed".into(), 1, 700, 300));
        assert_eq!(scalar(&c, "SELECT count(*) FROM ai_jobs"), 1);
        assert_eq!(jobs::tokens_used_in_last_day(&db, start).unwrap(), 1000);
        check_feedback(&c);
        integrity(&c);
    }
}

struct Version<'a> {
    name: &'a str,
    note: &'a str,
    reading: &'a str,
    tag: &'a str,
    summary: &'a str,
    post_body: &'a str,
    post_note: &'a str,
    old_names: &'a [&'a str],
}

struct Grants {
    batch: Batch,
    paid: String,
    single: String,
    single_until: String,
}

// 一笔已结算的单张费用、一份仍可用的单张授权，以及另一仓独立的全量授权。
fn backup_grants(db: &Path, settings: &Value) -> Grants {
    let mut c = v2_ops::open_db(db).unwrap();
    card_handler::request_regenerate(db, settings, REPO, true).unwrap();
    let now = jobs::now_db_time();
    let ctl = jobs::read_control(&jobs::queue_control_path(db));
    assert_eq!(ctl.daily_budget_tokens, 0);
    assert!(ctl.full_scan.is_none());
    let paid = claim_card(&mut c, &now, &ctl).unwrap();
    assert_eq!(paid.target_id, REPO);
    assert!(jobs::finish_job(db, &paid, &now, Ok(billed(17, 5)), 0.0).unwrap());

    card_handler::request_regenerate(db, settings, REPO, true).unwrap();
    let (single, single_until): (String, String) = c
        .query_row(
            "SELECT id,spend_authorized_until FROM ai_jobs WHERE account_id=?1 AND target_id=?2
         AND job_type='repo_card' AND target_type='repository' AND status='queued'",
            params![ACCOUNT, REPO],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    card_handler::confirm_card(db, REPO).unwrap();
    // 预览前已经入队。恢复后的账号、候选数、仓库与任务 ID 不变，不能靠集合变化碰巧挡住重放。
    assert_eq!(
        card_handler::enqueue_new_stars(db, &[BATCH_REPO.to_owned()]).unwrap(),
        1
    );
    let batch = Batch::confirm(db, settings, preview(db, settings), BATCH_REPO);
    assert!(batch.start < single_until);
    Grants {
        batch,
        paid: paid.id,
        single,
        single_until,
    }
}

fn check_image(path: &Path, source_id: &str, want: &Version<'_>, grants: &Grants, restored: bool) {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    integrity(&c);
    let matched: i64 = c.query_row(
        "SELECT count(*) FROM repositories r JOIN annotations a ON a.repo_id=r.id AND a.account_id=r.account_id
         JOIN repo_ai_documents d ON d.repo_id=r.id
         WHERE r.id=?1 AND r.account_id=?2 AND r.full_name=?3 AND a.note_md=?4 AND a.read_status=?5
           AND d.one_liner_zh=?6 AND json_extract(d.card_json,'$.one_liner_zh')=?6
           AND json_extract(d.card_json,'$.review_status')='confirmed'",
        params![REPO, ACCOUNT, want.name, want.note, want.reading, want.summary],
        |r| r.get(0),
    ).unwrap();
    assert_eq!(matched, 1, "仓库身份、人工说明、笔记和阅读状态");
    let tags: Vec<String> = c.prepare(
        "SELECT t.name FROM tags t JOIN repo_tags rt ON rt.tag_id=t.id WHERE rt.repo_id=?1 AND t.account_id=?2"
    ).unwrap().query_map(params![REPO, ACCOUNT], |r| r.get(0)).unwrap()
        .collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(tags, [want.tag]);
    let sources: i64 = c
        .query_row(
            "SELECT count(*) FROM inbox_items i JOIN capture_sources s ON s.source_id=i.id
         JOIN capture_source_links l ON l.source_id=i.id
         WHERE i.id=?1 AND i.account_id=?2 AND i.original_url=?3 AND i.user_note=?4 AND s.body=?5
           AND l.repository_id=?6 AND l.target_url=?7 AND l.needs_review=0",
            params![
                source_id,
                ACCOUNT,
                POST,
                want.post_note,
                want.post_body,
                REPO,
                ORIGINAL_TARGET
            ],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sources, 1, "原帖、原话和个人备注均绑定原仓库 ID");
    let names: Vec<String> = c.prepare(
        "SELECT old_name FROM repository_renames WHERE repo_id=?1 AND account_id=?2 ORDER BY old_name"
    ).unwrap().query_map(params![REPO, ACCOUNT], |r| r.get(0)).unwrap()
        .collect::<rusqlite::Result<_>>().unwrap();
    assert_eq!(names.as_slice(), want.old_names);
    let detail = library_view::get_library_detail(path, REPO).unwrap();
    assert_eq!(detail.item.one_liner.as_deref(), Some(want.summary));
    assert_eq!(detail.item.card_review.as_deref(), Some("confirmed"));
    assert_eq!(detail.capture_sources.len(), 1);
    let source = &detail.capture_sources[0];
    assert_eq!(
        source.kind,
        library_view::LibraryCaptureSourceKind::Recommendation
    );
    assert_eq!(source.id, source_id);
    assert_eq!(source.original_url, POST);
    assert_eq!(source.user_note, want.post_note);

    check_feedback(&c);
    grants.batch.check(&c, BATCH_REPO, restored);
    assert_eq!(scalar(&c, "SELECT count(*) FROM ai_jobs"), 3);
    assert_eq!(
        job_state(&c, &grants.paid, REPO),
        ("succeeded".into(), 1, 17, 5)
    );
    assert_eq!(
        job_state(&c, &grants.single, REPO),
        ("queued".into(), 0, 0, 0)
    );
    assert_eq!(
        job_state(&c, &grants.batch.job, BATCH_REPO),
        ("queued".into(), 0, 0, 0)
    );
    let until: Option<String> = c
        .query_row(
            "SELECT spend_authorized_until FROM ai_jobs WHERE id=?1",
            [&grants.single],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        until.as_deref(),
        if restored {
            None
        } else {
            Some(grants.single_until.as_str())
        }
    );
    if restored {
        assert_eq!(
            scalar(
                &c,
                "SELECT count(*) FROM ai_jobs WHERE spend_authorized_until IS NOT NULL"
            ),
            0
        );
    }
}

#[test]
fn backup_01_manual_changes_sources_tags_and_renames_survive_both_images() {
    let (db, storage) = fixture();
    let root = db.parent().unwrap();
    let backups = root.join("backups");
    let settings = json!({"ai":{"provider":"fixture","model":"offline"}});
    v2_ops::log_usage(&db, REPO, "useful", FEEDBACK, "ui").unwrap();
    let saved = Version {
        name: "fixture/renamed",
        note: "人工编辑 O'Brien\n第二行",
        reading: "in_use",
        tag: "标签_100%",
        summary: "人工一句话",
        post_body: "原帖正文：推荐离线使用",
        post_note: "原帖笔记",
        old_names: &["fixture/original"],
    };
    let later = Version {
        name: "fixture/final",
        note: "备份之后的手记",
        reading: "tried",
        tag: "改后标签",
        summary: "备份之后的人工一句话",
        post_body: "原帖补充：也支持导出",
        post_note: "改后出处笔记",
        old_names: &["fixture/original", "fixture/renamed"],
    };

    let urls = [ORIGINAL_TARGET.to_owned()];
    let source = capture_source::save_source(
        &db,
        SourceInput {
            source_url: Some(POST.into()),
            text: saved.post_body.into(),
            urls: urls.to_vec(),
            ..Default::default()
        },
        "paste_batch",
    )
    .unwrap();
    let source_id = &source.source_id;
    assert_eq!(
        capture_source::collect_candidates(&db, source_id, &urls)
            .unwrap()
            .linked,
        1
    );
    v2_ops::open_db(&db).unwrap().execute(
        "INSERT INTO repo_ai_documents(repo_id,summary_zh,model,prompt_version,source_hash,generated_at,one_liner_zh,card_json)
         VALUES(?1,'合成摘要','fixture','p','h','2026-01-01','初稿','{\"review_status\":\"suggested\",\"form\":\"app\"}')",
        [REPO],
    ).unwrap();
    sync(&storage, &[(REPO, "renamed"), (BATCH_REPO, "batch")]);
    let grants = backup_grants(&db, &settings);
    let control = jobs::queue_control_path(&db);
    let before = jobs::read_control(&control);
    let start = grants.batch.start.as_str();
    assert_eq!(before.daily_budget_tokens, 0);
    {
        let mut c = v2_ops::open_db(&db).unwrap();
        assert!(jobs::full_scan_open(&c, &before, start));
        let deadline = jobs::shift_db_time(start, jobs::FULL_SCAN_SECS).unwrap();
        assert!(grants.single_until < deadline);
        assert!(!before.full_scan_active(&deadline));
        assert!(claim_card(&mut c, &deadline, &before).is_none());
    }

    let edit = |v: &Version<'_>| {
        storage
            .save_repository_annotation(REPO, ACCOUNT, v.note, v.reading)
            .unwrap();
        let tag = storage.create_tag(ACCOUNT, v.tag, None).unwrap();
        storage
            .set_repository_tags(REPO, ACCOUNT, &[tag.id])
            .unwrap();
        // 夹具保存人工改过的卡文案；确认和读取均走生产接口，不启动模型。
        assert_eq!(v2_ops::open_db(&db).unwrap().execute(
            "UPDATE repo_ai_documents SET one_liner_zh=?1,card_json=json_set(card_json,'$.one_liner_zh',?1)
             WHERE repo_id=?2", params![v.summary, REPO]
        ).unwrap(), 1);
        card_handler::confirm_card(&db, REPO).unwrap();
        inbox_view::set_inbox_note(&db, source_id, v.post_note).unwrap();
    };
    edit(&saved);
    check_image(&db, source_id, &saved, &grants, false);
    let snapshot = backup::create_backup(&db, &backups, BackupKind::Manual).unwrap();
    check_image(
        &backups.join(&snapshot.file_name),
        source_id,
        &saved,
        &grants,
        false,
    );

    sync(&storage, &[(REPO, "final"), (BATCH_REPO, "batch")]);
    capture_source::save_body(&db, source_id, later.post_body).unwrap();
    edit(&later);
    drop(storage);
    check_image(&db, source_id, &later, &grants, false);
    assert_eq!(jobs::set_daily_budget(&control, 50_000).unwrap(), 50_000);
    assert_eq!(jobs::read_control(&control).daily_budget_tokens, 50_000);

    // 所有连接已关闭，Windows 也可替换文件。保全副本在撤销授权前生成。
    let schema = migrations::latest_migration().version;
    assert_eq!(snapshot.schema_version.as_deref(), Some(schema));
    backup::request_restore(root, &backups, &snapshot.file_name, schema.parse().unwrap()).unwrap();
    let report = backup::apply_pending_restore(root, &backups, || {
        jobs::reset_spending_authorization(&control)?;
        backup::sync_authorization_file(&control)
    })
    .unwrap()
    .unwrap();
    assert!(report.ok, "{:?}", report.error);
    assert_eq!(report.file_name, snapshot.file_name);
    check_image(
        &backups.join(report.pre_restore_file_name.unwrap()),
        source_id,
        &later,
        &grants,
        false,
    );
    check_image(&db, source_id, &saved, &grants, true);

    let annotation = AppStorage::for_test(db.to_path_buf())
        .get_repository_annotation(REPO, ACCOUNT)
        .unwrap();
    assert_eq!(
        (
            annotation.note_markdown.as_str(),
            annotation.reading_status.as_str()
        ),
        (saved.note, saved.reading)
    );
    assert_eq!(annotation.tags.len(), 1);
    assert_eq!(annotation.tags[0].name, saved.tag);

    // 用原批次开始时间排除自然过期；重放旧控制文件的窗口也不能认领任何一张。
    let reset = jobs::read_control(&control);
    assert_eq!(reset.daily_budget_tokens, 0);
    assert!(reset.full_scan.is_none());
    assert!(!reset.paused);
    let mut c = v2_ops::open_db(&db).unwrap();
    assert!(!jobs::full_scan_open(&c, &before, start));
    assert!(claim_card(&mut c, start, &reset).is_none());
    assert!(claim_card(&mut c, start, &before).is_none());
    let used = &grants.batch.preview;
    assert!(start < used.expires_at.as_str());
    {
        // 固定在原确认时刻：拒绝必须来自持久化记录，而不是慢机器上五分钟恰好过去。
        let tx = c.transaction().unwrap();
        assert_eq!(
            spend_contract::validate(&tx, start, &used.preview_id).unwrap_err(),
            spend_contract::STALE
        );
    }
    assert_eq!(
        card_handler::confirm_scan(&db, &settings, true, Some(&used.preview_id)).unwrap_err(),
        spend_contract::STALE
    );
    assert!(jobs::read_control(&control).full_scan.is_none());
    check_image(&db, source_id, &saved, &grants, true);
}
