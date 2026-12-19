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
