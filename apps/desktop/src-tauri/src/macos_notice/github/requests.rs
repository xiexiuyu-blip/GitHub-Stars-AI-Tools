//! 一次检查的预算覆盖 API、网页回退和每次附件探测。各请求串行收支，不跨检查共享。
use super::*;

pub(super) const INCOMPLETE_BODY: &str = "更新响应未完整读取";

pub(super) struct Requests<F> {
    get: F,
    deadline: tokio::time::Instant,
    remaining: usize,
}

impl<F, T> Requests<F>
where
    F: Fn(Query) -> T,
    T: Future<Output = NoticeResult<Reply>>,
{
    pub(super) fn new(get: F) -> Self {
        Self {
            get,
            deadline: tokio::time::Instant::now() + Duration::from_secs(24),
            remaining: LIMIT,
        }
    }

    pub(super) fn list_deadline(&self) -> tokio::time::Instant {
        self.deadline
            .min(tokio::time::Instant::now() + Duration::from_secs(2))
    }

    pub(super) fn can_read(&self) -> bool {
        self.remaining > 0 && tokio::time::Instant::now() < self.deadline
    }

    pub(super) async fn fetch(&mut self, mut q: Query) -> NoticeResult<Reply> {
        if tokio::time::Instant::now() >= self.deadline
            || (self.remaining == 0 && matches!(q.kind, Kind::List | Kind::Releases | Kind::Byte))
        {
            return Err(ERROR);
        }
        q.body_limit = self.remaining;
        let r = match tokio::time::timeout_at(self.deadline, (self.get)(q))
            .await
            .map_err(|_| ERROR)?
        {
            // 传输层可能已读到部分正文，不能给回退请求重新分配这笔预算。
            Err(INCOMPLETE_BODY) => {
                self.remaining = 0;
                return Err(ERROR);
            }
            result => result?,
        };
        let Some(left) = self.remaining.checked_sub(r.body.len()) else {
            self.remaining = 0;
            return Err(ERROR);
        };
        self.remaining = left;
        Ok(r)
    }
}

#[test]
fn expired_deadline_never_starts_another_request_and_inflight_read_is_cancelled() {
    tauri::async_runtime::block_on(async {
        let mut expired = Requests::new(|_| -> std::future::Ready<NoticeResult<Reply>> {
            panic!("截止后仍启动了传输")
        });
        expired.deadline = tokio::time::Instant::now();
        assert!(expired
            .fetch(query(API, Kind::List).unwrap())
            .await
            .is_err());
        assert!(expired
            .fetch(query(ROOT, Kind::Releases).unwrap())
            .await
            .is_err());
        let mut inflight = Requests::new(|_| std::future::pending::<NoticeResult<Reply>>());
        inflight.deadline = tokio::time::Instant::now() + Duration::from_millis(10);
        assert!(tokio::time::timeout(
            Duration::from_secs(2),
            inflight.fetch(query(API, Kind::List).unwrap())
        )
        .await
        .unwrap()
        .is_err());
    });
}
