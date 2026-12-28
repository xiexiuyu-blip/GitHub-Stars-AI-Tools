use super::*;

fn old_row(c: &Connection, j: &JobRecord, at: &str) {
    assert_eq!(
        c.execute(
            "UPDATE jobs SET created_at=?2,payload_json=json_remove(payload_json,'$.requestedAt')
        WHERE idempotency_key='spend-estimate:v1:'||?1",
            rusqlite::params![jobs::estimates::key(j), at]
        )
        .unwrap(),
        1
    );
}
fn timeout() -> JobFailure {
    JobFailure::Retryable {
        kind: ErrorKind::Timeout,
        message: "超时".into(),
        retry_after_secs: None,
    }
}
fn missing() -> JobFailure {
    JobFailure::UnknownReceipt {
        spent_tokens: 700,
        estimated_tokens: 11300,
        message: "回执不完整".into(),
    }
}

fn history(mode: &str) {
    let d = fixture();
    let p = d.path();
    let mut c = Connection::open(p).unwrap();
    queue(&c);
    let now = jobs::now_db_time();
    let at = |s| jobs::shift_db_time(&now, s).unwrap();
    let first = claim(&mut c, &at(-650));
    jobs::admit_card_send(p, &first, 1, 0, 10000).unwrap();
    let manual = mode == "manual";
    jobs::finish_job(
        p,
        &first,
        &at(-640),
        Err(if manual { missing() } else { timeout() }),
        0.,
    )
    .unwrap();
    if manual {
        assert_eq!(
            crate::v2_ops::retry_failed_row(&c, "j", &jobs::day_ago_db_time()).unwrap(),
            1
        );
    }
    if mode == "archive" {
        c.execute(
            "UPDATE ai_jobs SET spend_authorized_until='2999-01-01T00:00:00.000Z'",
            [],
        )
        .unwrap();
    }
    let second = claim(&mut c, &at(-5));
    if manual {
        assert_eq!(first.attempts, second.attempts);
    }
    if mode == "restart" {
        assert_eq!(jobs::recover_running_jobs(&c, &now).unwrap(), 1);
    } else {
        jobs::admit_card_send(p, &second, 1, 0, 10000).unwrap();
        let failure = match mode {
            "auth" => JobFailure::PauseQueue {
                kind: ErrorKind::Auth,
                message: "鉴权".into(),
            },
            "limit" => JobFailure::Retryable {
                kind: ErrorKind::RateLimit,
                message: "限流".into(),
                retry_after_secs: None,
            },
            "terminal" | "manual" | "multiple_archive" => missing(),
            _ => timeout(),
        };
        jobs::finish_job(p, &second, &now, Err(failure), 0.).unwrap();
    }
    let archived = mode == "multiple_archive";
    if archived {
        assert_eq!(
            crate::v2_ops::retry_failed_row(&c, "j", &jobs::day_ago_db_time()).unwrap(),
            1
        );
        c.execute(
            "UPDATE ai_jobs SET spend_authorized_until='2999-01-01T00:00:00.000Z'",
            [],
        )
        .unwrap();
        let _third = claim(&mut c, &now);
        assert_eq!(jobs::recover_running_jobs(&c, &now).unwrap(), 1);
    }
    // 模拟从旧 046 升级时，早期认领已被覆盖。两笔独立的记账时间仍在。
    old_row(&c, &first, &at(-640));
    let two = !matches!(mode, "restart" | "auth" | "limit");
    if two {
        old_row(&c, &second, &now);
    }
    if mode == "archive" || archived {
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM ai_jobs WHERE id GLOB 'queue-cost:v1:*'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
    }
    let before = state(&c);
    let control = jobs::queue_control_path(p);
    jobs::set_paused(&control, true).unwrap();
    let paused = std::fs::read(&control).unwrap();
    let reviewable = review(p, None, false).unwrap();
    let mut amounts = reviewable
        .background
        .iter()
        .map(|x| (x.requested_at, x.known, x.reserved))
        .collect::<Vec<_>>();
    amounts.sort();
    let unix = |s| jobs::parse_db_time(&at(s)).unwrap().unix_timestamp();
    let mut expected = vec![(
        unix(-640),
        if manual { 700 } else { 0 },
        if manual { 11300 } else { 10000 },
    )];
    if two {
        expected.push(if archived {
            (unix(0), 700, 11300)
        } else if matches!(mode, "terminal" | "manual") {
            (unix(-5), 700, 11300)
        } else {
            (unix(-5), 0, 10000)
        });
    }
    assert_eq!(amounts, expected, "{mode}");
    assert_eq!(
        reviewable
            .background
            .iter()
            .filter(|e| e.by_booking_time)
            .count(),
        if archived { 2 } else { 1 }
    );
    assert_eq!(disposable(&c), Ok(false));
    review(p, reviewable.preview_id, true).unwrap();
    assert_eq!(disposable(&c), Ok(true));
    for (at, _, _) in &expected {
        let booked = *at == unix(-640) || archived;
        let marker:String=c.query_row("SELECT json_type(payload_json,'$.byBookingTime') FROM jobs
            WHERE idempotency_key GLOB 'spend-estimate:v1:*' AND unixepoch(json_extract(payload_json,'$.requestedAt'))=?1",
            [at],|r|r.get(0)).unwrap();
        assert_eq!(marker, if booked { "true" } else { "false" });
    }
    assert_eq!(before, state(&c));
    assert_eq!(paused, std::fs::read(&control).unwrap());
    assert_eq!(
        c.query_row("SELECT count(*) FROM ai_spend_requests", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    for delta in [-1, 0, 1] {
        let snapshot =
            ledger::snapshot_with_clock(p, || at(-640 + jobs::DAY_SECS + delta)).unwrap();
        assert_eq!(
            snapshot.background_carried,
            expected
                .iter()
                .skip(usize::from(delta >= 0))
                .map(|e| e.2)
                .sum::<u64>()
        );
    }
    for amount in [900, 8000] {
        assert!(
            jobs::estimates::reconcile_amount(&c, &jobs::estimates::key(&first), amount, 100)
                .unwrap()
        );
        assert_eq!(c.query_row("SELECT json_extract(payload_json,'$.actual') FROM jobs WHERE idempotency_key='spend-estimate:v1:'||?1",[jobs::estimates::key(&first)],|r|r.get::<_,i64>(0)).unwrap(),1000);
    }
}
#[test]
fn legacy_two_timeouts() {
    history("timeout")
}
#[test]
fn legacy_auth_pause() {
    history("auth")
}
#[test]
fn legacy_429() {
    history("limit")
}
#[test]
fn legacy_before_send_restart() {
    history("restart")
}
#[test]
fn legacy_terminal() {
    history("terminal")
}
#[test]
fn legacy_manual_reused_attempt() {
    history("manual")
}
#[test]
fn legacy_changed_scope() {
    history("archive");
    history("multiple_archive")
}

#[test]
fn legacy_same_millisecond_tampering_is_not_a_new_claim() {
    let d = fixture();
    let mut c = Connection::open(d.path()).unwrap();
    queue(&c);
    let now = jobs::now_db_time();
    let job = claim(&mut c, &now);
    jobs::admit_card_send(d.path(), &job, 1, 0, 10000).unwrap();
    jobs::finish_job(d.path(), &job, &now, Err(missing()), 0.).unwrap();
    old_row(&c, &job, &now);
    assert_eq!(disposable(&c), Ok(false));
    for change in [
        "'$.nonce',lower(hex(randomblob(16)))",
        "'$.repo','wrong'",
        "'$.scope','single-redo'",
        "'$.claimed','bad'",
        "'$.attempt',2",
    ] {
        c.execute_batch(&format!("SAVEPOINT bad;UPDATE jobs SET payload_json=json_set(payload_json,{change}) WHERE idempotency_key='spend-claim:v1:j';")).unwrap();
        assert!(disposable(&c).is_err(), "{change}");
        c.execute_batch("ROLLBACK TO bad; RELEASE bad;").unwrap();
    }
}

#[test]
fn legacy_reclaim_preserves_old_proof_before_overwrite() {
    for archive in [true, false] {
        let d = fixture();
        let p = d.path();
        let mut c = Connection::open(p).unwrap();
        queue(&c);
        let now = jobs::now_db_time();
        let start = jobs::shift_db_time(&now, -10).unwrap();
        let j = claim(&mut c, &start);
        jobs::admit_card_send(p, &j, 1, 0, 10000).unwrap();
        jobs::finish_job(p, &j, &now, Err(missing()), 0.).unwrap();
        old_row(&c, &j, &now);
        crate::v2_ops::retry_failed_row(&c, "j", &jobs::day_ago_db_time()).unwrap();
        if archive {
            c.execute(
                "UPDATE ai_jobs SET spend_authorized_until='2999-01-01T00:00:00.000Z'",
                [],
            )
            .unwrap();
        }
        let next = claim(&mut c, &now);
        assert_ne!(j.claim_nonce, next.claim_nonce);
        assert_eq!(jobs::recover_running_jobs(&c, &now).unwrap(), 1);
        confirm(&d, &c, &start, 700, 11300);
    }
}

#[test]
fn legacy_old_formats_and_bad_keys() {
    for (key, id, target, ok) in [
        ("interrupted:1:j:1", "j", "r", true),
        ("1:j:1:", "j", "r", true),
        (
            "retry:1:j:1:",
            "card-retry-reserve:j:1",
            "legacy-card-retry-reserve:j:1",
            true,
        ),
        ("j", "j", "r", true),
        ("1:x:1:", "j", "r", false),
        ("1:j:1:bad", "j", "r", false),
        (
            "retry:1:j:2:",
            "card-retry-reserve:j:1",
            "legacy-card-retry-reserve:j:1",
            false,
        ),
        ("1:j:1:", "x", "r", false),
    ] {
        let d = fixture();
        background(&d, OLD);
        let c = Connection::open(d.path()).unwrap();
        c.execute("UPDATE ai_jobs SET id=?1,target_id=?2", [id, target])
            .unwrap();
        c.execute("UPDATE jobs SET idempotency_key='spend-estimate:v1:'||?1,payload_json=json_set(payload_json,'$.owner',?2)", [key,id]).unwrap();
        if ok {
            assert_eq!(disposable(&c), Ok(false), "{key}");
        } else {
            assert!(disposable(&c).is_err(), "{key}");
        }
    }
}
