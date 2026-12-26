//! API-01、FIND-01.2。直接调用本机路由，不启动监听、不接触真实凭据。
use super::*;
struct Lab(Scratch);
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
      INSERT INTO tags(id,account_id,name) VALUES('trial','acct','仅私人标签');
      INSERT INTO repo_tags(repo_id,tag_id) VALUES('acct:1','trial');
      INSERT INTO local_captures VALUES('local','仅本机标题','仅本机原帖','','','其他','仅本机推荐',0,1);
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
        "仅私人标签",
        "仅本机标题",
        "仅本机原帖",
        "仅本机推荐",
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
    for n in 3..26 {
        c.execute("INSERT INTO repositories(id,account_id,owner,name,full_name,description,html_url,starred_at)
        VALUES('acct:'||?1,'acct','org','test'||?1,'org/test'||?1,'截断词','https://github.com/org/test'||?1,'2026-02-01')",[n]).unwrap();
    }
    let first = find(db, &read, "截断词");
    assert_eq!(first["items"].as_array().unwrap().len(), 20);
    assert_eq!(first["totalCount"], 23);
    c.execute_batch("UPDATE tags SET name='公开词'; UPDATE local_captures SET note='截断词',body='公开词';UPDATE annotations SET note_md='公开词 公开词';UPDATE capture_sources SET body='公开词';UPDATE repo_readmes SET raw_markdown='公开词'").unwrap();
    assert_eq!(find(db, &read, "截断词"), first);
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

#[test]
fn readonly_rotation_and_capture_permissions_are_independent() {
    let (lab, old) = sample();
    let db = &lab.0;
    let c = v2_ops::open_db(db).unwrap();
    let baseline = || {
        c.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))
            .unwrap()
    };
    let before = baseline();
    let capture = ensure_capture_token(db).unwrap();
    let read = rotate_search_token(db).unwrap();
    let usage = |t: &str| {
        route(
            db,
            &authed(
                "POST",
                "/v1/usage",
                t,
                &[("Content-Type", "application/json")],
                r#"{"entityId":"acct:1","verdict":"useful","note":"样本"}"#,
            ),
        )
        .0
    };
    let search = |t: &str| route(db, &authed("GET", "/v1/search?q=vector", t, &[], "")).0;
    let save = |t: &str| post_capture(db, t, r#"{"text":"https://github.com/fox/new"}"#).0;
    for (key, expected) in [
        (&old, [401, 401, 401]),
        (&read, [200, 403, 403]),
        (&capture, [403, 200, 403]),
    ] {
        assert_eq!(search(key), expected[0]);
        if expected[1] != 200 {
            assert_eq!(save(key), expected[1]);
        }
        assert_eq!(usage(key), expected[2]);
    }
    assert_eq!(before, baseline());
    assert_eq!(save(&capture), 200);
    rotate_capture_token(db).unwrap();
    assert_eq!(save(&capture), 401);
    assert_eq!(search(&read), 200);
}

#[test]
fn readonly_errors_do_not_include_local_details_and_never_create_a_database() {
    let lab = Lab(temp_db("no-library"));
    let read = enable_for_test(&lab.0);
    let (status, body) = route(
        &lab.0,
        &authed("GET", "/v1/search?q=example", &read, &[], ""),
    );
    assert_eq!(status, 500);
    assert_eq!(body, error_body("检索暂不可用，请检查资料库。"));
    assert!(!lab.0.exists());
}

#[test]
fn phase1_p2_public_slashes_remain_searchable_in_description_and_summary() {
    let (lab, read) = sample();
    let c = v2_ops::open_db(&lab.0).unwrap();
    c.execute(
        "UPDATE repositories SET description='CI / CD on Mac / Linux' WHERE id='acct:1'",
        [],
    )
    .unwrap();
    c.execute("UPDATE repo_ai_documents SET summary_zh='前端 (React / Vue)', one_liner_zh='' WHERE repo_id='acct:1'",[]).unwrap();
    for (term, field) in [
        ("CI", "description"),
        ("Linux", "description"),
        ("Vue", "summaryZh"),
    ] {
        let page = find(&lab.0, &read, term);
        assert_eq!(page["totalCount"], 1, "{term}");
        assert_eq!(page["items"][0]["matchedFields"], json!([field]));
        assert_eq!(page["items"][0]["description"], "CI / CD on Mac / Linux");
    }
}

