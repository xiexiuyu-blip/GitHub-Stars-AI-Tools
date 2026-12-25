use super::*;
use rusqlite::Connection;
use std::net::TcpListener;
fn send(path: &Path, key: &str, body: Value) -> (u16, Value) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut client = TcpStream::connect(server.local_addr().unwrap()).unwrap();
    client
        .write_all(&authed(
            "POST",
            "/v1/capture",
            key,
            &[("Content-Type", "application/json")],
            &body.to_string(),
        ))
        .unwrap();
    let (stream, _) = server.accept().unwrap();
    handle_connection(stream, path);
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
