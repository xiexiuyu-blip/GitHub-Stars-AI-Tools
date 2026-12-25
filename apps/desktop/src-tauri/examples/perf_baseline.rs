#![allow(dead_code, unused_imports)]
#[cfg(test)]
include!("../src/lib.rs");
#[cfg(not(test))]
fn main() {}
#[cfg(test)]
#[test]
fn perf_baseline() {
    use library_view::{get_today_view, list_library_view, LibraryFilters};
    use rusqlite::{params, Connection};
    use std::time::Instant;
    let root = std::path::PathBuf::from(std::env::var_os("FSL_PERF_TMP").unwrap());
    let n: i64 = std::env::var("FSL_SCALE").unwrap().parse().unwrap();
    let ix: i64 = std::env::var("FSL_ROUND").unwrap().parse().unwrap();
    let path = root.join(format!("sample-{n}-{ix}.sqlite"));
    assert!(!path.exists());
    db::migrations::migrate_database(&path).unwrap();
    let now = "2026-12-19T00:00:00Z";
    {
        let mut conn = Connection::open(&path).unwrap();
        let t = conn.transaction().unwrap();
        t.execute(
            "INSERT INTO github_accounts(id,login,token_ref) VALUES ('a','fixture','test')",
            [],
        )
        .unwrap();
        let long = "搜索工具说明 README ".repeat(2500);
        for i in 0..n {
            let x = if i == 4 { 3 } else { i };
            let name = format!("tool-{x}");
            let owner = format!("org{}", i % 17);
            let full = format!("{owner}/{name}");
            t.execute("INSERT INTO repositories(id,account_id,owner,name,full_name,description,language,topics_json,html_url,stars_count,forks_count,starred_at,pushed_at,sync_status,updated_at)
     VALUES (?1,'a',?2,?3,?4,'中文 English','Rust','[]',?5,?6,1,?7,?7,'active',?7)",params![i.to_string(),owner,name,full,format!("https://example.invalid/{i}"),n-i,now]).unwrap();
            if i % 4 != 0 {
                t.execute("INSERT INTO repo_ai_documents(repo_id,summary_zh,keywords_json,suggested_tags_json,model,prompt_version,source_hash,generated_at,one_liner_zh,card_json)
      VALUES (?1,'中文工具 English','[]','[]','test','v1','h',?2,'中文工具','{}')", params![i.to_string(),now]).unwrap();
            }
            if i % 25 == 0 {
                t.execute("INSERT INTO repo_readmes(repo_id,raw_markdown,content_hash,source_path,fetched_at) VALUES (?1,?2,'test','README.md',?3)",params![i.to_string(),long,now]).unwrap();
            }
        }
        t.commit().unwrap();
    }
    let mut data = Vec::new();
    let mut save = |kind: &str, round: i64, start: Instant, rows: usize| {
        if round >= 0 {
            data.push(serde_json::json!({"kind":kind,"round":round,"rows":rows,"ms":start.elapsed().as_secs_f64()*1000.0}));
        }
    };
    let start = Instant::now();
    let today = get_today_view(&path, now).unwrap();
    assert_eq!(today.counts.total, n);
    save("cold", ix, start, today.week_new.len() + today.picks.len());
    if ix == 4 {
        let conn = Connection::open(&path).unwrap();
        for j in -1..30 {
            let q = LibraryFilters {
                keyword: Some(format!("tool-{}", (n - 1).max(0))),
                card_state: Some("all".into()),
                limit: Some(80),
                ..Default::default()
            };
            let start = Instant::now();
            let rows = list_library_view(&path, &q).unwrap();
            assert_eq!(rows.total_count, if n > 0 { 1 } else { 0 });
            save("search", j, start, rows.items.len());
            if n > 80 {
                let start = Instant::now();
                let rows = list_library_view(
                    &path,
                    &LibraryFilters {
                        card_state: Some("all".into()),
                        limit: Some(80),
                        offset: Some(80),
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(rows.items.len() as i64, 80.min(n - 80));
                save("next", j, start, rows.items.len());
            }
            if n > 0 {
                conn.execute(
                    "UPDATE repositories SET description=?1 WHERE id='0'",
                    [format!("fixture {j}")],
                )
                .unwrap();
            }
            let start = Instant::now();
            let rows = list_library_view(
                &path,
                &LibraryFilters {
                    card_state: Some("all".into()),
                    limit: Some(80),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(rows.total_count, n);
            save("refresh", j, start, rows.items.len());
        }
    }
    println!("PERF {}", serde_json::to_string(&data).unwrap());
}

// 每个独立进程使用完全相同的 10,000 个项目，每个入口都量第一次查询和重复查询。
#[cfg(test)]
#[test]
fn perf_lookup() {
    use library_view::{list_library_view, LibraryFilters};
    use rusqlite::Connection;
    let root = std::path::PathBuf::from(std::env::var_os("FSL_PERF_TMP").unwrap());
    let path = root.join("lookup.sqlite");
    assert!(!path.exists());
    db::migrations::migrate_database(&path).unwrap();
    let c = Connection::open(&path).unwrap();
    c.execute_batch("BEGIN;
      INSERT INTO github_accounts(id,login,token_ref) VALUES ('42','fixture','none');
      WITH RECURSIVE series(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM series WHERE i<10000)
      INSERT INTO repositories(id,account_id,owner,name,full_name,description,topics_json,html_url,stars_count,starred_at,sync_status)
      SELECT '42:'||i,'42','sample','tool-'||i,'sample/tool-'||i,
        CASE i%1000 WHEN 0 THEN 'Remove Background offline' WHEN 1 THEN 'rembg' WHEN 2 THEN '抠图 offline'
        WHEN 3 THEN 'whisper' ELSE 'developer tools' END, '[]', 'https://example.invalid/'||i, i,'2026-12-19T00:00:00Z','active' FROM series;
      COMMIT;").unwrap();
    drop(c);
    for q in ["抠图", "语音转文字", "tool-9999"] {
        for entry in ["library", "palette", "solve"] {
            for round in 0..=3 {
                let now = std::time::Instant::now();
                let hits = match entry {
                    "library" => {
                        list_library_view(
                            &path,
                            &LibraryFilters {
                                keyword: Some(q.into()),
                                card_state: Some("all".into()),
                                sort: Some("relevance".into()),
                                limit: Some(80),
                                ..Default::default()
                            },
                        )
                        .unwrap()
                        .total_count as usize
                    }
                    "palette" => v2_ops::palette_search(&path, q).unwrap().len(),
                    _ => solve::solve_query(&path, q).unwrap().hits.len(),
                };
                println!(
                    "LOOKUP {}",
                    serde_json::json!({"entry":entry,"query":q,"round":round,"hits":hits,"ms":now.elapsed().as_secs_f64()*1000.})
                );
            }
        }
    }
}

#[cfg(test)]
#[test]
fn perf_tags() {
    use library_view::{list_library_view, LibraryFilters};
    let Some(tmp) = std::env::var_os("FSL_PERF_TMP") else {
        return;
    };
    let path = std::path::PathBuf::from(tmp).join("tags.sqlite");
    assert!(!path.exists());
    db::migrations::migrate_database(&path).unwrap();
    rusqlite::Connection::open(&path).unwrap().execute_batch("BEGIN;
        INSERT INTO github_accounts(id,login,token_ref,connection_status) VALUES('42','fixture','none','connected');
        WITH RECURSIVE series(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM series WHERE i<10000)
        INSERT INTO repositories(id,account_id,owner,name,full_name,description,topics_json,html_url,stars_count,starred_at,sync_status)
          SELECT '42:'||i,'42','sample','tool-'||i,'sample/tool-'||i,
          CASE WHEN i%5=0 THEN 'Remove Background' ELSE 'other' END,'[]','https://example.invalid/'||i,i,'2026-12-20','active' FROM series;
        INSERT INTO tags(id,account_id,name) VALUES ('x','42','合成样本');
        INSERT INTO repo_tags(repo_id,tag_id) SELECT id,'x' FROM repositories WHERE stars_count%2=0;
        COMMIT;").unwrap();
    for (name, tag, keyword, offset) in [
        ("all", None, None, 0),
        ("tag", Some("x"), None, 0),
        ("tag-query", Some("x"), Some("抠图"), 0),
        ("tag-page2", Some("x"), Some("抠图"), 80),
    ] {
        let filters:LibraryFilters=serde_json::from_value(serde_json::json!({"cardState":"all","sort":"relevance","keyword":keyword,"tag":tag,"limit":80,"offset":offset})).unwrap();
        for round in 0..=3 {
            let now = std::time::Instant::now();
            let page = list_library_view(&path, &filters).unwrap();
            let ms = now.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(page.items.len(), 80);
            assert_eq!(page.counts.total, 10000);
            println!(
                "LOOKUP {}",
                serde_json::json!({"entry":"tags","query":name,"round":round,"hits":page.total_count,"ms":ms})
            );
        }
    }
}
