use super::*;
use serde_json::Value;
fn evidence(terms: &[Group], doc: &Value) -> Option<Proof> {
    let fields = ["full_name", "description", "topics", "one_liner_zh"]
        .iter()
        .map(|k| doc[k].to_string())
        .collect::<Vec<_>>()
        .join("\n");
    match_item(terms, &fold(&fields))
}
#[test]
fn lexicon_golden_01_through_50() {
    let data: Value =
        serde_json::from_str(include_str!("fixtures/search_lexicon_cases.json")).unwrap();
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 50);
    let mut failures = vec![];
    for (n, c) in cases.iter().enumerate() {
        let id = c["id"].as_str().unwrap();
        assert_eq!(id, format!("LEX-{:02}", n + 1));
        let terms = crate::library_view::keyword_terms(c["query"].as_str().unwrap());
        let groups = expand_query_groups(&terms).unwrap();
        if let Some(docs) = c["docs"].as_array() {
            let mut rows = docs
                .iter()
                .filter_map(|doc| evidence(&groups, doc).map(|p| (p.expanded, doc["id"].clone())))
                .collect::<Vec<_>>();
            rows.sort_by_key(|r| r.0);
            let ids = rows.into_iter().map(|r| r.1).collect::<Vec<_>>();
            assert_eq!(ids, c["expect_matched_ids"].as_array().unwrap().clone());
            assert!(ids.starts_with(c["expect_order_prefix"].as_array().unwrap()));
            assert!(c["expect_excluded_ids"]
                .as_array()
                .unwrap()
                .iter()
                .all(|id| !ids.contains(id)));
            eprintln!("{id} {ids:?}");
            continue;
        }
        let hit = evidence(&groups, &c["doc"]);
        let why = hit.as_ref().and_then(|p| p.reason.as_deref());
        let tier = hit
            .as_ref()
            .map(|p| if p.expanded > 0 { "expanded" } else { "exact" });
        let correct = Some(hit.is_some()) == c["expect_match"].as_bool()
            && tier == c["expect_tier"].as_str()
            && c["expect_explanation_prefix"]
                .as_str()
                .is_none_or(|prefix| why.is_some_and(|s| s.starts_with(prefix)))
            && c["expect_matched_any"].as_array().is_none_or(|any| {
                any.iter()
                    .any(|s| why.is_some_and(|w| w.ends_with(s.as_str().unwrap())))
            });
        eprintln!("{id} {terms:?} {hit:?} {correct}");
        if !correct {
            failures.push((id, terms, hit));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
#[test]
fn lexicon_index_and_limits() {
    let d: Dictionary = serde_json::from_str(DATA).unwrap();
    assert_eq!(
        (d.clusters.len(), d.strict_boundary_terms.len()),
        (192, 111)
    );
    let mut long = 0;
    for c in d.clusters {
        if c.en.len() + c.zh.len() > LIMIT + 1 {
            long += 1;
        }
        for s in c.zh.iter().chain(&c.en) {
            let normalized = fold(s);
            let words = synonym_list(&normalized).unwrap();
            assert!(!words.contains(&normalized.as_str()) && words.len() <= LIMIT);
            assert_eq!(words.iter().collect::<HashSet<_>>().len(), words.len());
            let cross = if s.is_ascii() { &c.zh[0] } else { &c.en[0] };
            assert!(words.contains(&fold(cross).as_str()), "{s} {cross}");
        }
    }
    assert_eq!(long, 7);
    assert!(synonym_list("语音转文字").unwrap().contains(&"whisper"));
    assert!(synonym_list("whisper").unwrap().contains(&"语音转文字"));
    assert!(synonym_list("代理").is_none());
    eprintln!("ai=54 dev=54 productivity=42 creation=42 strict=111 over_limit={long}");
}

use crate::{
    db::migrations,
    library_view::{list_library_view, LibraryFilters},
    solve::solve_query,
    test_scratch::Scratch,
    v2_ops::palette_search,
};
use rusqlite::{params, Connection};
fn lab() -> (Scratch, Connection) {
    let path = Scratch::database();
    migrations::migrate_database(&path).unwrap();
    migrations::insert_test_account(&path);
    let db = Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    (path, db)
}
fn insert(db: &Connection, id: &str, name: &str, desc: &str, topics: &str, line: &str, stars: i64) {
    let (owner, repo) = name.split_once('/').unwrap();
    db.execute("INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,description,topics_json,stars_count,starred_at)
 VALUES(?1,'acct',?2,?3,?4,'https://github.com/'||?4,?5,?6,?7,'2026-01-01')",
 params![id,owner,repo,name,desc,topics,stars]).unwrap();
    if !line.is_empty() {
        db.execute("INSERT INTO repo_ai_documents(repo_id,summary_zh,one_liner_zh,model,prompt_version,source_hash,generated_at)
    VALUES(?1,'',?2,'fixture','card-v3','hash','2026-01-01')",params![id,line]).unwrap();
    }
}
fn filters(q: &str) -> LibraryFilters {
    LibraryFilters {
        keyword: Some(q.into()),
        card_state: Some("all".into()),
        sort: Some("relevance".into()),
        ..Default::default()
    }
}
#[test]
fn lexicon_golden_real_three_entries() {
    let (path, c) = lab();
    let data: Value =
        serde_json::from_str(include_str!("fixtures/search_lexicon_cases.json")).unwrap();
    let mut failed = vec![];
    for case in data["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        if id == "LEX-25" {
            continue;
        } // 单独用四行、分页和筛选测试。
        let doc = &case["doc"];
        c.execute_batch("DELETE FROM repo_ai_documents;DELETE FROM repositories")
            .unwrap();
        insert(
            &c,
            id,
            doc["full_name"].as_str().unwrap(),
            doc["description"].as_str().unwrap(),
            &doc["topics"].to_string(),
            doc["one_liner_zh"].as_str().unwrap(),
            1,
        );
        let q = case["query"].as_str().unwrap();
        let page = list_library_view(&path, &filters(q)).unwrap();
        let quick = palette_search(&path, q).unwrap();
        let solve = solve_query(&path, q).unwrap();
        let expected = usize::from(case["expect_match"].as_bool().unwrap());
        let counts = [page.items.len(), quick.len(), solve.hits.len()];
        let reasons = [
            page.items
                .first()
                .and_then(|r| r.match_reasons.first())
                .cloned(),
            solve.hits.first().and_then(|r| r.match_reason.clone()),
            quick.first().map(|r| r.subtitle.clone()),
        ];
        let explained = case["expect_explanation_prefix"]
            .as_str()
            .is_none_or(|prefix| {
                reasons
                    .iter()
                    .all(|s| s.as_deref().is_some_and(|v| v.starts_with(prefix)))
            });
        eprintln!("real {id} {q} {counts:?} {reasons:?}");
        if counts != [expected; 3] || !explained {
            failed.push((id, q, counts, reasons));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
#[test]
fn lexicon_pages_counts_selection_scope_and_palette_limit() {
    let (path, c) = lab();
    insert(&c, "a", "local/tool", "", "[]", "桌面抠图 字幕", 1);
    insert(
        &c,
        "b",
        "ext/bg",
        "Remove Background with captions",
        "[]",
        "",
        10,
    );
    insert(&c, "c", "ext/engine", "", "[\"rembg\"]", "", 20);
    insert(&c, "d", "ext/build", "coverage", "[]", "", 40);
    let mut f = filters("抠图");
    f.limit = Some(2);
    f.selected_id = Some("b".into());
    let first = list_library_view(&path, &f).unwrap();
    assert_eq!(
        (
            first.total_count,
            first.counts.total,
            first.counts.card_state.pending,
            first.counts.reading.unseen
        ),
        (3, 4, 2, 3)
    );
    assert_eq!(first.items[0].id, "a");
    assert_eq!(first.items[1].id, "c");
    assert_eq!(first.retained_id.as_deref(), Some("b"));
    f.offset = Some(2);
    let next = list_library_view(&path, &f).unwrap();
    assert_eq!(next.items.len(), 1);
    assert_eq!(next.items[0].id, "b");
    assert_eq!(next.items[0].match_reasons, ["匹配英文：remove background"]);
    f.offset = None;
    f.sort = Some("stars".into());
    assert_eq!(list_library_view(&path, &f).unwrap().items[0].id, "c");
    f.card_state = Some("pending".into());
    let pending = list_library_view(&path, &f).unwrap();
    assert_eq!(
        (pending.total_count, pending.counts.card_state.done),
        (2, 1)
    );
    for (q, n) in [
        ("抠图 字幕", 2),
        ("rembg", 3),
        ("remove background", 3),
        ("ui", 0),
        ("cover", 0),
    ] {
        assert_eq!(
            list_library_view(&path, &filters(q)).unwrap().total_count,
            n,
            "library {q}"
        );
        assert_eq!(
            solve_query(&path, q).unwrap().hits.len(),
            n as usize,
            "solve {q}"
        );
        assert_eq!(
            palette_search(&path, q).unwrap().len(),
            n as usize,
            "palette {q}"
        );
    }
    for n in 0..33 {
        insert(
            &c,
            &format!("repo{n}"),
            &format!("fixture/doc-{n}"),
            "rembg remove background",
            "[]",
            "",
            100 + n,
        );
    }
    let quick = palette_search(&path, "抠图").unwrap();
    assert_eq!(quick.len(), 12);
    assert_eq!(quick[0].id, "a");
    assert_eq!(quick[1].id, "repo32");
    let mut ids = HashSet::new();
    f = filters("抠图");
    f.limit = Some(7);
    for offset in (0..36).step_by(7) {
        f.offset = Some(offset);
        for item in list_library_view(&path, &f).unwrap().items {
            assert!(ids.insert(item.id));
        }
    }
    assert_eq!(ids.len(), 36);
    c.execute_batch("INSERT INTO github_accounts(id,login,token_ref,updated_at) VALUES('second','new','test','2099-01-01')").unwrap();
    let empty = list_library_view(&path, &filters("抠图")).unwrap();
    assert_eq!((empty.counts.total, empty.total_count), (0, 0));
    assert!(solve_query(&path, "抠图").unwrap().hits.is_empty());
    assert!(palette_search(&path, "抠图").unwrap().is_empty());
}
#[test]
fn lexicon_trial_is_local_and_not_an_auto_pick_when_dropped() {
    let (path, c) = lab();
    for (i, state) in ["deprecated", "in_use", "tried", "unread", "unread"]
        .iter()
        .enumerate()
    {
        let id = i.to_string();
        insert(
            &c,
            &id,
            &format!("fixture/{i}"),
            "字幕",
            "[]",
            "",
            100 - i as i64,
        );
        c.execute("INSERT INTO annotations(account_id,repo_id,read_status,note_md) VALUES('acct',?1,?2,'PRIVATE_NOTE')",params![id,state]).unwrap();
    }
    c.execute("UPDATE repositories SET archived=1 WHERE id='2'", [])
        .unwrap();
    let found = solve_query(&path, "字幕").unwrap();
    assert_eq!(found.preselected, ["1", "3", "4"]);
    assert_eq!(found.hits[0].trial_note.as_deref(), Some("PRIVATE_NOTE"));
    c.execute("UPDATE annotations SET read_status='deprecated'", [])
        .unwrap();
    assert!(solve_query(&path, "字幕").unwrap().preselected.is_empty());
}

#[test]
fn b2_acceptance_lex25_original_four_docs_three_entries() {
    let (path, c) = lab();
    let data: Value =
        serde_json::from_str(include_str!("fixtures/search_lexicon_cases.json")).unwrap();
    let row = &data["cases"][24];
    assert_eq!(row["id"], "LEX-25");
    for doc in row["docs"].as_array().unwrap() {
        insert(
            &c,
            doc["id"].as_str().unwrap(),
            doc["full_name"].as_str().unwrap(),
            doc["description"].as_str().unwrap(),
            &doc["topics"].to_string(),
            doc["one_liner_zh"].as_str().unwrap(),
            1,
        );
    }
    let q = row["query"].as_str().unwrap();
    let mut f = filters(q);
    f.limit = Some(2);
    let first = list_library_view(&path, &f).unwrap();
    assert_eq!((first.total_count, first.items.len()), (3, 2));
    f.offset = Some(2);
    f.selected_id = Some(first.items[0].id.clone());
    let last = list_library_view(&path, &f).unwrap();
    assert_eq!(last.items.len(), 1);
    assert_eq!(last.retained_id.as_deref(), Some("A"));
    let results: [Vec<String>; 3] = [
        first
            .items
            .into_iter()
            .chain(last.items)
            .map(|v| v.id)
            .collect(),
        palette_search(&path, q)
            .unwrap()
            .into_iter()
            .map(|v| v.id)
            .collect(),
        solve_query(&path, q)
            .unwrap()
            .hits
            .into_iter()
            .map(|v| v.id)
            .collect(),
    ];
    eprintln!("LEX-25 library/palette/solve {results:?}");
    for mut ids in results {
        assert_eq!(ids[0], "A");
        ids.sort();
        assert_eq!(ids, ["A", "B", "C"]);
    }
}

#[test]
fn b2_literal_combinations_keep_the_other_conditions() {
    let (path, c) = lab();
    for (id, name, desc) in [
        ("1", "paint", "Remove Background"),
        ("2", "crop", "rembg"),
        ("3", "old", "Remove Background"),
        ("4", "new", "抠图"),
        ("5", "other", "whisper"),
    ] {
        insert(&c, id, &format!("demo/{name}"), desc, "[]", desc, 1);
    }
    let mut bad = vec![];
    for (q, expected) in [
        ("抠图", "1234"),
        ("rembg", "1234"),
        ("remove background", "1234"),
        ("抠图 rembg", "1234"),
        ("rembg 抠图", "1234"),
        ("抠图 remove background", "1234"),
        ("rembg remove background", "1234"),
        ("抠图 抠图", "1234"),
        ("抠图 whisper", ""),
        ("抠图 paint", "1"),
        ("抠图 unknownxyz", ""),
        ("语音转文字 other", "5"),
        ("抠图 不存在的工具", ""),
        ("语音转文字 whisper", "5"),
        ("whisper", "5"),
        ("字幕 抠图", ""),
        ("paint 抠图", "1"),
        ("抠图 抠图 rembg remove background paint", "1"),
        ("paint rembg whisper", ""),
    ] {
        let s = solve_query(&path, q).unwrap();
        let mut ids = [
            list_library_view(&path, &filters(q))
                .unwrap()
                .items
                .into_iter()
                .map(|i| i.id)
                .collect::<Vec<_>>(),
            palette_search(&path, q)
                .unwrap()
                .into_iter()
                .map(|i| i.id)
                .collect(),
            s.hits.iter().map(|i| i.id.clone()).collect(),
        ];
        for entry in &mut ids {
            entry.sort()
        }
        if ids.iter().any(|items| items.concat() != expected)
            || s.hits
                .iter()
                .any(|h| !h.full_match || h.why.is_empty() || !h.missing.is_empty())
            || s.preselected.len() != expected.len().min(3)
        {
            bad.push((q, ids, s.preselected));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
    let single = solve_query(&path, "抠图").unwrap();
    let both = solve_query(&path, "抠图 rembg").unwrap();
    assert_eq!(single.intents, both.intents);
    for (a, b) in single.hits.iter().zip(&both.hits) {
        assert_eq!((&a.id, a.score), (&b.id, b.score));
    }
    let natural = solve_query(&path, "我想抠图，还要给视频加字幕").unwrap();
    assert!(!natural.hits.is_empty() && natural.hits.iter().all(|h| !h.full_match));
    assert!(natural.preselected.is_empty());
}
