use super::super::followup::{Selection, Series, Stage};
use super::*;
use std::{collections::VecDeque, sync::Arc};
use tokio::time::{sleep, Instant};

fn simulated(f: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(f);
}
type Step = (Kind, u64, NoticeResult<Reply>);
fn steps(latest: u16, ms: u64, listing: NoticeResult<Reply>) -> Vec<Step> {
    vec![
        (Kind::List, 6010, Err(ERROR)),
        (
            Kind::Latest,
            1660,
            Ok(Reply {
                code: 302,
                location: format!("{ROOT}/tag/v2.2.2"),
                ..Default::default()
            }),
        ),
        (
            Kind::Head,
            5860,
            Ok(Reply {
                code: 302,
                location: "https://objects.githubusercontent.com/fixture".into(),
                ..Default::default()
            }),
        ),
        (Kind::Head, 2190, Ok(package(latest))),
        (Kind::Releases, ms, listing),
    ]
}
fn package(code: u16) -> Reply {
    Reply {
        code,
        media: "application/octet-stream".into(),
        size: Some(32),
        ..Default::default()
    }
}
fn list(tag: &str) -> Reply {
    Reply {
        code: 200,
        media: "text/html".into(),
        body: win01::listing(&[(tag, "")]),
        ..Default::default()
    }
}
fn newer(delay: u64) -> Vec<Step> {
    let mut steps = steps(200, delay, Ok(list("v2.3.0")));
    steps.push((Kind::Head, 80, Ok(package(200))));
    steps
}

