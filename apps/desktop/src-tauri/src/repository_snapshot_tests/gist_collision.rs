//! DATA-01.3 与 CAP-01。占名行是仍需备份的本地仓库，不应覆盖占用旧名的新项目。
use super::*;
use crate::storage::RepositoryLibrarySnapshot;
use serde_json::{json, Value};

const DISPLAY: &str = "org／First（原仓库 1001:91）";

fn export(db: &Lab, account: &str) -> RepositoryLibrarySnapshot {
    let snap = db.0.export_repository_library_snapshot(account).unwrap();
    assert_eq!(snap.schema_version, 1);
    let bytes = serde_json::to_vec(&snap).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn source(collision: bool) -> Lab {
    let old = Lab::empty();
    let original = [repo(91, "org/First"), repo(93, "org/Third")];
    old.step(&original);
    old.sql(
        "UPDATE annotations SET note_md=repo_id,read_status='in_use';
             INSERT INTO tags(id,account_id,name) VALUES ('first','1001','旧资料');
             INSERT INTO repo_tags(repo_id,tag_id) VALUES ('1001:91','first')",
    );
    let db = Lab::empty();
    db.0.import_repository_library_snapshot("1001", &export(&old, "1001"))
        .unwrap();
    db.step(&original);
    let current = if collision { "org/First" } else { "org/New" };
    db.step(&[repo(92, current), repo(93, "org/Third")]);
    db.sql("UPDATE annotations SET note_md='new-only' WHERE repo_id='1001:92'");
    db
}

fn check(db: &Lab, account: &str, restored: bool, collision: bool) {
    let c = db.conn();
    let count: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM repositories WHERE account_id=?1",
            [account],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 3);
    let saved = export(db, account);
    assert_eq!(saved.repositories.len(), 3);
    for (n, name, note) in [
        (91, "First", "1001:91"),
        (92, if collision { "First" } else { "New" }, "new-only"),
        (93, "Third", "1001:93"),
    ] {
        let number = n.to_string();
        let row = saved
            .repositories
            .iter()
            .find(|x| x.github_repository_id.as_ref() == Some(&number))
            .unwrap();
        let old = n == 91 && collision;
        let display = if old {
            DISPLAY.replace("1001", account)
        } else {
            format!("org/{name}")
        };
        let url = if old {
            String::new()
        } else {
            format!("https://github.com/org/{name}")
        };
        assert_eq!(row.full_name, display);
        assert_eq!(
            (&*row.owner, &*row.name, &*row.note_markdown),
            ("org", name, note)
        );
        assert_eq!(row.read_status, if n == 92 { "unread" } else { "in_use" });
        assert_eq!(row.tag_names, if n == 91 { vec!["旧资料"] } else { vec![] });
        assert_eq!(row.description, Some(format!("project-{n}")));
        assert_eq!(row.html_url, url);
        let id = format!("{account}:{n}");
        let detail = library_view::get_library_detail(db.0.database_path(), &id).unwrap();
        assert_eq!(detail.item.html_url, url);
        assert_eq!(
            (detail.github_starred, detail.retained_locally),
            (!restored && n != 91, restored || n != 92)
        );
    }
    assert!(!c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check)",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}

fn roundtrip(collision: bool, same: bool) {
    let original = source(collision);
    check(&original, "1001", false, collision);
    let mut snap = export(&original, "1001");
    let dst = if same { original } else { Lab::empty() };
    for i in 0..3 {
        if i > 0 || same {
            dst.sql("UPDATE annotations SET note_md='待恢复'");
        }
        snap.repositories.reverse();
        let result = dst
            .0
            .import_repository_library_snapshot("1001", &snap)
            .unwrap();
        assert_eq!(result.repository_count, 3);
        assert_eq!(
            result.created_repository_count,
            if i == 0 && !same { 3 } else { 0 }
        );
        check(&dst, "1001", !same, collision);
        let history: i64 = dst.conn().query_row(
            "SELECT count(*) FROM repository_renames WHERE account_id='1001' AND repo_id='1001:91' AND lower(old_name)='org/first'",
            [], |r|r.get(0)).unwrap();
        assert_eq!(history, i64::from(collision));
        if i == 1 {
            snap = export(&dst, "1001");
        }
    }
}
#[test]
fn owner_gist_01_distinct_names_empty() {
    roundtrip(false, false)
}
#[test]
fn owner_gist_02_released_name_empty() {
    roundtrip(true, false)
}
#[test]
fn owner_gist_03_distinct_names_original() {
    roundtrip(false, true)
}
#[test]
fn owner_gist_04_released_name_original() {
    roundtrip(true, true)
}

#[test]
fn gist_v1_remaps_placeholder_and_keeps_name_history() {
    let db = source(true);
    let snap = export(&db, "1001");
    db.0.import_repository_library_snapshot("2002", &snap)
        .unwrap();
    assert!(library_view::get_library_detail(db.0.database_path(), "2002:91").is_err());
    db.sql("UPDATE github_accounts SET updated_at='2002-01-01' WHERE id='2002'");
    assert!(library_view::get_library_detail(db.0.database_path(), "1001:91").is_err());
    check(&db, "2002", true, true);
    let mut remapped = export(&db, "2002");
    db.0.import_repository_library_snapshot("2002", &remapped)
        .unwrap();
    remapped
        .repositories
        .retain(|r| r.github_repository_id.as_deref() == Some("92"));
    remapped.repositories[0].github_repository_id = None;
    remapped.repositories[0].note_markdown = "旧仓资料".into();
    assert!(db
        .0
        .import_repository_library_snapshot("2002", &remapped)
        .is_err());
    check(&db, "2002", true, true);
    db.sql("UPDATE github_accounts SET updated_at='2003-01-01' WHERE id='1001'");
    assert!(library_view::get_library_detail(db.0.database_path(), "2002:91").is_err());
    check(&db, "1001", false, true);
}

#[test]
fn gist_v1_invalid_released_name_rolls_back() {
    let db = source(true);
    let value = serde_json::to_value(export(&db, "1001")).unwrap();
    let rows = value["repositories"].as_array().unwrap();
    let index = |n: &str| {
        rows.iter()
            .position(|r| r["githubRepositoryId"] == n)
            .unwrap()
    };
    assert_eq!(rows[index("91")]["fullName"], DISPLAY);
    assert_eq!(rows[index("91")].as_object().unwrap().len(), 15);
    for (n, key, bad) in [
        ("91", "githubRepositoryId", Value::Null),
        ("91", "githubRepositoryId", json!("091")),
        ("91", "fullName", json!("org／First（原仓库 1001:92）")),
        ("91", "fullName", json!("org／First（原仓库 2002:91）")),
        ("91", "fullName", json!("org／First（原仓库 1001:91）/fake")),
        ("91", "owner", json!("fake")),
        ("91", "name", json!("First/extra")),
        ("91", "htmlUrl", json!("https://github.com/org/First")),
        ("92", "githubRepositoryId", Value::Null),
    ] {
        let mut damaged = value.clone();
        damaged["repositories"][index(n)][key] = bad;
        damaged["repositories"][index("93")]["noteMarkdown"] = json!("不可写入");
        let snap = serde_json::from_value(damaged).unwrap();
        let dst = Lab::empty();
        for target in [&dst, &db] {
            assert!(
                target
                    .0
                    .import_repository_library_snapshot("1001", &snap)
                    .is_err(),
                "{key}"
            );
        }
        assert!(export(&dst, "1001").repositories.is_empty());
        assert!(export(&dst, "1001").tags.is_empty());
        assert_eq!(
            serde_json::to_value(export(&db, "1001")).unwrap()["repositories"],
            value["repositories"]
        );
    }
}
