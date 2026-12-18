//! 用同一组业务动作生成 Rust 断言和浏览器输入。导出不依赖修复，也不合成行字段。
use super::*;

pub(super) const NOTE: &str = "旧项目备注";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Initial {
    First,
    Unstarred,
    UnstarredKept,
    Imported,
}

impl Initial {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Unstarred => "unstarred",
            Self::UnstarredKept => "unstarred-kept",
            Self::Imported => "imported",
        }
    }
}

pub(super) struct Case {
    pub(super) db: TestDb,
    pub(super) item: String,
    pub(super) post: String,
    pub(super) remote: Local,
}

impl Case {
    pub(super) fn new() -> Self {
        let db = TestDb::new();
        let item = db.capture(CANONICAL_URL);
        inbox_view::set_inbox_note(&db.path, &item, NOTE).unwrap();
        let post = recommendation(&db, "https://example.org/initial");
        Self {
            db,
            item,
            post,
            remote: Local::new(),
        }
    }

    pub(super) fn sync(&self) {
        full(&self.db, &self.remote, || {}).unwrap();
    }

    pub(super) fn reopen(&self) {
        // 不持有 Connection 或上次操作的内存回执。下一次列表和命令各自重开文件库。
        migrations::migrate_database(&self.db.path).unwrap();
    }

    pub(super) fn listed(&self) -> (&'static str, inbox_view::InboxItem) {
        let mut rows = ["pending", "imported", "failed", "archived"]
            .into_iter()
            .flat_map(|bucket| {
                inbox_view::list_inbox(&self.db.path, Some(bucket), None, None)
                    .unwrap()
                    .items
                    .into_iter()
                    .filter(|row| row.id == self.item)
                    .map(move |row| (bucket, row))
            });
        let row = rows.next().expect("目标行没有出现在收集箱列表");
        assert!(rows.next().is_none(), "目标行同时出现在多个筛选");
        row
    }

    fn sample(&self, test: &str) -> serde_json::Value {
        let (bucket, row) = self.listed();
        let page = inbox_view::list_inbox(&self.db.path, Some(bucket), None, None).unwrap();
        let detail = (test == "external-restar-kept-true").then(|| {
            library_view::get_library_detail(&self.db.path, row.repository_id.as_deref().unwrap())
                .unwrap()
        });
        json!({ "test": test, "bucket": bucket, "row": row, "page": page, "detail": detail })
    }

    pub(super) fn review(&self) -> StarInboxRepositoryResult {
        resume(&self.db, &self.item, &self.remote).unwrap()
    }

    pub(super) fn original_sync(&self) {
        self.remote.state.starred.store(true, SeqCst);
        self.sync();
    }

    pub(super) fn takeover(&self) {
        self.remote.reassign_original_name(false);
        self.sync();
        self.reopen();
    }

    pub(super) fn prepare_retained_sibling(&self) -> String {
        self.prepare(Initial::Unstarred);
        self.remote.reassign_original_name(false);
        let alias = self.db.capture("https://github.com/fox/renamed");
        inbox_view::set_inbox_note(&self.db.path, &alias, "改名后收集的链接").unwrap();
        self.original_sync();
        assert_eq!(
            resume(&self.db, &alias, &self.remote).unwrap().status,
            ImportStatus::Imported
        );
        self.remote.state.starred.store(false, SeqCst);
        assert_eq!(
            resume(&self.db, &alias, &self.remote).unwrap().status,
            ImportStatus::Unstarred
        );
        self.original_sync();
        self.reopen();
        alias
    }

    pub(super) fn prepare(&self, initial: Initial) {
        if initial == Initial::First {
            return;
        }
        self.remote.state.starred.store(true, SeqCst);
        if initial == Initial::Unstarred {
            self.sync();
        } else {
            assert_eq!(
                self.db.run(&self.item, &self.remote).status,
                ImportStatus::Imported
            );
        }
        self.remote.state.starred.store(false, SeqCst);
        if initial == Initial::Imported {
            // 曾入库：取消由全量快照看见，不先用单项补同步覆盖历史。
            self.sync();
        } else {
            assert_eq!(self.review().status, ImportStatus::Unstarred);
        }
    }

    pub(super) fn target_jobs(&self) -> i64 {
        self.db
            .query("SELECT count(*) FROM ai_jobs WHERE account_id='acct' AND target_id='acct:42'")
    }

