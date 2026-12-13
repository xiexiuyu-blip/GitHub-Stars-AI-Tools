//! API-01、FIND-01.2。直接调用本机路由，不启动监听、不接触真实凭据。
use super::*;
struct Lab(PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        std::fs::remove_dir_all(self.0.parent().unwrap()).unwrap();
    }
}
fn sample() -> (Lab, String) {
    let (db, _) = opened_db("readonly-contract");
    let c = v2_ops::open_db(&db).unwrap();
    c.execute_batch(r#"
      INSERT INTO github_accounts(id,login,token_ref,updated_at) VALUES('b','second','fixture','2000-01-01');
      INSERT INTO repositories(id,account_id,owner,name,full_name,description,html_url,starred_at) VALUES
      ('acct:1','acct','fox','vector','fox/vector','公开词','https://github.com/fox/vector','2026-01-01'),
      ('acct:2','acct','fox','list','fox/list','公开词','https://github.com/fox/list','2026-01-02'),
      ('b:1','b','bob','private','bob/private','公开词另一账号','https://github.com/bob/private','2026-02-01');
      INSERT INTO annotations(repo_id,account_id,note_md,read_status) VALUES('acct:1','acct','仅笔记','in_use');
      INSERT INTO repo_ai_documents(repo_id,summary_zh,one_liner_zh,model,prompt_version,source_hash,generated_at)
      VALUES('acct:1','公开摘要','一句话','fixture','1','h','2026-01-01');
      INSERT INTO repo_readmes(repo_id,raw_markdown,content_hash,source_path,fetched_at) VALUES('acct:1','仅正文','h','README.md','2026-01-01');
      INSERT INTO inbox_items(id,account_id,original_url,normalized_url,title,item_type,user_note,repository_id)
      VALUES('post','acct','https://example.invalid/post','https://example.invalid/post','收集标题','webpage','收集备注','acct:1');
      INSERT INTO capture_sources(source_id,platform,body) VALUES('post','web','仅原文');
    "#).unwrap();
    let read = ensure_search_token(&db).unwrap();
    (Lab(db), read)
}
fn find(db: &Path, read: &str, q: &str) -> Value {
    let (code, body) = route(
        db,
        &authed("GET", &format!("/v1/search?q={q}"), read, &[], ""),
    );
    assert_eq!(code, 200);
    serde_json::from_str(&body).unwrap()
}
#[test]
fn readonly_totals_and_order_only_reflect_current_account_public_text() {
    let (lab, read) = sample();
    let db = &lab.0;
    let page = find(db, &read, "公开词");
    assert_eq!(page["totalCount"], 2);
    assert_eq!(page["items"][0]["id"], "acct:2");
    assert_eq!(page["items"][1]["id"], "acct:1");
    for term in [
        "仅笔记",
        "仅正文",
        "仅原文",
        "收集备注",
        "收集标题",
        "另一账号",
        "不存在",
    ] {
        assert_eq!(find(db, &read, term), json!({"items":[],"totalCount":0}));
        assert!(!page.to_string().contains(term));
    }
    let c = v2_ops::open_db(db).unwrap();
    c.execute_batch("UPDATE annotations SET note_md='公开词 公开词';UPDATE capture_sources SET body='公开词';UPDATE repo_readmes SET raw_markdown='公开词'").unwrap();
    assert_eq!(find(db, &read, "公开词"), page);
    c.execute_batch("UPDATE github_accounts SET connection_status='disconnected' WHERE id='acct'")
        .unwrap();
    assert_eq!(find(db, &read, "公开词")["totalCount"], 0);
}
#[test]
fn readonly_evidence_and_paths_are_filtered_before_counting() {
    let (lab, read) = sample();
    let db = &lab.0;
    assert_eq!(
        find(db, &read, "vector")["items"][0]["matchedFields"],
        json!(["fullName"])
    );
    assert_eq!(
        find(db, &read, "摘要")["items"][0]["matchedFields"],
        json!(["summaryZh"])
    );
    let c = v2_ops::open_db(db).unwrap();
    c.execute_batch(r#"UPDATE repositories SET description='file:///tmp/local-only',html_url='file:///tmp/local-only' WHERE id='acct:1';
        UPDATE repo_ai_documents SET one_liner_zh='~/local-only',summary_zh='C:\local-only\file'"#).unwrap();
    assert_eq!(find(db, &read, "local-only"), find(db, &read, "不存在"));
    let page = find(db, &read, "vector");
    assert_eq!(page["totalCount"], 1);
    assert!(!page.to_string().contains("local-only"));
}
