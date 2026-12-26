use super::*;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

fn numbered(id: &str) -> SourceRef {
    SourceRef {
        full_name: format!("example/media-{id}"),
        repo_id: Some(id.into()),
        ..reference()
    }
}

// 先生成完整的响应再交出控制权。通道规定完成顺序，超时只用于报告死锁。
struct PairApi {
    private: bool,
    gate: Option<(Sender<()>, Receiver<()>)>,
}
impl PublicApi for PairApi {
    fn fetch(&self, path: &str, etag: Option<&str>) -> Result<HttpResponse, Failure> {
        let mut res = scheduler::tests::Public { fixture: 0 }.fetch(path, etag)?;
        if !path.contains("/readme?") {
            if self.private {
                let mut info: Value = serde_json::from_str(&res.body).unwrap();
                info["private"] = json!(true);
                info["visibility"] = json!("private");
                res.body = info.to_string();
            }
            if let Some((ready, go)) = &self.gate {
                ready.send(()).unwrap();
                go.recv_timeout(Duration::from_secs(8)).unwrap();
            }
        }
        Ok(res)
    }
}
fn overlapping<T: Send>(
    p: &Path,
    reference: SourceRef,
    private: bool,
    during: impl FnOnce() -> T,
) -> (T, Result<std::sync::Arc<source::Document>, String>) {
    let (ready, wait) = channel();
    let (go, hold) = channel();
    std::thread::scope(|scope| {
        let api = PairApi {
            private,
            gate: Some((ready, hold)),
        };
        let waiting = scope.spawn(move || cache::load(p, &reference, Some(&api), generation()));
        wait.recv_timeout(Duration::from_secs(8)).unwrap();
        let first = during();
        go.send(()).unwrap();
        (first, waiting.join().unwrap())
    })
}
fn revoke(p: &Path, id: &str) -> String {
    cache::load(
        p,
        &numbered(id),
        Some(&PairApi {
            private: true,
            gate: None,
        }),
        generation(),
    )
    .unwrap_err()
}
fn seed(p: &Path, id: &str) -> std::sync::Arc<source::Document> {
    let good = scheduler::tests::Public { fixture: 0 };
    let doc = cache::load(p, &numbered(id), Some(&good), generation()).unwrap();
    cache::save(p, &doc, &doc.layout.segments[0].hash, r#"["译文占位"]"#).unwrap();
    doc
}
fn offline(p: &Path, id: &str) -> bool {
    source::open(
        p,
        &SourceRef {
            cached_only: true,
            ..numbered(id)
        },
    )
    .is_ok()
}
fn list(p: &Path, account: Option<&str>) -> Channel {
    let read = execute(
        p,
        Request {
            op: "list".into(),
            account_id: account.map(str::to_owned),
            ..Default::default()
        },
        generation(),
        None,
    )
    .unwrap();
    assert_eq!(read.channels.len(), 1);
    read.channels.into_iter().next().unwrap()
}
fn assert_channel(old: &Channel, new: &Channel, removed: &[&str]) {
    assert_eq!(
        (
            &new.id,
            &new.name,
            new.position,
            &new.rules,
            new.captured_at,
            new.page
        ),
        (
            &old.id,
            &old.name,
            old.position,
            &old.rules,
            old.captured_at,
            old.page
        )
    );
    let expected = old
        .items
        .iter()
        .filter(|v| !removed.contains(&v.repo_id.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(json!(new.items), json!(expected));
}
#[test]
fn independent_b5_paired_live_withdrawals() {
    let mut broken = Vec::new();
    for overlap in [false, true] {
        for (fast, slow) in [("8", "7"), ("7", "8")] {
            let d = Dir::new();
            let p = d.path();
            let (_, local) = create(p, None, "两项复查");
            connect(p, "81");
            let (_, account) = create(p, Some("81"), "账号频道");
            let docs = ["7", "8"].map(|i| seed(p, i));
            let (first, second) = if overlap {
                let (a, b) = overlapping(p, numbered(slow), true, || revoke(p, fast));
                (a, b.unwrap_err())
            } else {
                (revoke(p, fast), revoke(p, slow))
            };
            let live = docs
                .each_ref()
                .map(|x| source::require(p, &x.document_id, &x.source.revision).is_ok());
            let trans: usize = open_db(p)
                .unwrap()
                .query_row("SELECT count(*) FROM reading_translations", [], |r| {
                    r.get(0)
                })
                .unwrap();
            let late = docs
                .each_ref()
                .map(|x| cache::save(p, x, "late", "[]").is_ok());
            source::forget(p);
            let cached = ["7", "8"].map(|i| offline(p, i));
            let a = list(p, None);
            let b = list(p, Some("81"));
            println!("OVERLAP={overlap} first={fast} second={slow} local={} account={} active={live:?} offline={cached:?} late={late:?} translations={trans}",a.items.len(),b.items.len());
            if a.items.len() != 18
                || b.items.len() != 18
                || live != [false; 2]
                || cached != [false; 2]
                || late != [false; 2]
                || trans != 0
            {
                broken.push((overlap, fast, slow));
                continue;
            }
            assert_eq!(first, Failure::Revoked.message());
            assert_eq!(second, Failure::Revoked.message());
            assert_channel(&local, &a, &["7", "8"]);
            assert_channel(&account, &b, &["7", "8"]);
        }
    }
    assert!(broken.is_empty(), "pairs violating revocation {broken:?}");
}

#[test]
fn old_public_alias_cannot_republish_but_independent_success_survives() {
    for id in [Some("7"), None, Some("8")] {
        let d = Dir::new();
        let p = d.path();
        let (_, ch) = create(p, None, "先前的名称");
        seed(p, "7");
        let late = match id {
            Some("8") => numbered("8"),
            _ => SourceRef {
                full_name: "past/old-7".into(),
                repo_id: id.map(str::to_owned),
                ..reference()
            },
        };
        let (_, reply) = overlapping(p, late.clone(), false, || revoke(p, "7"));
        assert_eq!(reply.is_ok(), id == Some("8"));
        assert_channel(&ch, &list(p, None), &["7"]);
        source::forget(p);
        assert!(!offline(p, "7"));
        assert_eq!(
            source::open(
                p,
                &SourceRef {
                    cached_only: true,
                    ..late
                }
            )
            .is_ok(),
            id == Some("8")
        );
    }
}

#[test]
fn withdrawals_remain_visible_across_intervening_requests() {
    let d = Dir::new();
    let p = d.path();
    let (_, ch) = create(p, None, "连续撤回");
    seed(p, "7");
    seed(p, "8");
    let alias = SourceRef {
        full_name: "past/old-7".into(),
        repo_id: None,
        ..reference()
    };
    let (_, reply) = overlapping(p, alias, false, || {
        revoke(p, "8");
        revoke(p, "7");
    });
    assert!(reply.is_err());
    assert_channel(&ch, &list(p, None), &["7", "8"]);
    // 新请求再次经过公开核实，不继承发起之前的撤回。
    let fresh = seed(p, "7");
    assert!(source::require(p, &fresh.document_id, &fresh.source.revision).is_ok());
    assert!(!offline(p, "8"));
}
