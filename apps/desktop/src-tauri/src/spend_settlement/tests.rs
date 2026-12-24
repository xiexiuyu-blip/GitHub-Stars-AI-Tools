use crate::{
    jobs,
    spend_guard::{ledger, testing::Dir},
};
use rusqlite::{params, Connection};

#[test]
fn r2_old_044_spent_only_receipt_rolls_back_and_replays_once_on_reopen() {
    for status in ["running", "cancelled"] {
        for keep in [false, true] {
            let d = Dir::new();
            let now = jobs::now_db_time();
            let c = Connection::open(d.path()).unwrap();
            c.execute("INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,attempts,
                input_tokens,reserved_tokens,updated_at) VALUES('j','acct','repo_card','repository','r',?1,1,10000,10000,?2)",
                params![status,now]).unwrap();
            let payload = serde_json::json!({"id":"j","attempt":1,"reserved":10000,"keep":keep,"spent":18,"at":now});
            c.execute(
                "INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json)
                VALUES('due','acct','summarize','pending','spend-due:v1:j',?1)",
                [payload.to_string()],
            )
            .unwrap();
            c.execute_batch(
                "CREATE TRIGGER keep_due BEFORE DELETE ON jobs WHEN OLD.id='due'
                BEGIN SELECT RAISE(ABORT,'fixture-replay'); END",
            )
            .unwrap();
            assert!(jobs::recover_running_jobs(&c, &now)
                .unwrap_err()
                .contains("fixture-replay"));
            assert_eq!(
                d.row("SELECT status,input_tokens,reserved_tokens FROM ai_jobs WHERE id='j'"),
                (status.to_owned(), 10000, 10000)
            );
            assert!(jobs::spend_blocked_by_unsettled(&c).unwrap());
            c.execute_batch("DROP TRIGGER keep_due").unwrap();
            drop(c);

            let pending = if keep { 10000 } else { 0 };
            for _ in 0..2 {
                let reopened = Connection::open(d.path()).unwrap();
                assert_eq!(jobs::recover_running_jobs(&reopened, &now).unwrap(), 0);
                assert!(!jobs::spend_blocked_by_unsettled(&reopened).unwrap());
                let terminal = if status == "cancelled" {
                    status
                } else {
                    "failed"
                };
                assert_eq!(
                    d.row("SELECT status,input_tokens,output_tokens FROM ai_jobs WHERE id='j'"),
                    (terminal.to_owned(), 18 + pending, 0)
                );
                let snap = ledger::snapshot(d.path()).unwrap();
                assert_eq!(
                    (
                        snap.legacy24h,
                        snap.legacy_pending,
                        snap.legacy_reserved,
                        snap.total24h
                    ),
                    (18, pending as u64, 0, 18)
                );
            }
        }
    }
}
