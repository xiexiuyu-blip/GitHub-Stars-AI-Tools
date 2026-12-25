use super::*;
fn sample() -> Lab {
    let lab = Lab::new("tag-filter");
    lab.with(|db|{
        let tx=db.transaction().unwrap();
        for id in ["1","2","3"] {
            let mut repo=Repo::new(id);
            repo.description=Some(if id=="3" {"Remove Background singled"}else{"Remove Background"}.into());
            repo.save(&tx);
        }
        tx.execute_batch("UPDATE github_accounts SET updated_at='2026-01-02';
            INSERT INTO github_accounts(id,login,token_ref,updated_at) VALUES('b','second','test','2026-01-01');
            INSERT INTO repositories(id,account_id,owner,name,full_name,description,html_url,starred_at)
            VALUES ('b:4','b','other','hidden','other/hidden','Remove Background','https://example.invalid/hidden','2026-01-01');
            INSERT INTO tags(id,account_id,name) VALUES
            ('x','acct','a%''_'), ('y','acct','Z'), ('bx','b','a%''_'), ('unused','acct','空'),('wrong','acct','错配');
            INSERT INTO repo_tags(repo_id,tag_id) VALUES
            ('1','x'),('2','x'),('2','y'),('3','y'),('b:4','bx'),('1','bx'),('b:4','wrong');").unwrap();
        tx.commit().unwrap();
    });
    lab
}
fn page(lab: &Lab, tag: Option<&str>, q: &str, offset: i64, selected: &str) -> LibraryPage {
    list_library_view(
        &lab.path,
        &LibraryFilters {
            card_state: Some("all".into()),
            tag: tag.map(str::to_owned),
            selected_id: Some(selected.into()),
            keyword: Some(q.into()),
            limit: Some(1),
            offset: Some(offset),
            ..Default::default()
        },
    )
    .unwrap()
}
#[test]
fn private_tags_share_the_query_not_the_page() {
    let lab = sample();
    let base = page(&lab, None, "抠图", 0, "3");
    assert_eq!((base.counts.total, base.total_count), (3, 3));
    assert_eq!(
        serde_json::to_value(&base.counts.tags).unwrap(),
        serde_json::json!([
      {"id":"x","name":"a%'_","count":2},{"id":"y","name":"Z","count":2}])
    );
    let a = page(&lab, Some("x"), "抠图", 0, "2");
    let b = page(&lab, Some("x"), "抠图", 1, "3");
    assert_eq!((&a.items[0].id[..], &b.items[0].id[..]), ("1", "2"));
    assert_eq!(a.counts.tags, base.counts.tags);
    assert_eq!(a.counts, b.counts);
    assert_eq!(a.counts.reading.unseen, 2);
    assert_eq!(a.retained_id.as_deref(), Some("2"));
    assert_eq!(b.retained_id, None);
    let zero = page(&lab, Some("x"), "singled", 0, "1");
    assert_eq!(zero.total_count, 0);
    assert_eq!(zero.counts.tags[0].id, "y");
    assert_eq!(zero.counts.tags[1].count, 0);
    lab.with(|c| {
        c.execute("DELETE FROM repo_tags WHERE tag_id='x'", [])
            .unwrap()
    });
    assert!(page(&lab, Some("x"), "", 0, "")
        .counts
        .tags
        .iter()
        .all(|t| t.id != "x"));
}
#[test]
fn private_tags_are_exact_and_fail_closed_on_disconnect_ties_and_wrong_links() {
    let lab = sample();
    for id in ["bx", "a%'_", "wrong", "unknown", "", "%", "x' OR '1'='1"] {
        let p = page(&lab, Some(id), "", 0, "1");
        assert!(p.items.is_empty() && p.retained_id.is_none());
        assert_eq!(p.total_count, 0);
        assert_eq!(p.counts.total, 3);
    }
    for sql in [
        "UPDATE github_accounts SET connection_status='disconnected' WHERE id='acct'",
        "UPDATE github_accounts SET updated_at='2026-01-03',connection_status='connected'",
    ] {
        lab.with(|c| c.execute(sql, []).unwrap());
        let p = page(&lab, Some("x"), "", 0, "");
        assert!(p.items.is_empty() && p.counts.tags.is_empty());
        assert!(page(&lab, None, "", 0, "").counts.tags.is_empty());
    }
    lab.with(|c| {
        c.execute(
            "UPDATE github_accounts SET updated_at='2026-01-04' WHERE id='b'",
            [],
        )
        .unwrap()
    });
    assert_eq!(page(&lab, Some("x"), "", 0, "").total_count, 0);
    let b = page(&lab, Some("bx"), "", 0, "");
    assert_eq!(b.counts.tags.len(), 1);
    assert_eq!(b.items[0].id, "b:4");
}
