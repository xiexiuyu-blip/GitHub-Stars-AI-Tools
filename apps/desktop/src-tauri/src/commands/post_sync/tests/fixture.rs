//! 同步完成后的合成库、假 GitHub、可控时钟和步骤记录器。

use crate::commands::post_sync::{run_post_sync_steps, PostSyncFlow, PostSyncSteps, ReadmeRefresh};
use crate::events::{TaskProgressEvent, SYNC_SCENARIOS_CHANGED_EVENT};
use crate::storage::AppStorage;
use crate::{github, readme_follow};
use std::collections::{HashMap, HashSet};
use std::fs;

pub(super) struct SyncDb {
    pub(super) dir: std::path::PathBuf,
    pub(super) path: std::path::PathBuf,
}

impl SyncDb {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("系统时间应晚于纪元")
            .as_nanos();
        // 每个测试一个自己的目录：队列控制文件（lastReadmeCheck）和库放在一起，不能让测试之间串
        let dir = std::env::temp_dir().join(format!(
            "fsl-sync-{nanos}-{}",
            NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        fs::create_dir_all(&dir).expect("应能建临时目录");
        let path = dir.join("fox-stars-lab.sqlite3");
        crate::db::migrations::migrate_database(&path).expect("测试库应能完成迁移");
        let db = Self { dir, path };
        db.open()
            .execute(
                "INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test')",
                [],
            )
            .expect("测试账号应能写入");
        db
    }

    pub(super) fn open(&self) -> rusqlite::Connection {
        let conn = rusqlite::Connection::open(&self.path).expect("应能打开测试库");
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .expect("应能打开外键");
        conn
    }

    fn storage(&self) -> AppStorage {
        AppStorage::for_test(self.path.clone())
    }

    /// 一个还在收藏里的仓库；`day` 是收藏的日子（越大越新）。
    pub(super) fn repo(
        &self,
        id: &str,
        day: u32,
        pushed_at: &str,
        readme: Option<(&str, &str, &str)>,
    ) {
        let conn = self.open();
        conn.execute(
            "INSERT INTO repositories(id, account_id, owner, name, full_name, html_url, starred_at, pushed_at, sync_status, topics_json)
             VALUES (?1, 'acct', 'fox', ?1, 'fox/' || ?1, 'https://github.com/fox/' || ?1, ?2, ?3, 'active', '[]')",
            rusqlite::params![id, format!("2026-10-{day:02}T00:00:00Z"), pushed_at],
        )
        .expect("仓库应能写入");
        if let Some((raw, hash, fetched_at)) = readme {
            conn.execute(
                "INSERT INTO repo_readmes(repo_id, raw_markdown, content_hash, source_path, fetched_at)
                 VALUES (?1, ?2, ?3, 'README.md', ?4)",
                rusqlite::params![id, raw, hash, fetched_at],
            )
            .expect("README 应能写入");
        }
    }

    pub(super) fn cached_readmes(&self) -> Vec<String> {
        let conn = self.open();
        let mut statement = conn
            .prepare("SELECT repo_id FROM repo_readmes ORDER BY repo_id")
            .expect("应能准备");
        statement
            .query_map([], |row| row.get(0))
            .expect("应能查")
            .collect::<Result<Vec<String>, _>>()
            .expect("应能读")
    }

    pub(super) fn queued_cards(&self) -> Vec<(String, i64)> {
        let conn = self.open();
        let mut statement = conn
            .prepare(
                "SELECT target_id, priority FROM ai_jobs WHERE job_type = 'repo_card' AND status = 'queued' ORDER BY target_id",
            )
            .expect("应能准备");
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("应能查")
            .collect::<Result<Vec<(String, i64)>, _>>()
            .expect("应能读")
    }

    pub(super) fn text(&self, sql: &str) -> Option<String> {
        self.open()
            .query_row(sql, [], |row| row.get(0))
            .expect("应能读")
    }
}

impl Drop for SyncDb {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FetchReply {
    Readme,
    Missing,
    Failure,
}

/// 假的 GitHub、假的时钟、收进列表的进度事件，加上一份按顺序记下来的时间线。
pub(super) struct SyncHarness {
    pub(super) db: SyncDb,
    timeline: std::sync::Mutex<Vec<String>>,
    pub(super) events: std::sync::Mutex<Vec<TaskProgressEvent>>,
    pub(super) replies: HashMap<String, FetchReply>,
    /// 每抓一个，假时钟往前走这么多毫秒。
    pub(super) fetch_cost_ms: u64,
    pub(super) clock_ms: std::sync::atomic::AtomicU64,
    base: std::time::Instant,
}

impl SyncHarness {
    pub(super) fn new() -> Self {
        Self {
            db: SyncDb::new(),
            timeline: std::sync::Mutex::new(Vec::new()),
            events: std::sync::Mutex::new(Vec::new()),
            replies: HashMap::new(),
            fetch_cost_ms: 0,
            clock_ms: std::sync::atomic::AtomicU64::new(0),
            base: std::time::Instant::now(),
        }
    }

