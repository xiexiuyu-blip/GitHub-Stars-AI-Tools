//! 同段只有一个执行者。订阅与实际 HTTP 分开，最后一个订阅离开才撤去发送资格。
use super::*;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Condvar, LazyLock, Mutex},
    time::Duration,
};

type ResultRow = Result<String, String>;
#[derive(Default)]
struct State {
    readers: HashSet<String>,
    result: Option<ResultRow>,
}
#[derive(Default)]
struct Flight {
    state: Mutex<State>,
    done: Condvar,
}
#[derive(Default)]
struct Active {
    jobs: HashMap<String, Arc<Flight>>,
    cancelled: VecDeque<String>,
}
static ACTIVE: LazyLock<Mutex<Active>> = LazyLock::new(Default::default);
pub struct Ticket {
    key: String,
    reader: String,
    job: Arc<Flight>,
    pub lead: bool,
}
impl Ticket {
    pub fn join(key: String, reader: String) -> Result<Self, String> {
        let mut a = ACTIVE.lock().map_err(|_| EXPIRED)?;
        if a.cancelled.contains(&reader) || a.jobs.len() >= 96 {
            return Err(PAUSE.into());
        }
        let lead = !a.jobs.contains_key(&key);
        let job = a.jobs.entry(key.clone()).or_default().clone();
        job.state
            .lock()
            .map_err(|_| EXPIRED)?
            .readers
            .insert(reader.clone());
        Ok(Self {
            key,
            reader,
            job,
            lead,
        })
    }
    pub fn active(&self) -> bool {
        self.job.state.lock().is_ok_and(|s| !s.readers.is_empty())
    }
    pub fn finish(&self, value: ResultRow) {
        if let Ok(mut s) = self.job.state.lock() {
            if s.result.is_none() {
                s.result = Some(value);
                self.job.done.notify_all()
            }
        }
    }
    pub fn wait(&self) -> ResultRow {
        let s = self.job.state.lock().map_err(|_| EXPIRED)?;
        let (s, _) = self
            .job
            .done
            .wait_timeout_while(s, Duration::from_secs(100), |s| {
                s.result.is_none() && s.readers.contains(&self.reader)
            })
            .map_err(|_| EXPIRED)?;
        if !s.readers.contains(&self.reader) {
            return Err(PAUSE.into());
        }
        s.result.clone().unwrap_or_else(|| Err(NET.into()))
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        if self.lead {
            self.finish(Err(NET.into()));
            if let Ok(mut a) = ACTIVE.lock() {
                a.jobs.remove(&self.key);
            }
        }
    }
}
pub fn cancel(reader: String) -> bool {
    let Ok(mut a) = ACTIVE.lock() else {
        return false;
    };
    if a.cancelled.len() >= 512 {
        a.cancelled.pop_front();
    }
    a.cancelled.push_back(reader.clone());
    let mut detached = false;
    for job in a.jobs.values() {
        if let Ok(mut s) = job.state.lock() {
            detached |= s.readers.remove(&reader);
            job.done.notify_all();
        }
    }
    detached
}

#[cfg(test)]
pub(super) fn has_reader(id: &str) -> bool {
    ACTIVE
        .lock()
        .unwrap()
        .jobs
        .values()
        .any(|j| j.state.lock().unwrap().readers.contains(id))
}
