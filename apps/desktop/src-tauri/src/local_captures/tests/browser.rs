//! Playwright 仅通过子进程标准输入输出访问本测试的迁移库。没有文件路径或网络参数。
use super::*;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn connect_fixture(path: &Path) {
    migrations::insert_test_account(path);
    // 与浏览器合成登录态使用同一个 ID，按真实命令校验预览归属。
    v2_ops::open_db(path)
        .unwrap()
        .execute("UPDATE github_accounts SET id='1' WHERE id='acct'", [])
        .unwrap();
}

fn handle(path: &Path, cmd: &str, args: Value) -> Result<Value, String> {
    let input = || serde_json::from_value::<Draft>(args["request"].clone()).unwrap();
    let db = v2_ops::open_db(path)?;
    let value = match cmd {
        "guest_pair" => {
            assert!(delivery::visible(&db)?.is_none());
            pair_for_acceptance(path, "demo/paint", true);
            connect_fixture(path);
            Value::Null
        }
        "star_local_repository" => {
            // 模拟已核实的远端回执；另有用 MockGitHub 贯通 bind 和导入的测试。
            assert_eq!(args["accountId"], "1");
            assert_eq!(args["repair"], false);
            assert_eq!(delivery::connected(&db)?.as_deref(), Some("1"));
            handle(path, "seed_b2", Value::Null)?;
            let tx = db.unchecked_transaction().unwrap();
            confirm_project(
                &tx,
                args["targetId"].as_str().unwrap(),
                "https://github.com/demo/paint",
                "1",
            )?;
            tx.commit().unwrap();
            json!({"status":"imported","githubStarred":true})
        }
        "seed_tags" => {
            handle(path, "seed_b2", Value::Null)?;
            db.execute_batch("BEGIN;
                UPDATE github_accounts SET updated_at='2026-12-01';
                INSERT INTO github_accounts(id,login,token_ref,updated_at) VALUES('2','second','fixture','2020-01-01');
                INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,description,topics_json,stars_count,starred_at)
                    VALUES('2:6','2','two','six','two/six','https://github.com/two/six','Remove Background','[]',1,'2026-12-01');
                INSERT INTO tags(id,account_id,name) VALUES ('x','1','X'),('y','1','Y'),('other','2','X'),('last','1','第九个标签含引号%_长名称用于检查完整悬停文本');
                INSERT INTO repo_tags(repo_id,tag_id) VALUES ('1:1','x'),('1:2','x'),('1:2','y'),('1:3','y'),('1:1','last'),('2:6','other'),('1:2','other');
                WITH RECURSIVE s(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM s WHERE n<6)
                 INSERT INTO tags(id,account_id,name) SELECT 'tag-'||n,'1','Z'||n FROM s;
                INSERT INTO repo_tags(repo_id,tag_id) SELECT '1:4',id FROM tags WHERE id GLOB 'tag-*';
                COMMIT;").unwrap();
            Value::Null
        }
        "disconnect_tags" | "other_tags" => {
            let tx = db.unchecked_transaction().unwrap();
            tx.execute(
                "UPDATE github_accounts SET connection_status='disconnected' WHERE id='1'",
                [],
            )
            .unwrap();
            if cmd == "other_tags" {
                tx.execute(
                    "UPDATE github_accounts SET updated_at='2026-12-02' WHERE id='2'",
                    [],
                )
                .unwrap();
            }
            tx.commit().unwrap();
            Value::Null
        }
        "seed_sort" => {
            db.execute_batch("BEGIN;
            WITH RECURSIVE s(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM s WHERE n<83)
            INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,description,topics_json,stars_count,starred_at,pushed_at)
              SELECT '1:'||n,'1','demo','sort-'||n,'demo/sort-'||n,'https://github.com/demo/sort-'||n,
                CASE WHEN n=1 THEN '抠图' ELSE 'Remove Background' END,'[]',
                CASE WHEN n=3 THEN 10000 ELSE n END, date('2025-01-01','+'||n||' days'),
                CASE WHEN n=4 THEN '2026-01-01' ELSE '2024-02-01' END FROM s;
            COMMIT;").unwrap();
            Value::Null
        }
        "seed_b2" => {
            for (n, name, line, status) in [
                (1, "paint", "Remove Background", "in_use"),
                (2, "crop", "rembg", "deprecated"),
                (3, "old", "Remove Background", "unread"),
                (4, "new", "抠图", "tried"),
                (5, "other", "whisper", "unread"),
            ] {
                let id = format!("1:{n}");
                db.execute("INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,description,topics_json,stars_count,starred_at,pushed_at,archived,license_spdx)
                  VALUES(?1,'1','demo',?2,'demo/'||?2,'https://github.com/demo/'||?2,?3,'[]',?4,'2026-12-19','2026-12-19',?4=3,CASE WHEN ?4=1 THEN 'MIT' END)",
                    rusqlite::params![id,name,line,n]).unwrap();
                db.execute("INSERT INTO repo_ai_documents(repo_id,summary_zh,one_liner_zh,model,prompt_version,source_hash,generated_at,card_schema_version,card_json)
                  VALUES(?1,?2,?2,'fixture','card-v3','hash','2026-12-19',2,'{\"form\":\"app\",\"review_status\":\"suggested\"}')",
                    rusqlite::params![id,line]).unwrap();
                db.execute("INSERT INTO annotations(repo_id,account_id,read_status,note_md) VALUES(?1,'1',?2,?3)",
                    rusqlite::params![id,status,if n==2{"试用哨兵，导出图片会变色"}else{""}]).unwrap();
            }
            Value::Null
        }
        "drop_all" => {
            db.execute("UPDATE annotations SET read_status='deprecated'", [])
                .unwrap();
            Value::Null
        }
        "get_library_detail" => json!(crate::library_view::get_library_detail(
            path,
            args["id"].as_str().unwrap()
        )?),
        "list_library_view" => json!(crate::library_view::list_library_view(
            path,
            &serde_json::from_value(args["filters"].clone()).unwrap()
        )?),
        "save_trial_record" => json!(crate::storage::AppStorage::for_test(path.to_owned())
            .save_trial_record(&serde_json::from_value(args["request"].clone()).unwrap())?),
        "get_solve_feedback" => json!(crate::storage::AppStorage::for_test(path.to_owned())
            .solve_feedback(
                &serde_json::from_value::<Vec<String>>(args["ids"].clone()).unwrap()
            )?),
        "search_command_palette" => json!(v2_ops::palette_search(
            path,
            args["query"].as_str().unwrap()
        )?),
        "solve_v2" => json!(crate::solve::solve_query(
            path,
            args["query"].as_str().unwrap()
        )?),
        "list_inbox" => json!(crate::inbox_view::list_inbox(
            path,
            args["status"].as_str(),
            args["limit"].as_i64(),
            args["offset"].as_i64()
        )?),
        "preview_capture" => json!(crate::inbox_view::preview_capture(
            path,
            args["text"].as_str().unwrap()
        )?),
        "get_local_capture_record" => json!(store::one(path, args["id"].as_str().unwrap())?),
        "get_capture_source" => json!(crate::capture_source::get_source(
            path,
            args["id"].as_str().unwrap()
        )?),
        "commit_capture_batch" => json!(v2_ops::commit_capture(
            path,
            args["text"].as_str().unwrap(),
            args["sourceContext"].as_str().unwrap()
        )?),
        "preview_local_capture" => json!(candidates::preview(&db, &input())?),
        "save_local_capture" => json!(store::save_with_state(path, &input())?),
        "save_capture_source" => {
            let request = serde_json::from_value(args["request"].clone()).unwrap();
            json!(
                crate::capture_source::save_source(path, request, "paste_batch")
                    .map_err(|e| e.to_string())?
            )
        }
        "list_local_captures" => json!(store::query(
            path,
            args["keyword"].as_str().unwrap(),
            args["archived"].as_bool().unwrap(),
            args["offset"].as_u64().unwrap().try_into().unwrap(),
            args["targetId"].as_str()
        )?),
        "archive_local_capture" => {
            store::archive(
                path,
                args["id"].as_str().unwrap(),
                args["archived"].as_bool().unwrap(),
            )?;
            Value::Null
        }
        "reject_first" => {
            db.execute_batch(
                "CREATE TRIGGER stop BEFORE INSERT ON local_receipts
                WHEN (SELECT title FROM local_captures WHERE id=NEW.source_id)='甲标题'
                BEGIN SELECT raise(ABORT,'stop'); END;",
            )
            .unwrap();
            Value::Null
        }
        "allow_first" => {
            db.execute_batch("DROP TRIGGER stop").unwrap();
            Value::Null
        }
        "seed_posts" => {
            for i in 0..23 {
                let mut d = draft(&i.to_string());
                d.title = format!("帖子{i}");
                d.source_url = format!("https://example.org/posts/{i}");
                if i == 22 {
                    d.body.push_str("-other");
                }
                if i != 21 {
                    d.selected.push(candidates::preview(&db, &d)?[0].id.clone());
                }
                store::save(path, &d)?;
            }
            Value::Null
        }
        "review_post" => {
            let mut q=db.prepare("SELECT normalized_url FROM inbox_items WHERE id NOT IN (SELECT source_id FROM capture_sources) ORDER BY normalized_url").unwrap();
            let targets = q
                .query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            db.query_row("SELECT (SELECT count(*) FROM inbox_items), (SELECT count(*) FROM capture_source_links),
                (SELECT count(*) FROM capture_source_receipts), (SELECT body FROM capture_sources),
                (SELECT original_url FROM inbox_items WHERE id IN (SELECT source_id FROM capture_sources))",[],|r|Ok(json!({
                "inbox":r.get::<_,i64>(0)?, "links":r.get::<_,i64>(1)?, "receipts":r.get::<_,i64>(2)?,
                "body":r.get::<_,Option<String>>(3)?.unwrap_or_default(),
                "original":r.get::<_,Option<String>>(4)?.filter(|s|!s.starts_with("capture-text:")).unwrap_or_default(),"targets":targets}))).unwrap()
        }
        "inbox_count" => json!(db
            .query_row("SELECT count(*) FROM inbox_items", [], |r| r
                .get::<_, i64>(0))
            .unwrap()),
        "counts" => {
            let counts = db
                .query_row(
                    "SELECT (SELECT count(*) FROM local_captures),
                (SELECT count(*) FROM capture_sources),(SELECT count(*) FROM ai_jobs),
                (SELECT count(*) FROM local_origins)",
                    [],
                    |r| Ok([r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
                )
                .unwrap();
            json!(counts)
        }
        "exclusion_check" => return crate::discover_nl_search::tests::exclusion_browser(args),
        "claim_groups" => crate::discover_nl_search::tests::claims::browser(),
        "claim_qualifiers" => crate::discover_nl_search::tests::claims::scope::browser(),
        "discovery_channels" => return crate::discover_channels::tests::browser(path, args),
        "list_discovery_marks" => json!(crate::discover::ownership::marks(
            &db,
            serde_json::from_value(args["items"].clone()).unwrap()
        )?),
        "reader_seed"
        | "set_library_reading"
        | "open_reading"
        | "read_segments"
        | "load_reading_image"
        | "cancel_reading"
        | "clear_reading_cache"
        | "star_reading_project" => return crate::reading::browser::run(path, cmd, args),
        _ => panic!("unexpected IPC"),
    };
    Ok(value)
}

#[test]
fn local_browser_session() {
    if std::env::var("FSL_LOCAL_BROWSER").as_deref() != Ok("stdio") {
        return;
    }
    let mut db: Option<Lab> = None;
    for line in io::stdin().lock().lines() {
        let (cmd, args): (String, Value) = serde_json::from_str(&line.unwrap()).unwrap();
        let result = if cmd == "start" {
            drop(db.take());
            let dir = lab();
            if !args["guest"].as_bool().unwrap() {
                let path = dir.0.join("test.db");
                connect_fixture(&path);
            }
            db = Some(dir);
            Ok(Value::Null)
        } else {
            handle(&db.as_ref().unwrap().0.join("test.db"), &cmd, args)
        };
        writeln!(
            io::stdout(),
            "FSL:{}",
            serde_json::to_string(&result).unwrap()
        )
        .unwrap();
    }
}
