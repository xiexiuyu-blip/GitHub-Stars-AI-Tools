use super::*;
use crate::{
    reading::{
        segments::tests::FILES,
        source::{tests::Fake, SourceRef},
    },
    spend_guard::testing::Dir,
    web_fetch::HttpResponse,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

pub(crate) struct Public {
    pub fixture: usize,
}
impl PublicApi for Public {
    fn fetch(
        &self,
        path: &str,
        etag: Option<&str>,
    ) -> Result<HttpResponse, crate::reading::network::Failure> {
        let name = path
            .trim_start_matches("/repos/")
            .split("/readme?")
            .next()
            .unwrap()
            .to_owned();
        let mut response = Fake {
            name: name.clone(),
            private: false,
            text: FILES
                .iter()
                .chain(super::super::segments::tests::SMALL.iter())
                .nth(self.fixture)
                .unwrap()
                .to_string(),
        }
        .fetch(path, etag)?;
        if !path.contains("/readme?") {
            let number = name
                .rsplit('-')
                .next()
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(match name.as_str() {
                    "fixture/cover" => 1,
                    "fixture/legacy" => 2,
                    "fixture/archived" => 3,
                    "fixture/pending" => 4,
                    "fixture/daily-star" => 5,
                    "fox/canonical" => 42,
                    _ => 7,
                });
            let mut value: Value = serde_json::from_str(&response.body).unwrap();
            value["id"] = json!(number);
            value["description"] = json!(format!("Public tool for project number {number}."));
            response.body = value.to_string()
        }
        Ok(response)
    }
}
#[derive(Default)]
pub(crate) struct Stub {
    pub calls: AtomicUsize,
    pub broken: bool,
}
impl model::Model for Stub {
    fn ask(
        &self,
        system: &str,
        user: &str,
        _cap: u32,
        live: &dyn Fn() -> Result<(), String>,
    ) -> Result<String, String> {
        live()?;
        self.calls.fetch_add(1, SeqCst);
        for bad in [
            "private-note",
            "FSL_READ01_TAIL_MARKER_SEG_FINAL",
            "should_not_fetch",
            "unclosed-fence-test",
            "foxflow transcode",
            "⟦INL_9999⟧",
        ] {
            assert!(!user.contains(bad))
        }
        let body = user.lines().find(|l| l.starts_with(['{', '['])).unwrap();
        let payload: Value = serde_json::from_str(body).unwrap();
        let (key, rows) = if system == prompts::SHORT_DESC_SYSTEM_PROMPT {
            ("items", payload.as_array().unwrap())
        } else {
            assert_eq!(system, prompts::SEGMENT_SLOT_SYSTEM_PROMPT);
            ("slots", payload["slots"].as_array().unwrap())
        };
        if key == "items" {
            assert!(rows.len() <= 8)
        }
        let result = rows
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let tokens = v["text"]
                    .as_str()
                    .unwrap()
                    .split('⟦')
                    .skip(1)
                    .map(|v| format!("⟦{}⟧", v.split('⟧').next().unwrap()))
                    .collect::<String>();
                let zh = if self.broken && i == 0 {
                    "<script>⟦INL_9999⟧".to_owned()
                } else {
                    format!("公开说明{i}{tokens}")
                };
                json!({"id":v["id"],"zh":zh})
            })
            .collect::<Vec<_>>();
        Ok(json!({key:result}).to_string())
    }
}
fn target(d: &Document, i: usize) -> Target {
    Target {
        document_id: d.document_id.clone(),
        revision: d.source.revision.clone(),
        segment_id: d.layout.segments[i].id.clone(),
    }
}
fn request(items: Vec<Target>, id: &str) -> ReadRequest {
    ReadRequest {
        items,
        lang: "zh".into(),
        request_id: id.into(),
        confirmed: true,
        refresh: false,
        confirm_refresh: false,
    }
}
#[test]
fn eight_descriptions_one_request_bad_item_only_and_retry_preserves_the_rest() {
    let d = Dir::new();
    let p = d.path();
    let api = Public { fixture: 0 };
    let docs = (1..=8)
        .map(|i| {
            cache::load(
                p,
                &SourceRef {
                    full_name: format!("org/example-{i}"),
                    repo_id: None,
                    description_only: true,
                    cached_only: false,
                    active_only: false,
                },
                Some(&api),
                generation(),
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    let m = Stub {
        broken: true,
        ..Default::default()
    };
    let mut req = request(
        docs.iter().map(|doc| target(doc, 0)).collect(),
        "eight-readers",
    );
    req.items.push(target(&docs[0], 0));
    assert!(read(p, req.clone(), &api, &m).is_err());
    req.items.pop();
    let out = read(p, req.clone(), &api, &m).unwrap();
    assert_eq!(out.iter().filter(|r| r.retryable).count(), 1);
    assert_eq!(m.calls.load(SeqCst), 1);
    let b = Stub::default();
    assert!(read(p, req.clone(), &api, &b)
        .unwrap()
        .iter()
        .all(|r| !r.retryable));
    assert!(read(p, req, &api, &b).unwrap().iter().all(|r| !r.retryable));
    assert_eq!(b.calls.load(SeqCst), 1)
}
#[test]
fn two_entries_overlapping_one_send_reader_detach_cancel_and_late_reply() {
    let d = Dir::new();
    let p = d.path();
    let api = Public { fixture: 4 };
    let (_, r) = cache::tests::example();
    let a = cache::load(p, &r, Some(&api), generation()).unwrap();
    let b = cache::load(p, &r, Some(&api), generation()).unwrap();
    let first = view(p, &a).unwrap();
    assert!(first.estimate.uncached_segments > 4);
    let mut req = request(vec![target(&a, 0)], "first-reader");
    let second = request(vec![target(&b, 0)], "second-reader");
    struct Blocking {
        stub: Stub,
        begin: std::sync::Barrier,
        finish: std::sync::Barrier,
    }
    impl model::Model for Blocking {
        fn ask(
            &self,
            s: &str,
            u: &str,
            cap: u32,
            f: &dyn Fn() -> Result<(), String>,
        ) -> Result<String, String> {
            self.begin.wait();
            self.finish.wait();
            self.stub.ask(s, u, cap, f)
        }
    }
    let model = Blocking {
        stub: Stub::default(),
        begin: std::sync::Barrier::new(2),
        finish: std::sync::Barrier::new(2),
    };
    let other = Stub::default();
    std::thread::scope(|s| {
        let a = s.spawn(|| read(p, req.clone(), &api, &model).unwrap());
        model.begin.wait();
        let b = s.spawn(|| read(p, second.clone(), &api, &other).unwrap());
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !flights::has_reader("second-reader") && std::time::Instant::now() < until {
            std::thread::yield_now()
        }
        let cancelled = cancel("first-reader".into());
        model.finish.wait();
        assert!(cancelled);
        assert!(a.join().unwrap()[0].retryable);
        assert!(!b.join().unwrap()[0].retryable);
    });
    assert_eq!(model.stub.calls.load(SeqCst), 1);
    assert_eq!(other.calls.load(SeqCst), 0);
    let cached = view(p, &b).unwrap();
    assert!(cached.estimate.estimated_tokens < first.estimate.estimated_tokens);
    req.request_id = "refresh".into();
    req.refresh = true;
    assert!(read(p, req.clone(), &api, &other).is_err());
    req.confirm_refresh = true;
    let bad = Stub {
        broken: true,
        ..Default::default()
    };
    assert!(read(p, req, &api, &bad).unwrap()[0].retryable);
    assert_eq!(
        view(p, &a).unwrap().estimate.estimated_tokens,
        cached.estimate.estimated_tokens
    );
    let req = request(vec![target(&b, 1)], "cancel-unsent");
    cancel(req.request_id.clone());
    assert!(read(p, req, &api, &other).is_err());
    assert_eq!(other.calls.load(SeqCst), 0);
}
#[test]
fn reject_removed_reordered_and_duplicated_slots_and_private_source() {
    let d = Dir::new();
    let p = d.path();
    let (mut api, r) = cache::tests::example();
    api.text = "First paragraph\n\nSecond paragraph".into();
    let doc = cache::load(p, &r, Some(&api), generation()).unwrap();
    let req = request(vec![target(&doc, 0)], "private-test");
    let j = Job {
        doc: doc.clone(),
        segment: doc.layout.segments[0].clone(),
        ticket: Ticket::join("dummy".into(), "dummy".into()).unwrap(),
    };
    for ids in [
        vec!["s_0001"],
        vec!["s_0002", "s_0001"],
        vec!["s_0001", "s_0001"],
    ] {
        let value = json!({"slots":ids.into_iter().map(|id|json!({"id":id,"zh":"中文"})).collect::<Vec<_>>()});
        assert!(model::parse(&[&j], &value.to_string(), false).is_err());
    }
    let m = Stub::default();
    api.private = true;
    let result = read(p, req, &api, &m).unwrap();
    assert!(result[0].retryable);
    assert_eq!(m.calls.load(SeqCst), 0);
}

#[test]
fn legacy_picture_cache_keeps_only_verified_prose_without_sending() {
    let dir = Dir::new();
    let p = dir.path();
    let (api, r) = cache::tests::example();
    let api = Fake {
        text: "Start here.\n\n![Big picture](./docs/big poster.png)\n\nContinue here.".into(),
        ..api
    };
    let doc = cache::load(p, &r, Some(&api), generation()).unwrap();
    let seg = &doc.layout.segments[0];
    let prior = seg.previous.as_ref().unwrap();
    assert!(prior.count > 2);
    let mut words = vec!["不应出现"; prior.count];
    words[prior.indices[0]] = "第一句";
    words[prior.indices[1]] = "第二句";
    cache::save(p, &doc, &prior.hash, &json!(words).to_string()).unwrap();
    let reopened = cache::load(p, &r, Some(&api), generation()).unwrap();
    let v = view(p, &reopened).unwrap();
    assert_eq!(v.estimate.uncached_segments, 0);
    assert_eq!(v.estimate.estimated_tokens, 0);
    assert_eq!(
        json!(v.segments[0].cached_text_by_slot),
        json!({"s_0001":"第一句","s_0002":"第二句"})
    );
    let model = Stub::default();
    let req=serde_json::from_value(json!({"items":[{"documentId":reopened.document_id,"revision":reopened.source.revision,"segmentId":seg.id}],"lang":"zh","confirmed":true,"requestId":"old-cache-projection"})).unwrap();
    let rows = read(p, req, &api, &model).unwrap();
    assert_eq!(rows[0].text_by_slot, v.segments[0].cached_text_by_slot);
    assert_eq!(model.calls.load(SeqCst), 0);
}
