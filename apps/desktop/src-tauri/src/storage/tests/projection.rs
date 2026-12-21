use crate::storage::{AppStorage, RepositoryListFilters};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::path::Path;

const ACCOUNT: &str = "fixture-a'_";
const STAMP: &str = "2001-01-05";

fn seeded_storage(path: &Path) -> AppStorage {
    crate::db::migrations::migrate_database(path).unwrap();
    let mut db = Connection::open(path).unwrap();
    let tx = db.transaction().unwrap();
    for (id, login) in [(ACCOUNT, "fixture-a"), ("b", "fixture-b")] {
        tx.execute(
            "INSERT INTO github_accounts(id,login,token_ref,created_at,updated_at)
             VALUES (?1,?2,'fixture',?3,?3)",
            [id, login, STAMP],
        )
        .unwrap();
    }
    for (id, account, name, language, stars, status, starred_at) in [
        ("r1", ACCOUNT, "z_50%读", "Rust", 13, "active", "2001-01-01"),
        ("r2", ACCOUNT, "quiet", "Rust", 7, "active", "2001-01-02"),
        ("r3", ACCOUNT, "gone", "Go", 99, "removed", "2001-01-03"),
        ("r4", "b", "z_50%读", "Python", 101, "active", "2001-01-04"),
    ] {
        tx.execute(
            r#"INSERT INTO repositories(id,account_id,owner,name,full_name,language,topics_json,
                 html_url,stars_count,starred_at,sync_status,created_at,updated_at)
               VALUES (?1,?2,'fixture',?3,'fixture/' || ?3,?4,'["工具"]',
                 'https://example.org/tool',?5,?6,?7,?8,?8)"#,
            params![id, account, name, language, stars, starred_at, status, STAMP],
        )
        .unwrap();
    }
    tx.execute(
        "INSERT INTO annotations(repo_id,account_id,note_md,read_status,updated_at)
         VALUES ('r1',?1,'保留笔记','read',?2)",
        [ACCOUNT, STAMP],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO tags(id,account_id,name,created_at,updated_at) VALUES ('t1',?1,'人工',?2,?2)",
        [ACCOUNT, STAMP],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO repo_tags(repo_id,tag_id,created_at) VALUES ('r1','t1',?1)",
        [STAMP],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO repo_readmes(repo_id,raw_markdown,content_hash,source_path,fetched_at)
         VALUES ('r1',?1,'fixture-hash','README.md',?2)",
        ["第一行\n.github/workflows", STAMP],
    )
    .unwrap();
    tx.execute(
        r#"INSERT INTO repo_ai_documents(repo_id,summary_zh,keywords_json,suggested_tags_json,
             model,prompt_version,source_hash,input_tokens,output_tokens,generated_at)
           VALUES ('r1','本地摘要','["kw"]','["建议"]','fixture','1','fixture-hash',17,5,?1)"#,
        [STAMP],
    )
    .unwrap();
    tx.commit().unwrap();
    AppStorage::for_test(path.to_owned())
}

#[test]
fn wrong_account_cannot_overwrite_annotation_or_clear_tags() {
    let path = crate::test_scratch::Scratch::database();
    let store = seeded_storage(&path);
    let before = store.get_repository_annotation("r1", ACCOUNT).unwrap();
    assert_eq!(before.tags.len(), 1);
    for result in [
        store.save_repository_annotation("r1", "b", "不应写入", "unread"),
        store.set_repository_tags("r1", "b", &[]),
    ] {
        assert_eq!(result.err().as_deref(), Some("仓库注解不存在或账号不匹配"));
    }
    let after = store.get_repository_annotation("r1", ACCOUNT).unwrap();
    assert_eq!(json!(after), json!(before));
}

#[test]
fn arch_03_3_projection_parity() {
    let path = crate::test_scratch::Scratch::database();
    let store = seeded_storage(&path);
    let page = |offset, keyword, language, tag_id, reading_status| {
        let filters = RepositoryListFilters {
            account_id: Some(ACCOUNT),
            keyword,
            language,
            tag_id,
            reading_status,
        };
        store.list_repository_page(1, offset, filters).unwrap()
    };
    let actual = json!({
        "first": page(0, None, None, None, None),
        "second": page(1, None, None, None, None),
        "filtered": page(0, Some("_50%"), Some("Rust"), Some("t1"), Some("read")),
        "percentMiss": page(0, Some("qu%t"), None, None, None),
        "underscoreMiss": page(0, Some("q_iet"), None, None, None),
        "detail": store.get_repository_detail("r1", ACCOUNT).unwrap(),
        "counts": store.get_repository_filter_counts(ACCOUNT).unwrap(),
        "dashboard": store.get_dashboard_stats(Some(ACCOUNT)).unwrap(),
        "profile": store.get_profile_stats(ACCOUNT).unwrap(),
        "tagNetwork": store.get_tag_network_data(Some(ACCOUNT)).unwrap(),
        "wrongAccount": store.get_repository_detail("r4", ACCOUNT).err().expect("应拒绝跨账号详情"),
    });

    // f1775030a577ac6bda3873d0242278b6fe375ed5 的实测输出。重复的仓库对象只收录一次；
    // 从旧基线展开页和最近收藏，逐字段比较，不排序或裁剪实际返回值。
    let mut expected: Value = serde_json::from_str(include_str!("projection.json")).unwrap();
    let rows = expected["dashboard"]["recentRepos"].clone();
    for (key, index) in [("first", 0), ("second", 1), ("filtered", 1)] {
        expected[key]["items"] = json!([rows[index]]);
    }
    expected["profile"]["recentRepos"] = rows;
    assert_eq!(actual, expected);
    for literal in ["%", "_"] {
        assert_eq!(
            json!(page(0, Some(literal), None, None, None)),
            expected["filtered"],
            "单独搜索 {literal} 只能命中含该字符的仓库"
        );
    }
}