#[derive(Default)]
struct Trace {
    calls: Mutex<Vec<(Kind, Instant)>>,
    stages: Mutex<Vec<(u64, Stage)>>,
    completed: Mutex<Vec<Instant>>,
}
impl Trace {
    async fn run(self: &Arc<Self>, series: &Series, steps: Vec<Step>) -> NoticeResult<Selection> {
        let dir = tempfile::tempdir().unwrap();
        let queue = Arc::new(Mutex::new(VecDeque::from(steps)));
        let calls = self.clone();
        let signals = self.clone();
        series
            .start(
                dir.path().join("cache.json"),
                MAC,
                move |q| {
                    let (kind, delay, answer) =
                        queue.lock().unwrap().pop_front().expect("多出一次传输");
                    assert_eq!(q.kind, kind);
                    calls.calls.lock().unwrap().push((q.kind, Instant::now()));
                    let work = calls.clone();
                    async move {
                        sleep(Duration::from_millis(delay)).await;
                        work.completed.lock().unwrap().push(Instant::now());
                        answer
                    }
                },
                move |id, stage| signals.stages.lock().unwrap().push((id, stage)),
            )
            .await
    }
    fn elapsed(&self) -> u128 {
        self.calls.lock().unwrap()[0].1.elapsed().as_millis()
    }
    fn patches(&self) -> Vec<(u64, String)> {
        self.stages
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(id, s)| match s {
                Stage::Patch(p) => Some((*id, p.tag.clone())),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn trace_22780_returns_partial_2000_after_verified_package_no_second_fetch() {
    simulated(async {
        let log = Arc::new(Trace::default());
        let first = log
            .run(&Series::default(), steps(200, 6010, Err(ERROR)))
            .await
            .unwrap();
        assert!(first.partial);
        assert_eq!(first.pick.unwrap().tag, "v2.2.2");
        assert_eq!(
            *log.stages.lock().unwrap(),
            [(first.id, Stage::Started), (first.id, Stage::Fallback)]
        );
        let sent = log.calls.lock().unwrap().clone();
        assert_eq!(sent.len(), 5);
        assert_eq!(sent[4].1.elapsed(), Duration::from_millis(2000));
        assert_eq!(log.elapsed(), 17720);
        sleep(Duration::from_millis(4011)).await;
        let last = log.completed.lock().unwrap()[4];
        let measured = (last - sent[0].1).as_millis();
        assert_eq!(measured, 21730);
        // 原轨迹另有 1050 ms 未归因；不把它编入任何一个网络阶段。
        assert_eq!(measured + 1050, 22780);
        assert!(log.patches().is_empty());
        assert_eq!(log.calls.lock().unwrap().len(), 5);
    })
}

#[test]
fn fast_full_list_and_early_failure_are_distinct_and_no_success_before_verification() {
    simulated(async {
        let log = Arc::new(Trace::default());
        let series = Series::default();
        let full = log.run(&series, newer(100)).await.unwrap();
        assert_eq!(full.pick.unwrap().tag, "v2.3.0");
        assert!(!full.partial);
        let full = log
            .run(&series, steps(200, 100, Ok(list("v2.2.2"))))
            .await
            .unwrap();
        assert_eq!(full.pick.unwrap().tag, "v2.2.2");
        assert!(!full.partial);
        assert!(
            log.run(&series, steps(200, 10, Err(ERROR)))
                .await
                .unwrap()
                .partial
        );
        assert!(log
            .run(&series, steps(404, 3100, Err(ERROR)))
            .await
            .is_err());
        let log = Arc::new(Trace::default());
        let miss = log
            .run(&series, steps(404, 3100, Ok(list("v2.2.2"))))
            .await
            .unwrap();
        assert!(!miss.partial && miss.pick.is_none());
        assert_eq!(log.elapsed(), 18820);
        assert!(log
            .run(
                &series,
                vec![(Kind::List, 50, Err(ERROR)), (Kind::Latest, 50, Err(ERROR))]
            )
            .await
            .is_err());
        let recovery = Reply {
            code: 200,
            body: serde_json::to_vec(&[row("v2.3.0", MAC)]).unwrap(),
            ..Default::default()
        };
        assert!(
            !log.run(&series, vec![(Kind::List, 40, Ok(recovery))])
                .await
                .unwrap()
                .partial
        );
        assert!(log.patches().is_empty());
    })
}

#[test]
fn only_one_late_patch_on_same_round_stale_delivery_and_expired_probe_are_blocked() {
    simulated(async {
        let log = Arc::new(Trace::default());
        let series = Series::default();
        let first = log.run(&series, newer(3000)).await.unwrap();
        assert!(first.partial);
        sleep(Duration::from_millis(1100)).await;
        assert_eq!(log.patches(), [(first.id, "v2.3.0".to_owned())]);
        assert_eq!(log.calls.lock().unwrap().len(), 6);
        let later = log.run(&series, newer(3000)).await.unwrap();
        assert!(later.partial && later.id != first.id);
        let ok = Reply {
            code: 200,
            body: b"[]".to_vec(),
            ..Default::default()
        };
        log.run(&series, vec![(Kind::List, 20, Ok(ok))])
            .await
            .unwrap();
        sleep(Duration::from_millis(1100)).await;
        assert_eq!(log.patches().len(), 1);
        let log = Arc::new(Trace::default());
        let mut slow = newer(5900);
        slow.last_mut().unwrap().1 = 3900;
        assert!(log.run(&series, slow).await.unwrap().partial);
        sleep(Duration::from_secs(10)).await;
        assert!(log.patches().is_empty());
        assert_eq!(log.completed.lock().unwrap().len(), 5);
        assert_eq!(log.calls.lock().unwrap().len(), 6);
    })
}
#[test]
fn two_clicks_share_one_foreground_and_one_continuation() {
    simulated(async {
        let flight = Arc::new(Flight::default());
        let series = Series::default();
        let log = Arc::new(Trace::default());
        let click = || {
            let (flight, series, log) = (flight.clone(), series.clone(), log.clone());
            tokio::spawn(async move {
                flight
                    .run(|| async {
                        Ok(serde_json::to_vec(&log.run(&series, newer(3200)).await?).unwrap())
                    })
                    .await
                    .unwrap()
            })
        };
        let a = click();
        let b = click();
        assert_eq!(a.await.unwrap(), b.await.unwrap());
        sleep(Duration::from_secs(2)).await;
        assert_eq!(log.patches().len(), 1);
        assert_eq!(log.calls.lock().unwrap().len(), 6);
    })
}

#[test]
fn remaining_total_is_shorter_than_two_seconds_and_late_listing_cannot_restart() {
    simulated(async {
        let log = Arc::new(Trace::default());
        let mut script = steps(200, 4200, Ok(list("v2.3.0")));
        script.insert(
            3,
            (
                Kind::Head,
                5990,
                Ok(Reply {
                    code: 302,
                    location: "https://objects.githubusercontent.com/fixture-2".into(),
                    ..Default::default()
                }),
            ),
        );
        script.insert(
            4,
            (
                Kind::Head,
                1090,
                Ok(Reply {
                    code: 302,
                    location: "https://objects.githubusercontent.com/fixture-3".into(),
                    ..Default::default()
                }),
            ),
        );
        let result = log.run(&Series::default(), script).await.unwrap();
        assert!(result.partial && result.pick.is_some());
        assert_eq!(log.elapsed(), 24_000);
        assert_eq!(
            log.calls.lock().unwrap()[6].1.elapsed(),
            Duration::from_millis(1200)
        );
        sleep(Duration::from_secs(8)).await;
        assert!(log.patches().is_empty());
        assert_eq!(log.calls.lock().unwrap().len(), 7);
        assert_eq!(log.completed.lock().unwrap().len(), 6);
    })
}
