//! 无凭据的回环替身。收件端记录顺序和状态码，拒绝的 PUT 也计为一次尝试。
use super::*;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::Duration,
};

pub(super) const BY_NAME: &str = "GET /repos/fox/canonical";
pub(super) const BY_ID: &str = "GET /repositories/42";
const CANONICAL: &str = "fox/canonical";
const RENAMED: &str = "fox/renamed";

#[derive(Default)]
pub(super) struct State {
    pub(super) starred: AtomicBool,
    pub(super) writes: AtomicUsize,
    pub(super) calls: AtomicUsize,
    stop: AtomicBool,
    reassigned: AtomicBool,
    successor_starred: AtomicBool,
    replies: Mutex<VecDeque<(&'static str, u16, &'static str)>>,
    received: Mutex<Vec<(String, u16)>>,
}

impl State {
    fn original_name(&self) -> &'static str {
        if self.reassigned.load(SeqCst) {
            RENAMED
        } else {
            CANONICAL
        }
    }

    fn star_flag(&self, name: &str) -> Option<&AtomicBool> {
        if name == self.original_name() {
            Some(&self.starred)
        } else if self.reassigned.load(SeqCst) && name == CANONICAL {
            Some(&self.successor_starred)
        } else {
            None
        }
    }

    fn response(&self, request: &str, target: &str) -> (u16, String) {
        let mut replies = self.replies.lock().unwrap();
        if replies.front().is_some_and(|r| r.0 == request) {
            let (_, code, body) = replies.pop_front().unwrap();
            return (code, body.to_owned());
        }
        if request == "GET /star" || request == "PUT /star" {
            let code = match self.star_flag(target) {
                None => 422,
                Some(flag) if request == "PUT /star" || flag.load(SeqCst) => 204,
                _ => 404,
            };
            return (code, String::new());
        }

        let mut repos = vec![
            ("acct:9", "other/old", true),
            (REPO_ID, self.original_name(), self.starred.load(SeqCst)),
        ];
        if self.reassigned.load(SeqCst) {
            repos.push(("acct:43", CANONICAL, self.successor_starred.load(SeqCst)));
        }
        if let Some(page) = request
            .strip_prefix("GET /stars?page=")
            .and_then(|s| s.parse::<u32>().ok())
            .and_then(|n| n.checked_sub(1))
        {
            let rows: Vec<_> = repos
                .iter()
                .filter(|r| r.2)
                .skip(page as usize)
                .take(1)
                .map(|r| (r.0, r.1))
                .collect();
            return (200, serde_json::to_string(&rows).unwrap());
        }
        for (id, name, _) in repos {
            if request.strip_prefix("GET /repos/") == Some(name)
                || request
                    .strip_prefix("GET /repositories/")
                    .is_some_and(|n| id.strip_prefix("acct:") == Some(n))
            {
                return (200, serde_json::to_string(&("acct", id, name)).unwrap());
            }
        }
        (404, String::new())
    }
}

pub(super) struct Local {
    addr: std::net::SocketAddr,
    pub(super) state: Arc<State>,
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
    pub(super) fn new() -> Self {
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
                let mut reader = BufReader::new((&stream).take(1024));
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let request = line.strip_suffix(" HTTP/1.1\r\n").unwrap().to_owned();
                assert!(request.starts_with("GET ") || request == "PUT /star");
                let mut target = String::new();
                loop {
                    line.clear();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.to_ascii_lowercase().starts_with("authorization:"));
                    if let Some(name) = line.strip_prefix("X-Fixture-Repository: ") {
                        target = name.trim_end().to_owned();
                    }
                }

                let (code, body) = shared.response(&request, &target);
                if request == "PUT /star" {
                    shared.writes.fetch_add(1, SeqCst);
                    if code == 204 {
                        shared.star_flag(&target).unwrap().store(true, SeqCst);
                    }
                }
                shared.received.lock().unwrap().push((request, code));
                shared.calls.fetch_add(1, SeqCst);
                write!(stream, "HTTP/1.1 {code} Fixture\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        Self {
            addr,
            state,
            worker: Some(worker),
        }
    }

    pub(super) fn reassign_original_name(&self, successor_starred: bool) {
        self.state
            .successor_starred
            .store(successor_starred, SeqCst);
        self.state.reassigned.store(true, SeqCst);
    }

    pub(super) fn reply_once(&self, request: &'static str, code: u16, body: &'static str) {
        self.state
            .replies
            .lock()
            .unwrap()
            .push_back((request, code, body));
    }

    pub(super) fn received_since(&self, before: usize) -> Vec<(String, u16)> {
        self.state.received.lock().unwrap()[before..].to_vec()
    }

    fn request(&self, method: &str, target: Option<&str>) -> (u16, String) {
        let mut stream = TcpStream::connect(self.addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        let header = target
            .map(|name| format!("X-Fixture-Repository: {name}\r\n"))
            .unwrap_or_default();
        write!(
            stream,
            "{method} HTTP/1.1\r\nHost: localhost\r\n{header}Connection: close\r\n\r\n"
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        let status = headers
            .strip_prefix("HTTP/1.1 ")
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        (status, body.to_owned())
    }

    pub(super) fn page(&self, page: u32) -> Result<Vec<github::StarredRepository>, String> {
        let (code, body) = self.request(&format!("GET /stars?page={page}"), None);
        if code != 200 {
            return Err(format!("分页读取失败：{code}"));
        }
        let rows: Vec<(&str, &str)> =
            serde_json::from_str(&body).map_err(|_| "分页回执不完整".to_owned())?;
        Ok(rows
            .into_iter()
            .map(|(id, name)| repository(id, name))
            .collect())
    }
}

impl StarRemote for Local {
    fn repository(
        &self,
        account: &str,
        lookup: RepositoryLookup<'_>,
    ) -> Result<github::StarredRepository, String> {
        assert_eq!(account, "acct");
        let path = match lookup {
            RepositoryLookup::Name(name) => format!("GET /repos/{name}"),
            RepositoryLookup::Id(id) => format!("GET /repositories/{id}"),
        };
        let (code, body) = self.request(&path, None);
        if code != 200 {
            return Err(format!("仓库查询失败：{code}"));
        }
        let (owner, id, name): (String, String, String) =
            serde_json::from_str(&body).map_err(|_| "仓库回执不完整".to_owned())?;
        let mut repo = repository(&id, &name);
        repo.account_id = owner;
        Ok(repo)
    }

    fn is_starred(&self, full_name: &str) -> Result<bool, String> {
        match self.request("GET /star", Some(full_name)).0 {
            204 => Ok(true),
            404 => Ok(false),
            code => Err(format!("收藏状态读取失败：{code}")),
        }
    }

    fn star(&self, full_name: &str) -> Result<(), auth::PutError> {
        match self.request("PUT /star", Some(full_name)).0 {
            204 => Ok(()),
            403 => Err(auth::PutError::Rejected("GitHub 拒绝收藏".into())),
            code => Err(auth::PutError::Unconfirmed(format!(
                "收藏结果未确认：{code}"
            ))),
        }
    }
}
