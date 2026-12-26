use super::*;
use crate::{
    reading::network::{Failure, PublicApi},
    web_fetch::HttpResponse,
};
use serde_json::{json, Value};
use std::sync::atomic::AtomicU32;

struct Fake {
    key: String,
    core: AtomicU32,
    search: Option<u32>,
    history: Mutex<Vec<String>>,
}
impl Fake {
    fn new(name: &str, core: u32, search: Option<u32>) -> Self {
        Self {
            key: name.into(),
            core: AtomicU32::new(core),
            search,
            history: Mutex::default(),
        }
    }
    fn counts(&self) -> (usize, usize) {
        let h = self.history.lock().unwrap();
        let s = h.iter().filter(|v| v.contains("/search/")).count();
        (s, h.len() - s)
    }
}
impl Api for Fake {
    fn identity(&self) -> &str {
        &self.key
    }
    fn authenticated(&self) -> bool {
        self.key != "anonymous"
    }
    fn remaining(&self, r: Resource) -> Option<u32> {
        if r == Resource::Core {
            Some(self.core.load(Ordering::SeqCst))
        } else {
            self.search
        }
    }
}
impl PublicApi for Fake {
    fn fetch(&self, path: &str, etag: Option<&str>) -> Result<HttpResponse, Failure> {
        self.history.lock().unwrap().push(path.into());
        let mut code = 200;
        let v = if path.starts_with("/search/") {
            assert!(
                path.contains("is%3Apublic")
                    && !path.contains("created")
                    && !path.contains("private")
            );
            let items=(1..=11).map(|i|json!({"full_name":format!("public/tool-{i}"),"id":i,"private":i==9,"visibility":if i==10{"private"}else{"public"},"fork":i==11,"created_at":"2019-01-01T00:00:00Z","pushed_at":"2026-11-01T00:00:00Z"})).collect::<Vec<_>>();
            json!({"items":items})
        } else if path == "/cache" {
            if etag == Some("one") {
                code = 304
            }
            json!({"ok":true})
        } else if let Some(n) = path.strip_prefix("/status/") {
            code = n.parse().unwrap();
            Value::Null
        } else {
            self.core.fetch_sub(1, Ordering::SeqCst);
            if path.ends_with("/readme") {
                json!({"type":"file","encoding":"base64","content":"V29ya3Mgb2ZmbGluZSB3aXRoIGEgR1VJ"})
            } else {
                json!({"draft":false,"prerelease":false,"tag_name":"v1","assets":[{"name":"app-windows-x64-setup.exe","size":1024,"state":"uploaded"}],"published_at":"2026-10-01T00:00:00Z"})
            }
        };
        Ok(HttpResponse {
            status: code,
            headers: vec![("etag".into(), "one".into())],
            body: v.to_string(),
        })
    }
}
fn plan() -> Conditions {
    let mut c = Conditions {
        github_queries: vec!["editor tool".into(), "design tool".into()],
        pushed_after: Some("2024-01-01".into()),
        ..Default::default()
    };
    c.hard_constraints.require_installer = true;
    c.hard_constraints.require_offline = true;
    c.hard_constraints.require_gui = true;
    c.hard_constraints.target_os = vec!["windows".into()];
    c
}
fn verify_req(ticket: &str) -> Verify {
    Verify {
        ticket: ticket.into(),
        request_id: "test-evidence".into(),
        older: false,
        repo_id: None,
        confirmed: true,
    }
}
#[test]
fn five_candidates_eight_core_no_duplicate_or_private_and_budget_threshold() {
    for (name, quota, search, count) in [
        ("anonymous", 200, Some(5), (1, 0)),
        ("unknown", 200, None, (1, 0)),
        ("low", 100, Some(5), (2, 0)),
        ("border", 101, Some(5), (2, 1)),
        ("full", 400, Some(5), (2, 8)),
    ] {
        let a = Fake::new(name, quota, search);
        let first = find(&a, plan(), "test-search", generation()).unwrap();
        assert_eq!(first.items.len(), 8);
        assert_eq!(first.automatic, count.1 > 0);
        if first.automatic {
            let proof = verify(&a, verify_req(&first.ticket)).unwrap();
            if count.1 == 8 {
                assert!(
                    proof.items[0].checks.iter().all(|c| c.state == "satisfied"),
                    "{:?}",
                    proof.items[0]
                )
            }
        }
        assert!(verify(&a, verify_req(&first.ticket)).is_err());
        assert_eq!(a.counts(), count);
        let h = a.history.lock().unwrap();
        assert!(!h.iter().any(|s| s.contains("/6/")));
        assert!(h[0].contains("pushed%3A%3E%3D2024-01-01"));
        eprintln!("{} search={} core={}", name, count.0, count.1)
    }
}
#[test]
fn cache_304_status_identity_and_cancel_never_switch_auth() {
    let api = Fake::new("cache-owner", 500, None);
    for refresh in [false, false, true] {
        assert_eq!(
            remote::get(&api, "/cache", 300, false, refresh).unwrap().0["ok"],
            true
        )
    }
    assert_eq!(api.counts(), (0, 2));
    for s in [401, 403, 422, 429] {
        assert!(remote::get(&api, &format!("/status/{s}"), 300, false, false).is_err())
    }
    assert!(remote::get(&api, "/status/404", 300, false, false)
        .unwrap()
        .0
        .is_null());
    cancel("cancelled-test".into()).unwrap();
    assert!(find(&api, plan(), "cancelled-test", generation()).is_err());
    let first = find(&api, plan(), "credential-change", generation()).unwrap();
    let other = Fake::new("other", 500, None);
    assert!(verify(&other, verify_req(&first.ticket)).is_err());
    assert_eq!(other.counts(), (0, 0))
}
#[test]
fn paid_cloud_cli_excluded_old_repo_recent_push_unknown_offline() {
    let a = Fake::new("proof", 200, None);
    let p = plan();
    let mut item = find(&a, p.clone(), "proof-request", generation())
        .unwrap()
        .items
        .remove(0);
    for (raw, expected) in [
        ("Fully offline desktop app with GUI", "satisfied"),
        ("Paid API only", "conflict"),
        ("CLI only", "conflict"),
        ("desktop app", "unverified"),
    ] {
        item.description = Some(raw.into());
        evidence::check(&mut item, &p, None, None);
        let state = |k: &str| {
            item.checks
                .iter()
                .find(|c| c.key == k)
                .unwrap()
                .state
                .as_str()
        };
        assert_eq!(state("pushed_after"), "satisfied");
        assert_eq!(
            state(if raw == "CLI only" {
                "require_gui"
            } else {
                "require_offline"
            }),
            expected
        );
    }
}

pub(crate) mod claims;