    pub(super) fn reply(mut self, id: &str, reply: FetchReply) -> Self {
        self.replies.insert(id.to_owned(), reply);
        self
    }

    fn mark(&self, text: impl Into<String>) {
        self.timeline.lock().unwrap().push(text.into());
    }

    pub(super) fn timeline(&self) -> Vec<String> {
        self.timeline.lock().unwrap().clone()
    }

    pub(super) fn position(&self, entry: &str) -> usize {
        self.timeline()
            .iter()
            .position(|line| line == entry)
            .unwrap_or_else(|| panic!("时间线里没有 {entry}：{:?}", self.timeline()))
    }

    /// 时间线里第一条以 `prefix` 开头的是哪一行（整行内容）。
    pub(super) fn entry_starting_with(&self, prefix: &str) -> String {
        self.timeline()
            .into_iter()
            .find(|line| line.starts_with(prefix))
            .unwrap_or_else(|| panic!("时间线里没有以 {prefix} 开头的：{:?}", self.timeline()))
    }

    pub(super) fn fetch(
        &self,
        repo_id: &str,
        _full_name: &str,
    ) -> Result<Option<github::ReadmeDocument>, String> {
        self.mark(format!("fetch:{repo_id}"));
        self.clock_ms
            .fetch_add(self.fetch_cost_ms, std::sync::atomic::Ordering::SeqCst);
        match self
            .replies
            .get(repo_id)
            .copied()
            .unwrap_or(FetchReply::Readme)
        {
            FetchReply::Readme => Ok(Some(github::ReadmeDocument {
                repo_id: repo_id.to_owned(),
                raw_markdown: format!("# {repo_id} 的新 README"),
                content_hash: format!("hash-{repo_id}"),
                source_path: "README.md".to_owned(),
                fetched_at: "2026-10-05T08:00:00Z".to_owned(),
            })),
            FetchReply::Missing => Ok(None),
            FetchReply::Failure => Err("GitHub API 请求超时".to_owned()),
        }
    }

    pub(super) fn now(&self) -> std::time::Instant {
        self.base
            + std::time::Duration::from_millis(
                self.clock_ms.load(std::sync::atomic::Ordering::SeqCst),
            )
    }

    pub(super) fn messages(&self) -> Vec<String> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .map(|event| format!("{}|{}", event.status, event.message))
            .collect()
    }

