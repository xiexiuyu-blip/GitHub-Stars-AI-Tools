use super::*;
use crate::spend_guard::testing::Dir;
use source::tests::Fake;

pub(crate) fn example() -> (Fake, SourceRef) {
    let name = "org/reader".to_owned();
    (
        Fake {
            name: name.clone(),
            private: false,
            text: "First paragraph".into(),
        },
        SourceRef {
            full_name: name,
            repo_id: Some("7".into()),
            description_only: false,
            cached_only: false,
            active_only: false,
        },
    )
}

#[test]
fn public_cache_uses_path_version_and_segment_not_model_and_blocks_old_replies() {
    let d = Dir::new();
    let p = d.path();
    let c = open_db(p).unwrap();
    let (mut api, mut r) = example();
    let a = load(p, &r, Some(&api), generation()).unwrap();
    save(p, &a, "stable", "[]").unwrap();
    r.cached_only = true;
    let offline = load(p, &r, None, generation()).unwrap();
    assert!(offline.offline);
    assert_eq!(
        get(&c, &offline.source, "stable").unwrap().as_deref(),
        Some("[]")
    );
    assert!(save(p, &offline, "bad", "{}").is_err());
    c.execute("UPDATE reading_sources SET etag=NULL", [])
        .unwrap();
    r.cached_only = false;
    api.text.push_str("\n\nUpdated");
    let b = load(p, &r, Some(&api), generation()).unwrap();
    assert_ne!(b.source.revision, a.source.revision);
    assert!(save(p, &a, "stable", "old").is_err());
    assert_eq!(get(&c, &b.source, "stable").unwrap().as_deref(), Some("[]"));
    assert!(get(&c, &b.source, "new").unwrap().is_none());
    let mut moved = b.source.clone();
    moved.source_path = "elsewhere".into();
    assert!(get(&c, &moved, "stable").unwrap().is_none());
    c.execute(
        "UPDATE reading_translations SET prompt_version='legacy'",
        [],
    )
    .unwrap();
    assert!(get(&c, &b.source, "stable").unwrap().is_none());
    api.private = true;
    assert!(load(p, &r, Some(&api), generation()).is_err());
    assert!(source::require(p, &b.document_id, &b.source.revision).is_err());
    assert!(get(&c, &b.source, "stable").is_err());
    r.cached_only = true;
    assert!(load(p, &r, None, generation()).is_err());
    assert_eq!(
        c.query_row("SELECT count(*) FROM reading_translations", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[test]
fn clear_only_removes_public_cache_and_disconnected_owner_cannot_publish() {
    let d = Dir::new();
    let p = d.path();
    let c = open_db(p).unwrap();
    let (api, r) = example();
    c.execute_batch("UPDATE github_accounts SET connection_status='connected' WHERE id='acct';
 INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at) VALUES('acct:7','acct','org','reader','org/reader','https://github.com/org/reader','2026-01-01');
 INSERT INTO annotations(repo_id,account_id,note_md) VALUES('acct:7','acct','private');
 INSERT INTO repo_readmes(repo_id,raw_markdown,content_hash,source_path,fetched_at) VALUES('acct:7','local','hash','README.md','2026-01-01');
 INSERT INTO ai_spend_requests(request_id,usage_scope,status,reserved_tokens,reserved_at) VALUES('existing','read','reserved',10,'2026-01-01');").unwrap();
    let a = load(p, &r, Some(&api), generation()).unwrap();
    assert_eq!(a.library_id.as_deref(), Some("acct:7"));
    save(p, &a, "h", "[]").unwrap();
    assert!(clear(p, false).is_err());
    c.execute(
        "UPDATE github_accounts SET connection_status='disconnected'",
        [],
    )
    .unwrap();
    assert!(source::require(p, &a.document_id, &a.source.revision).is_err());
    assert!(save(p, &a, "h", "old").is_err());
    let same = load(p, &r, Some(&api), generation()).unwrap();
    assert_eq!(same.owner, None);
    assert_eq!(get(&c, &same.source, "h").unwrap().as_deref(), Some("[]"));
    clear(p, true).unwrap();
    assert!(source::require(p, &same.document_id, &same.source.revision).is_err());
    assert!(c.query_row("SELECT (SELECT count(*) FROM reading_sources)=0 AND (SELECT count(*) FROM reading_translations)=0 AND (SELECT raw_markdown FROM repo_readmes)='local' AND (SELECT note_md FROM annotations)='private' AND (SELECT reserved_tokens FROM ai_spend_requests)=10",[],|r|r.get::<_,bool>(0)).unwrap());
}

#[test]
fn v231_cache_pools_evict_only_the_same_kind() {
    use crate::reading::scheduler::tests::Public;
    for (docs, parts, short) in [(64, 32, 32), (1, 10, 200)] {
        let d = Dir::new();
        let p = d.path();
        let db = open_db(p).unwrap();
        let insert = |i: usize, desc: bool, n: usize| {
            let r = SourceRef {
                full_name: format!("org/cache-{i}"),
                repo_id: Some(i.to_string()),
                description_only: desc,
                cached_only: false,
                active_only: false,
            };
            let doc = load(p, &r, Some(&Public { fixture: 5 }), generation()).unwrap();
            for j in 0..n {
                save(p, &doc, &format!("seg-{j}"), "[]").unwrap();
            }
        };
        let count = |kind: &str| {
            db.query_row("SELECT (SELECT count(*) FROM reading_sources WHERE source_kind=?1),count(*),count(*) FILTER(WHERE repo_id='1') FROM reading_translations WHERE source_kind=?1",[kind],|r|Ok((r.get::<_,usize>(0)?,r.get::<_,usize>(1)?,r.get::<_,usize>(2)?))).unwrap()
        };
        for i in 1..=docs {
            insert(i, false, parts);
        }
        for i in 1..=short {
            insert(500 + i, true, 1);
        }
        println!(
            "cache docs={docs} parts={parts} short={short} readme={:?} desc={:?}",
            count("readme"),
            count("description")
        );
        assert_eq!(count("readme"), (docs, docs * parts, parts));
        assert_eq!(count("description"), (short.min(128), short.min(128), 0));
        if docs == 64 {
            insert(200, false, 1);
            assert_eq!(count("readme"), (65, 2048, 31));
        } else {
            for i in 2..=129 {
                insert(i, false, 0);
            }
            assert_eq!(count("readme"), (128, 0, 0));
        }
    }
}
