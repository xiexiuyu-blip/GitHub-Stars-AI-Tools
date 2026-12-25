//! Playwright 仅通过子进程标准输入输出访问本测试的迁移库。没有文件路径或网络参数。
use super::*;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn handle(path: &Path, cmd: &str, args: Value) -> Result<Value, String> {
    let input = || serde_json::from_value::<Draft>(args["request"].clone()).unwrap();
    let db = v2_ops::open_db(path)?;
    let value = match cmd {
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
                migrations::insert_test_account(&path);
                // 与浏览器合成登录态使用同一个 ID，按真实命令校验预览归属。
                v2_ops::open_db(&path)
                    .unwrap()
                    .execute("UPDATE github_accounts SET id='1' WHERE id='acct'", [])
                    .unwrap();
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