    /// 真的 `PostSyncFlow`（线上用的那个），只是抓取、时钟、进度事件是假的。
    /// `limits` 是第四步（老 README）的保护；第二步（新收藏）用线上的 `FetchLimits::for_new_stars()`。
    pub(super) fn with_flow<R>(
        &self,
        limits: readme_follow::FetchLimits,
        run: impl FnOnce(&mut PostSyncFlow<'_>) -> R,
    ) -> R {
        self.with_flow_limits(readme_follow::FetchLimits::for_new_stars(), limits, run)
    }

    fn with_flow_limits<R>(
        &self,
        new_star_limits: readme_follow::FetchLimits,
        limits: readme_follow::FetchLimits,
        run: impl FnOnce(&mut PostSyncFlow<'_>) -> R,
    ) -> R {
        let storage = self.db.storage();
        let emit = |event: TaskProgressEvent| self.events.lock().unwrap().push(event);
        let fetch = |repo_id: &str, full_name: &str| self.fetch(repo_id, full_name);
        let now = || self.now();
        let mut flow = PostSyncFlow {
            on_scenarios_changed: &mut || self.mark(SYNC_SCENARIOS_CHANGED_EVENT),
            storage: &storage,
            account_id: "acct",
            emit: &emit,
            fetch: &fetch,
            now: &now,
            new_star_limits,
            limits,
        };
        run(&mut flow)
    }
}

/// 把真的步骤包一层：每一步先在时间线上记一笔（排队那一步还记下此刻库里有哪些 README）。
struct Recorder<'a, 'b> {
    harness: &'a SyncHarness,
    inner: &'a mut PostSyncFlow<'b>,
    /// 让第四步（老 README 的批量刷新）出意外：panic，或者提前返回「没完成」。
    old_refresh: OldRefresh,
    /// 让第二步（抓新收藏的 README）panic。
    new_fetch_panics: bool,
    finished: Option<(usize, bool)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OldRefresh {
    Normal,
    Panics,
    ReturnsIncomplete,
}

impl PostSyncSteps for Recorder<'_, '_> {
    fn fetch_new_star_readmes(&mut self, created_ids: &[String]) -> ReadmeRefresh {
        self.harness.mark("step2:fetch-new-star-readmes");
        if self.new_fetch_panics {
            panic!("测试用：抓新收藏的 README 时出意外");
        }
        self.inner.fetch_new_star_readmes(created_ids)
    }

    fn enqueue_new_stars(&mut self, created_ids: &[String]) {
        self.harness.mark(format!(
            "step3:enqueue (README 已在库里：{})",
            self.harness.db.cached_readmes().join(",")
        ));
        self.inner.enqueue_new_stars(created_ids);
    }

    fn classify_new_stars(&mut self, created_ids: &[String]) {
        self.harness.mark("step3:classify");
        self.inner.classify_new_stars(created_ids);
    }

    fn refresh_other_readmes(&mut self, already_fetched: &HashSet<String>) -> ReadmeRefresh {
        let mut skipped: Vec<&String> = already_fetched.iter().collect();
        skipped.sort();
        self.harness
            .mark(format!("step4:refresh-old (跳过 {skipped:?})"));
        match self.old_refresh {
            OldRefresh::Normal => self.inner.refresh_other_readmes(already_fetched),
            OldRefresh::Panics => panic!("测试用：刷新老 README 时出意外"),
            OldRefresh::ReturnsIncomplete => ReadmeRefresh {
                refreshed: 0,
                listed: false,
                attempted: Vec::new(),
            },
        }
    }

    fn finish(&mut self, refresh: ReadmeRefresh) {
        self.harness.mark("step5:finish");
        self.finished = Some((refresh.refreshed, refresh.listed));
        self.inner.finish(refresh);
    }
}

pub(super) fn run_recorded(
    harness: &SyncHarness,
    created_ids: &[&str],
    old_refresh: OldRefresh,
    new_fetch_panics: bool,
) -> (std::thread::Result<()>, Option<(usize, bool)>) {
    let created: Vec<String> = created_ids.iter().map(|id| (*id).to_owned()).collect();
    let mut finished = None;
    let outcome = harness.with_flow(readme_follow::FetchLimits::for_sync(), |flow| {
        let mut recorder = Recorder {
            harness,
            inner: flow,
            old_refresh,
            new_fetch_panics,
            finished: None,
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_post_sync_steps(&mut recorder, &created)
        }));
        finished = recorder.finished;
        outcome
    });
    (outcome, finished)
}

/// 两个新收藏（没有 README）、两个老仓库（一个有缓存但已过期、一个没缓存）、一个新鲜的。
pub(super) fn standard_library(harness: &SyncHarness) {
    let db = &harness.db;
    db.repo("new1", 5, "2026-10-04T00:00:00Z", None);
    db.repo("new2", 4, "2026-10-03T00:00:00Z", None);
    db.repo(
        "old-stale",
        3,
        "2026-10-01T00:00:00Z",
        Some(("旧的内容", "hash-old-stale", "2026-01-01T00:00:00Z")),
    );
    db.repo("old-nocache", 2, "2026-01-01T00:00:00Z", None);
    db.repo(
        "fresh",
        1,
        "2026-01-01T00:00:00Z",
        Some(("很新", "hash-fresh", "2026-09-30T00:00:00Z")),
    );
}

/// 只记调用顺序的假步骤：看 `run_post_sync_steps` 本身的编排。
#[derive(Default)]
pub(super) struct OrderOnly {
    pub(super) calls: Vec<String>,
    pub(super) skip_seen: Vec<String>,
    pub(super) finished_with: Option<(usize, bool, Vec<String>)>,
}

impl PostSyncSteps for OrderOnly {
    fn fetch_new_star_readmes(&mut self, created_ids: &[String]) -> ReadmeRefresh {
        self.calls.push(format!("fetch-new {created_ids:?}"));
        ReadmeRefresh {
            refreshed: 2,
            listed: true,
            attempted: vec!["x".to_owned(), "y".to_owned()],
        }
    }

    fn enqueue_new_stars(&mut self, created_ids: &[String]) {
        self.calls.push(format!("enqueue {created_ids:?}"));
    }

    fn classify_new_stars(&mut self, created_ids: &[String]) {
        self.calls.push(format!("classify {created_ids:?}"));
    }

    fn refresh_other_readmes(&mut self, already_fetched: &HashSet<String>) -> ReadmeRefresh {
        self.calls.push("refresh-old".to_owned());
        let mut seen: Vec<String> = already_fetched.iter().cloned().collect();
        seen.sort();
        self.skip_seen = seen;
        ReadmeRefresh {
            refreshed: 5,
            listed: true,
            attempted: vec!["z".to_owned()],
        }
    }

    fn finish(&mut self, refresh: ReadmeRefresh) {
        self.calls.push("finish".to_owned());
        self.finished_with = Some((refresh.refreshed, refresh.listed, refresh.attempted));
    }
}
