//! CAP-01.3 和 SYNC-02.4。只接受本机无凭据连接，记录实际收到的 PUT。
use super::*;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Barrier},
    thread,
    time::Duration,
};

#[derive(Default)]
struct State {
    starred: AtomicBool,
    writes: AtomicUsize,
    calls: AtomicUsize,
    stop: AtomicBool,
}
struct Local {
    addr: std::net::SocketAddr,
    state: Arc<State>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drop for Local {
    fn drop(&mut self) {
        self.state.stop.store(true, SeqCst);
        let _ = TcpStream::connect(self.addr);
        self.worker.take().unwrap().join().unwrap();
    }
}
impl Local {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(State::default());
        let shared = state.clone();
        let worker = thread::spawn(move || {
            for stream in listener.incoming() {
                if shared.stop.load(SeqCst) {
                    break;
                }
                let mut stream = stream.unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut data = Vec::new();
                for byte in (&mut stream).bytes().take(1024) {
                    data.push(byte.unwrap());
                    if data.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                if data.is_empty() {
                    continue;
                }
                shared.calls.fetch_add(1, SeqCst);
                if data.starts_with(b"PUT /star ") {
                    shared.writes.fetch_add(1, SeqCst);
                    shared.starred.store(true, SeqCst);
                } else {
                    assert!(data.starts_with(b"GET "))
                }
                let code = if shared.starred.load(SeqCst) {
                    "204 No Content"
                } else {
                    "404 Not Found"
                };
                write!(
                    stream,
                    "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
                )
                .unwrap();
            }
        });
        Self {
            addr,
            state,
            worker: Some(worker),
        }
    }
    fn request(&self, method: &str) -> bool {
        let mut stream = TcpStream::connect(self.addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        write!(
            stream,
            "{method} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 "));
        response.contains("204 No Content")
    }
}
impl StarRemote for Local {
    fn repository(
        &self,
        _: &str,
        lookup: RepositoryLookup<'_>,
    ) -> Result<github::StarredRepository, String> {
        self.request(match lookup {
            RepositoryLookup::Name("fox/canonical") => "GET /repos/fox/canonical",
            RepositoryLookup::Id(42) => "GET /repositories/42",
            _ => panic!("仓库串号"),
        });
        Ok(repository(REPO_ID, "fox/canonical"))
    }
    fn is_starred(&self, _: &str) -> Result<bool, String> {
        Ok(self.request("GET /star"))
    }
    fn star(&self, _: &str) -> Result<(), String> {
        assert!(self.request("PUT /star"));
        Ok(())
    }
}

#[test]
fn restart_reconcile_twice_never_puts_even_if_cancelled() {
    for table in ["repositories", "ai_jobs"] {
        for cancelled in [false, true] {
            let db = TestDb::new();
            let item = db.capture(CANONICAL_URL);
            let remote = Local::new();
            db.connection().execute_batch(&format!("CREATE TRIGGER reject BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT,'空间不足'); END;")).unwrap();
            assert_eq!(
                db.run(&item, &remote).status,
                ImportStatus::StarredPendingSync
            );
            assert_eq!(remote.state.writes.load(SeqCst), 1);
            db.connection()
                .execute_batch("DROP TRIGGER reject")
                .unwrap();
            remote.state.starred.store(!cancelled, SeqCst);
            for _ in 0..2 {
                migrations::migrate_database(&db.path).unwrap();
                let result = reconcile(Action::Reconcile, &db.path, "acct", &item, &remote, |_| {
                    Ok(())
                })
                .unwrap();
                assert_eq!(
                    result.status,
                    if cancelled {
                        ImportStatus::Unstarred
                    } else {
                        ImportStatus::Imported
                    }
                );
                assert_eq!(result.github_starred, !cancelled);
                assert_eq!(remote.state.writes.load(SeqCst), 1);
                assert_eq!(
                    db.query::<i64>("SELECT count(*) FROM repositories"),
                    i64::from(!cancelled || table == "ai_jobs")
                );
                assert_eq!(
                    db.query::<i64>("SELECT count(*) FROM ai_jobs"),
                    i64::from(!cancelled)
                );
            }
            if cancelled {
                assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported);
                assert_eq!(remote.state.writes.load(SeqCst), 2);
            }
        }
    }
}

fn full(db: &TestDb, remote: &Local, pause: impl Fn()) -> Result<(), String> {
    let lock = github::star_reconciliation_lock(&db.path, "acct")?;
    let _guard = lock.lock().unwrap();
    let rows = crate::collect_authoritative_star_pages(1, |page| {
        let present = remote.request(&format!("GET /stars?page={page}"));
        Ok(match page {
            1 => {
                pause();
                vec![repository("acct:9", "other/old")]
            }
            2 if present => vec![repository(REPO_ID, "fox/canonical")],
            _ => vec![],
        })
    })?;
    crate::repository_snapshot::commit_snapshot(
        &AppStorage::for_test(db.path.clone()),
        "acct",
        &rows,
    )?;
    Ok(())
}

#[test]
fn slow_pages_and_single_star_use_one_account_lock_both_orders() {
    for first_full in [true, false] {
        let db = TestDb::new();
        let item = db.capture(CANONICAL_URL);
        let remote = Local::new();
        let entered = Barrier::new(2);
        let resume = Barrier::new(2);
        let pause = || {
            entered.wait();
            resume.wait();
        };
        let start = Barrier::new(2);
        thread::scope(|scope| {
            scope.spawn(|| {
                if first_full {
                    full(&db, &remote, pause).unwrap()
                } else {
                    let result = import_inbox_repository(&db.path, "acct", &item, &remote, |_| {
                        pause();
                        Ok(())
                    })
                    .unwrap();
                    assert_eq!(result.status, ImportStatus::Imported);
                }
            });
            entered.wait();
            let lock = github::star_reconciliation_lock(&db.path, "acct").unwrap();
            let held = lock.try_lock().is_err();
            let count = remote.state.calls.load(SeqCst);
            scope.spawn(|| {
                start.wait();
                if first_full {
                    assert_eq!(db.run(&item, &remote).status, ImportStatus::Imported)
                } else {
                    full(&db, &remote, || {}).unwrap()
                }
            });
            start.wait();
            let before_resume = remote.state.calls.load(SeqCst);
            resume.wait();
            assert!(held);
            assert_eq!(before_resume, count);
        });
        for _ in 0..2 {
            assert_eq!(db.query::<i64>("SELECT count(*) FROM repositories WHERE sync_status='active' AND github_starred=1"),2);
            assert_eq!(
                db.query::<i64>("SELECT count(*) FROM ai_jobs WHERE target_id='acct:42'"),
                1
            );
            assert_eq!(remote.state.writes.load(SeqCst), 1);
            full(&db, &remote, || {}).unwrap();
        }
    }
}