    pub(super) fn assert_no_spend(&self) {
        // 不仅比较总数：队列中不能混入错仓、已授权或已实际消耗的任务。
        let ledger: (i64, i64, i64) = self.db.connection().query_row(
            "SELECT (SELECT count(*) FROM ai_jobs WHERE account_id<>'acct' OR target_id NOT IN ('acct:42','acct:9')
                     OR job_type<>'repo_card' OR status<>'queued' OR spend_authorized_until IS NOT NULL
                     OR attempts<>0 OR input_tokens<>0 OR output_tokens<>0),
                    (SELECT count(*) FROM usage_log),
                    (SELECT count(*) FROM jobs WHERE idempotency_key GLOB 'spend-batch:v1:*' OR idempotency_key GLOB 'spend-member:v1:*')",
            [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).unwrap();
        assert_eq!(ledger, (0, 0, 0));
    }

    pub(super) fn assert_settled(&self, starred: bool, kept: bool) {
        let (bucket, row) = self.listed();
        assert_eq!(bucket, if kept { "imported" } else { "pending" });
        assert_eq!((row.github_starred, row.retained_locally), (starred, kept));
        assert_eq!(
            row.star_import_state.as_deref(),
            Some(if starred { "imported" } else { "unstarred" })
        );
        assert!(row.star_import_error.is_empty());
        assert_eq!(
            (row.original_url.as_str(), row.user_note.as_str()),
            (CANONICAL_URL, NOTE)
        );
        assert!(row.sources.iter().any(|s| s.id == self.post));
        let actual: (Option<String>, Option<String>, bool, bool) = self.db.connection().query_row(
            "SELECT i.star_github_repository_id,i.repository_id,COALESCE(r.github_starred,0),COALESCE(r.retained_locally,0)
             FROM inbox_items i LEFT JOIN repositories r ON r.account_id=i.account_id AND r.github_repository_id=i.star_github_repository_id
             WHERE i.account_id='acct' AND i.id=?1", [&self.item],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).unwrap();
        assert_eq!(
            (actual.0.as_deref(), actual.1.as_deref(), actual.2, actual.3),
            (Some("42"), kept.then_some(REPO_ID), starred, kept)
        );
        if kept {
            let detail = library_view::get_library_detail(
                &self.db.path,
                row.repository_id.as_deref().unwrap(),
            )
            .unwrap();
            assert_eq!(detail.item.id, REPO_ID);
            assert!(detail
                .capture_sources
                .iter()
                .any(|s| s.id == self.item && s.user_note == NOTE));
            assert!(detail.capture_sources.iter().any(|s| s.id == self.post));
        }
        self.assert_no_spend();
    }

    pub(super) fn interrupt_confirmation(
        &self,
        remote: &dyn StarRemote,
    ) -> Result<StarInboxRepositoryResult, String> {
        self.db.connection().execute_batch(
            "CREATE TRIGGER reject_confirmation BEFORE UPDATE OF state ON capture_star_imports
             WHEN NEW.account_id='acct' AND NEW.github_repository_id='42' AND NEW.state='starred_pending_sync'
             BEGIN SELECT RAISE(ABORT,'空间不足'); END;"
        ).unwrap();
        let result = import_inbox_repository(&self.db.path, "acct", &self.item, remote, |_| Ok(()));
        self.db
            .connection()
            .execute_batch("DROP TRIGGER reject_confirmation")
            .unwrap();
        self.reopen();
        result
    }
}

#[test]
fn browser_rows_for_inbox_rework() {
    use Initial::*;
    let mut rows = Vec::new();
    let c = Case::new();
    c.original_sync();
    rows.push(c.sample("unbound-before"));
    c.takeover();
    rows.push(c.sample("unbound-after-rename"));

    for initial in [First, Unstarred, UnstarredKept, Imported] {
        let c = Case::new();
        c.prepare(initial);
        let name = initial.name();
        rows.push(c.sample(&format!("{name}-before")));
        // 不把在途回执送给浏览器；只传生产列表在重开后真正读到的字段。
        let _outcome = c.interrupt_confirmation(&c.remote);
        rows.push(c.sample(&format!("{name}-reopen")));
        let _outcome = resume(&c.db, &c.item, &c.remote);
        rows.push(c.sample(&format!("{name}-repaired")));
    }
    for (initial, kept) in [(Unstarred, false), (UnstarredKept, true)] {
        let c = Case::new();
        c.prepare(initial);
        c.reopen();
        rows.push(c.sample(&format!("cancelled-kept-{kept}")));
        c.original_sync();
        c.reopen();
        rows.push(c.sample(&format!("external-restar-kept-{kept}")));
    }
    let c = Case::new();
    c.prepare_retained_sibling();
    rows.push(c.sample("external-restar-retained-sibling"));
    if let Some(path) = std::env::var_os("FSL_INBOX_REWORK_ROWS") {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .expect("FSL_INBOX_REWORK_ROWS 必须指向新文件");
        serde_json::to_writer_pretty(file, &rows).unwrap();
    }
    eprintln!(
        "browser_rows_for_inbox_rework: {} list_inbox samples",
        rows.len()
    );
}
