use super::*;
use rusqlite::Connection;
use std::net::TcpListener;
fn send(path: &Path, key: &str, body: Value) -> (u16, Value) {
    send_during(path, key, body, || {})
}
fn send_during(path: &Path, key: &str, body: Value, change: impl FnOnce()) -> (u16, Value) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = TcpStream::connect(server.local_addr().unwrap()).unwrap();
    let request = authed(
        "POST",
        "/v1/capture",
        key,
        &[("Content-Type", "application/json")],
        &body.to_string(),
    );
    let (stream, _) = server.accept().unwrap();
    let split = request.len() - 1;
    client.write_all(&request[..split]).unwrap();
    std::thread::scope(|s| {
        s.spawn(move || handle_connection(stream, path));
        change();
        client.write_all(&request[split..]).unwrap();
    });
    let mut response = String::new();
    client.read_to_string(&mut response).unwrap();
    let (headers, text) = response.split_once("\r\n\r\n").unwrap();
    (
        headers.split_whitespace().nth(1).unwrap().parse().unwrap(),
        serde_json::from_str(text).unwrap(),
    )
}
fn count(c: &Connection, table: &str) -> i64 {
    c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}
#[test]
fn disconnected_legacy_and_v1_keep_the_post_and_both_skill_directories() {
    for setup in ["DELETE FROM github_accounts","UPDATE github_accounts SET connection_status='disconnected'",
    "INSERT INTO github_accounts(id,login,token_ref,updated_at,connection_status) VALUES('old','old','none','2099','disconnected')",
    "INSERT INTO github_accounts(id,login,token_ref,updated_at) SELECT 'other','other','none',updated_at FROM github_accounts"]{
        let (path,_,key)=capture_db("owner");
        let db=v2_ops::open_db(&path).unwrap();
        db.execute_batch(setup).unwrap();
        let mut req=json!({"text":"原帖 https://github.com/org/app/tree/main/skills/ABC https://github.com/org/app/blob/main/skills/XYZ/SKILL.md","sourceContext":"私人推荐","sourcePlatform":"feishu"});
        assert_ne!(send(&path,"invalid",req.clone()).0,200);
        assert_eq!(count(&db,"local_captures")+count(&db,"inbox_items"),0);
        let (status,r)=send(&path,&key,req.clone());
        assert_eq!(status,200);
        assert_eq!(r["created"],2);
        req["schemaVersion"]=json!(1);
        assert_eq!(send(&path,&key,req.clone()).1["duplicateBatch"],true);
        assert_eq!(count(&db,"inbox_items")+count(&db,"capture_batches"),0);
        assert_eq!(count(&db,"local_origins"),2);
        assert_eq!(count(&db,"local_captures"),1);
        assert_eq!(db.query_row("SELECT body FROM local_captures WHERE note='私人推荐'",[],|r|r.get::<_,String>(0)).unwrap(),req["text"]);
    }
}
#[test]
fn disconnected_v2_replay_after_switch_never_moves_or_exposes_contents() {
    let (path, _, key) = capture_db("replay");
    let db = v2_ops::open_db(&path).unwrap();
    db.execute_batch("UPDATE github_accounts SET connection_status='disconnected'")
        .unwrap();
    let mut req = json!({"schemaVersion":2,"requestId":"post-1","text":"原帖哨兵","title":"文章标题","urls":["https://github.com/org/tool"],"sourceUrl":"https://example.org/post?a=1","sourceContext":"推荐哨兵"});
    let (status, first) = send(&path, &key, req.clone());
    assert_eq!(status, 200);
    assert_eq!(first["created"], true);
    assert_eq!(count(&db, "local_captures"), 1);
    assert_eq!(count(&db, "local_origins"), 1);
    assert!(db.query_row("SELECT title='文章标题' AND source_url='https://example.org/post?a=1' AND body='原帖哨兵' AND note='推荐哨兵' FROM local_captures",[],|r|r.get::<_,bool>(0)).unwrap());
    db.execute_batch("UPDATE github_accounts SET connection_status='connected'")
        .unwrap();
    let (_, again) = send(&path, &key, req.clone());
    assert_eq!(again["sourceId"], first["sourceId"]);
    assert_eq!(again["duplicateSubmission"], true);
    assert!(!again.to_string().contains("哨兵"));
    assert_eq!(count(&db, "inbox_items"), 0);
    req["text"] = json!("冲突");
    assert_eq!(send(&path, &key, req.clone()).0, 409);
    req["requestId"] = json!("post-2");
    let (_, saved) = send(&path, &key, req.clone());
    assert_eq!(saved["created"], true);
    db.execute_batch(
        "INSERT INTO github_accounts(id,login,token_ref,updated_at) VALUES('b','b','none','2099')",
    )
    .unwrap();
    assert_eq!(send(&path, &key, req).1["duplicateSubmission"], true);
    assert_eq!(count(&db, "capture_sources"), 1);
    assert_eq!(count(&db, "local_captures"), 1);
}