#[test]
fn win01_readonly_windows_paths_are_absent_from_results_and_counts() {
    let (lab, read) = sample();
    let c = v2_ops::open_db(&lab.0).unwrap();
    for path in [
        r"C:\Profiles\fixture-user\private-marker",
        "d:/Profiles/fixture-user/private-marker",
        r"\\fixture.invalid\share\private-marker",
        "共享：//fixture.invalid/share/private-marker",
        r"\\?\UNC\fixture.invalid/share\private-marker",
        r"说明：C:/Profiles\fixture-user/private-marker",
        "说明：D://fixture-folder/private-marker",
        "C:fixture-folder/private-marker",
    ] {
        let text = format!("CI / CD · {path}");
        c.execute(
            "UPDATE repositories SET description=?1,language=?1,html_url=?1 WHERE id='acct:1'",
            [&text],
        )
        .unwrap();
        c.execute(
            "UPDATE repo_ai_documents SET summary_zh=?1,one_liner_zh=?1 WHERE repo_id='acct:1'",
            [&text],
        )
        .unwrap();
        assert_eq!(
            find(&lab.0, &read, "private-marker"),
            json!({"items":[],"totalCount":0})
        );
        let page = find(&lab.0, &read, "vector");
        assert_eq!(page["totalCount"], 1);
        assert_eq!(page["items"][0]["matchedFields"], json!(["fullName"]));
        for field in ["description", "language", "oneLiner"] {
            assert!(page["items"][0][field].is_null(), "{field}");
        }
        assert_eq!(page["items"][0]["htmlUrl"], "");
    }

    // HTTPS 的双斜杠和仓库名不是本地 UNC，不影响原有公开命中。
    let public = "CI / CD · https://example.invalid/public-docs";
    c.execute(
        "UPDATE repositories SET description=?1 WHERE id='acct:1'",
        [public],
    )
    .unwrap();
    assert_eq!(
        find(&lab.0, &read, "public-docs")["items"][0]["description"],
        public
    );
}

#[test]
fn phase1_p2_separator_does_not_make_a_path_public() {
    let (lab, read) = sample();
    let c = v2_ops::open_db(&lab.0).unwrap();
    for path in [
        "/users/demo",
        "/Users/demo",
        "/tmp/demo",
        "~/demo",
        "file:demo",
        r"C:\demo",
        "/workspace/demo",
        "/home/demo",
    ] {
        let text = format!("CI / CD ({path}/private-marker)");
        c.execute(
            "UPDATE repositories SET description=?1 WHERE id='acct:1'",
            [&text],
        )
        .unwrap();
        c.execute(
            "UPDATE repo_ai_documents SET one_liner_zh=?1,summary_zh=?1 WHERE repo_id='acct:1'",
            [&text],
        )
        .unwrap();
        assert_eq!(
            find(&lab.0, &read, "private-marker"),
            json!({"items":[],"totalCount":0}),
            "{path}"
        );
        assert!(!find(&lab.0, &read, "vector")
            .to_string()
            .contains("private-marker"));
    }
}

#[test]
fn readonly_tag_parameters_and_private_edits_cannot_change_rows_order_or_totals() {
    let (lab, read) = sample();
    let db = &lab.0;
    let before = find(db, &read, "公开词");
    for i in 0..2 {
        let changed = find(db, &read, "公开词&tag=trial");
        assert_eq!(changed, before);
        assert_eq!(find(db, &read, "公开词&tag=no-such-id"), before);
        assert_eq!(
            find(db, &read, "标签哨兵"),
            json!({"items":[],"totalCount":0})
        );
        if i == 0 {
            let mut c = v2_ops::open_db(db).unwrap();
            let tx = c.transaction().unwrap();
            tx.execute_batch(
                "UPDATE tags SET name='标签哨兵' WHERE id='trial';
                INSERT INTO repo_tags(repo_id,tag_id) VALUES('acct:2','trial');",
            )
            .unwrap();
            tx.commit().unwrap();
        }
    }
}