#[test]
fn b2_loopback_disconnect_or_switch_while_request_is_in_flight() {
    for version in [1, 2] {
        let (path, _, key) = capture_db("owner-change");
        let c = v2_ops::open_db(&path).unwrap();
        let read = ensure_search_token(&path).unwrap();
        let mut body = json!({"text":"原帖哨兵 https://github.com/org/fresh","schemaVersion":version,"requestId":"switch-1"});
        assert_eq!(send(&path, &read, body.clone()).0, 403);
        assert_eq!(count(&c, "inbox_items") + count(&c, "local_captures"), 0);
        assert_eq!(
            send_during(&path, &key, body.clone(), || {
                c.execute(
                    "UPDATE github_accounts SET connection_status='disconnected'",
                    [],
                )
                .unwrap();
            })
            .0,
            200
        );
        assert_eq!(count(&c, "local_captures"), 1);
        assert_eq!(count(&c, "inbox_items"), 0);
        body["text"] = json!("推荐 https://github.com/org/other");
        body["requestId"] = json!("switch-2");
        assert_eq!(send_during(&path,&key,body,||{
            c.execute("INSERT INTO github_accounts(id,login,token_ref,updated_at) VALUES('b','b','none','2099')",[]).unwrap();
        }).0,200);
        assert_eq!(count(&c, "inbox_items"), 1);
        assert_eq!(
            c.query_row("SELECT account_id FROM inbox_items", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "b"
        );
        assert_eq!(count(&c, "local_captures"), 1);
        assert_eq!(count(&c, "ai_jobs"), 0);
        let (status, json) = route(
            &path,
            &authed("GET", "/v1/search?q=原帖哨兵", &read, &[], ""),
        );
        assert_eq!(status, 200);
        assert_eq!(
            serde_json::from_str::<Value>(&json).unwrap(),
            json!({"totalCount":0,"items":[]})
        );
    }
}
#[test]
fn b2_legacy_connected_keeps_the_original_skill_paths_with_repo_level_counts() {
    let (path, _, key) = capture_db("legacy-paths");
    let urls = [
        "https://github.com/org/repo/blob/main/skills/a/SKILL.md",
        "https://github.com/org/repo/tree/main/skills/b",
    ];
    let (status, result) = send(
        &path,
        &key,
        json!({"text":"推荐两个不同的技能","urls":urls}),
    );
    assert_eq!(status, 200);
    assert_eq!(result["created"], 1);
    let c = v2_ops::open_db(&path).unwrap();
    let id: String = c
        .query_row("SELECT id FROM inbox_items", [], |r| r.get(0))
        .unwrap();
    let source = crate::capture_source::get_source(&path, &id).unwrap();
    assert_eq!(source.body, "推荐两个不同的技能");
    let view = serde_json::to_value(source).unwrap();
    assert_eq!(view["candidates"].as_array().unwrap().len(), 2);
    for url in urls {
        assert!(view.to_string().contains(url));
    }
}

#[test]
fn b2_archive_repost_new_request_is_visible_and_atomic() {
    for setup in [
        "UPDATE github_accounts SET connection_status='disconnected'",
        "DELETE FROM github_accounts",
    ] {
        let (path, _, key) = capture_db("archived");
        let db = v2_ops::open_db(&path).unwrap();
        db.execute_batch(setup).unwrap();
        let link = "https://example.org/review-post?s=20";
        let payload = |name: &str| json!({"schemaVersion":2,"requestId":format!("review-{name}"),"text":format!("正文{name}"),"title":name,"urls":[format!("https://github.com/sample/project/tree/main/skills/{name}")],"sourceUrl":link,"sourceContext":format!("笔记{name}")});
        let a = payload("A");
        let mut b = payload("B");
        b.as_object_mut().unwrap().remove("requestId");
        b["idempotencyKey"] = json!("review-B");
        assert_eq!(
            send(&path, &ensure_search_token(&path).unwrap(), a.clone()).0,
            403
        );
        let deliver = |req: &Value| {
            let (status, r) = send(&path, &key, req.clone());
            assert_eq!(status, 200, "{r}");
            r
        };
        let first = deliver(&a);
        assert_eq!(first["created"], true);
        assert_eq!(
            db.execute(
                "UPDATE local_captures SET archived=1,revision=revision+1 WHERE archived=0",
                []
            )
            .unwrap(),
            1
        );
        let replay = |req: &Value, original: &Value| {
            let r = deliver(req);
            assert_eq!(r["duplicateSubmission"], true);
            assert_eq!(r["sourceId"], original["sourceId"]);
            let mut changed = req.clone();
            changed["text"] = json!("冲突");
            assert_eq!(send(&path, &key, changed).0, 409);
        };
        replay(&a, &first);
        let counts = |c: &Connection| {
            [
                "local_captures",
                "local_targets",
                "local_origins",
                "local_receipts",
                "inbox_items",
                "capture_sources",
            ]
            .map(|t| count(c, t))
        };
        db.execute_batch("CREATE TRIGGER fail_receipt BEFORE INSERT ON local_receipts BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
        assert!(send(&path, &key, b.clone()).0 >= 400);
        assert_eq!(counts(&db), [1, 1, 1, 1, 0, 0]);
        db.execute_batch("DROP TRIGGER fail_receipt").unwrap();
        let second = deliver(&b);
        replay(&b, &second);
        replay(&a, &first);
        println!(
            "archive-repost created={} duplicate={} sameId={} counts={:?}",
            second["created"],
            second["duplicateSubmission"],
            first["sourceId"] == second["sourceId"],
            counts(&db)
        );
        assert_eq!(second["created"], true);
        assert_eq!(second["duplicateSubmission"], false);
        assert_ne!(first["sourceId"], second["sourceId"]);
        db.execute_batch("INSERT INTO github_accounts(id,login,token_ref,updated_at) VALUES('next','next','none','2099')").unwrap();
        replay(&a, &first);
        replay(&b, &second);
        drop(db);
        let db = v2_ops::open_db(&path).unwrap();
        assert_eq!(counts(&db), [2, 2, 2, 2, 0, 0]);
        for (name, archived, receipt) in [("A", true, first), ("B", false, second)] {
            let id = receipt["sourceId"].as_str().unwrap();
            assert!(db.query_row("SELECT s.title=?2 AND s.body='正文'||?2 AND s.note='笔记'||?2 AND s.archived=?3 AND s.source_url=?4 AND t.url='https://github.com/sample/project/tree/main/skills/'||?2 AND s.revision=1+?3
                FROM local_captures s JOIN local_receipts r ON r.source_id=s.id JOIN local_origins o ON o.source_id=s.id JOIN local_targets t ON t.id=o.target_id WHERE s.id=?1",
                rusqlite::params![id,name,archived,link],|r|r.get::<_,bool>(0)).unwrap());
        }
    }
}