#[test]
fn e231_readonly_public_dictionary_and_provenance_do_not_use_private_fields() {
    let (lab, read) = sample();
    let db = &lab.0;
    let c = v2_ops::open_db(db).unwrap();
    c.execute_batch(
        r#"BEGIN;
        UPDATE repo_ai_documents SET one_liner_zh='离线抠图';
        UPDATE repositories SET description='Background Removal for portraits' WHERE id='acct:2';
        COMMIT;"#,
    )
    .unwrap();
    let before = find(db, &read, "抠图");
    println!("public-only read={before}");
    assert_eq!(before["totalCount"], 2);
    assert_eq!(before["items"][0]["matchedFields"], json!(["description"]));
    assert_eq!(before["items"][1]["matchedFields"], json!(["oneLiner"]));
    assert_eq!(find(db, &read, "rembg")["totalCount"], 2);
    c.execute_batch(
        r#"BEGIN;
        UPDATE tags SET name='rembg';
        UPDATE local_captures SET note='rembg',body='抠图';
        UPDATE capture_sources SET body='rembg';
        UPDATE inbox_items SET user_note='rembg';
        UPDATE annotations SET note_md='试用 rembg';
        UPDATE repo_readmes SET raw_markdown='rembg';
        COMMIT;"#,
    )
    .unwrap();
    assert_eq!(find(db, &read, "抠图"), before);
    c.execute_batch(
        r#"BEGIN;
        UPDATE repo_ai_documents SET one_liner_zh='~/private/rembg',keywords_json='["rembg"]';
        UPDATE repositories SET description='CI / CD',topics_json='["D:/projects/rembg"]';
        COMMIT;"#,
    )
    .unwrap();
    assert_eq!(find(db, &read, "抠图"), json!({"items":[],"totalCount":0}));
    c.execute(
        "UPDATE repositories SET topics_json='[\"rembg\"]' WHERE id='acct:1'",
        [],
    )
    .unwrap();
    let page = find(db, &read, "抠图");
    assert_eq!(page["totalCount"], 1);
    assert_eq!(page["items"][0]["matchedFields"], json!(["topics"]));
    assert!(!page.to_string().contains("/private/"));
    c.execute(
        "UPDATE github_accounts SET connection_status='disconnected' WHERE id='acct'",
        [],
    )
    .unwrap();
    assert_eq!(find(db, &read, "抠图")["totalCount"], 0);
}

#[test]
fn e231_readonly_unicode_path_boundaries_do_not_change_public_projection() {
    let (lab, read) = sample();
    let db = &lab.0;
    let c = v2_ops::open_db(db).unwrap();
    let empty = json!({"items":[],"totalCount":0});
    c.execute(
        "UPDATE repo_ai_documents SET one_liner_zh='file:///private-marker'",
        [],
    )
    .unwrap();
    let public = find(db, &read, "公开词");
    let by_name = find(db, &read, "vector");
    assert_eq!(public["totalCount"], 2);
    assert_eq!(by_name["items"][0]["oneLiner"], "公开摘要");
    assert_eq!(by_name["items"][0]["matchedFields"], json!(["fullName"]));

    for boundary in [
        "：", "　", "\u{00a0}", "\u{200b}", "“", "‘", "＇", "「", "『", "（", "【", "《", "，",
        "。", "、", "；", "→", "·", "…",
    ] {
        let text = format!("目录{boundary}/workspace/private-marker");
        c.execute("UPDATE repo_ai_documents SET one_liner_zh=?1", [&text])
            .unwrap();
        let leaked = find(db, &read, "private-marker");
        assert_eq!(leaked, empty, "{text}");
        assert_eq!(find(db, &read, "目录"), empty, "{text}");
        assert_eq!(find(db, &read, "vector"), by_name, "{text}");

        let text = format!("公开词 vector · CI / CD　目录{boundary}/another-folder/rembg");
        c.execute("UPDATE repo_ai_documents SET one_liner_zh=?1", [&text])
            .unwrap();
        assert_eq!(find(db, &read, "抠图"), empty, "{text}");
        assert_eq!(find(db, &read, "vector"), by_name, "{text}");
        assert_eq!(find(db, &read, "公开词"), public, "{text}");
    }
    let path = "保存到“/another-folder/rembg”";
    c.execute(
        "UPDATE repositories SET description=?1,language=?1,topics_json=?2 WHERE id='acct:1'",
        rusqlite::params![path, json!([path]).to_string()],
    )
    .unwrap();
    c.execute(
        "UPDATE repo_ai_documents SET summary_zh=?1,one_liner_zh=?1",
        [path],
    )
    .unwrap();
    assert_eq!(find(db, &read, "抠图"), empty);
    let row = &find(db, &read, "vector")["items"][0];
    assert_eq!(row["matchedFields"], json!(["fullName"]));
    for key in ["oneLiner", "language", "description"] {
        assert!(row[key].is_null(), "{key}");
    }
    for text in [
        "CI / CD with public/guide",
        "前端　/　后端 CI",
        "参考：https://example.invalid/资料/CI",
        "开源项目“https://example.invalid/public-docs/CI”",
    ] {
        c.execute("UPDATE repo_ai_documents SET one_liner_zh=?1", [text])
            .unwrap();
        let result = find(db, &read, "CI");
        assert_eq!(result["totalCount"], 1, "{text}");
        assert_eq!(result["items"][0]["matchedFields"], json!(["oneLiner"]));
        assert_eq!(result["items"][0]["oneLiner"], text);
    }
}
