use super::*;
use crate::{library_view::get_library_detail, storage::trial::*};

fn fixture() -> (Scratch, AppStorage, Connection) {
    let (dir, storage) = temp_storage();
    let db = connection(&storage);
    seed_account(&db, "42");
    for (id, name) in [("42:1", "org/tool"), ("42:2", "org/other")] {
        seed_repository(
            &db,
            id,
            "42",
            name,
            Some("Public description"),
            None,
            "2026-01-01",
        );
    }
    (dir, storage, db)
}
#[test]
fn trial_dirty_fields_concurrency_rollback_and_private_vector() {
    let (_dir, s, c) = fixture();
    let path = s.database_path();
    let view = || get_library_detail(path, "42:1").unwrap().trial.unwrap();
    let count = |sql| c.query_row::<i64, _, _>(sql, [], |r| r.get(0)).unwrap();
    let public = || {
        s.list_vector_index_candidates("42", "test", 2, crate::embedding::PUBLIC_TEXT_VERSION)
            .unwrap()
            .into_iter()
            .find(|r| r.repo_id == "42:1")
            .unwrap()
    };
    let before = public();
    let v = count("PRAGMA data_version");
    assert_eq!(view().note, "");
    assert_eq!(count("PRAGMA data_version"), v);
    assert_eq!(count("SELECT count(*) FROM annotations"), 0);
    let legacy = "旧".repeat(3000);
    c.execute(
        "UPDATE repositories SET retained_locally=1,github_starred=0 WHERE id='42:1'",
        [],
    )
    .unwrap();
    c.execute("INSERT INTO annotations(repo_id,account_id,note_md,read_status) VALUES('42:1','42',?,'in_use')",[&legacy]).unwrap();
    let original = view();
    let save = |original: &Snapshot, note: Option<&str>, tags: Option<Vec<&str>>| {
        s.save_trial_record(&TrialChange {
            original: original.clone(),
            note: note.map(String::from),
            tags: tags.map(|v| v.into_iter().map(String::from).collect()),
        })
    };
    let tagged = save(&original, None, Some(vec!["TAG_SENTINEL"])).unwrap();
    assert_eq!(tagged.note, legacy);
    assert!(save(&original, None, Some(vec![])).is_err());
    let changed = save(&original, Some("NOTE_SENTINEL"), None).unwrap();
    assert_eq!(changed.tags, tagged.tags);
    let ids = ["42:1".to_string()];
    let rows = s.solve_feedback(&ids).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].trial_note.as_deref(), Some("NOTE_SENTINEL"));
    assert!(s.solve_feedback(&[]).is_err());
    assert!(s.solve_feedback(&vec!["42:1".into(); 33]).is_err());
    assert!(s.solve_feedback(&["x".repeat(513)]).is_err());
    assert!(save(&tagged, Some("old"), None).is_err());
    assert!(save(&changed, Some(&"字".repeat(2001)), None).is_err());
    for tags in [
        vec!["rollback", " Rollback "],
        vec!["long long long long long long"],
        vec!["test"; 13],
    ] {
        assert!(save(&changed, Some("更改"), Some(tags)).is_err());
        assert_eq!(view(), changed);
        assert_eq!(count("SELECT count(*) FROM tags"), 1);
    }
    assert_eq!(
        count("SELECT count(*) FROM annotations WHERE read_status='in_use'"),
        1
    );
    assert_eq!(before.source_hash, public().source_hash);
    assert_eq!(before.knowledge_text, public().knowledge_text);
    assert!(public().knowledge_text.contains("Public description"));
    let body = crate::ai::embedding_body("fixture", &public().knowledge_text, 2);
    assert_eq!(body["input"], before.knowledge_text);
    assert!(!body.to_string().contains("SENTINEL"));
    let other = get_library_detail(path, "42:2").unwrap().trial.unwrap();
    save(&other, None, Some(vec!["Tag_sentinel"])).unwrap();
    save(&changed, None, Some(vec![])).unwrap();
    assert_eq!(
        count("SELECT count(*) FROM repo_tags WHERE repo_id='42:2'"),
        1
    );
    assert_eq!(count("SELECT count(*) FROM tags"), 1);
    let latest = view();
    c.execute(
        "UPDATE github_accounts SET connection_status='disconnected'",
        [],
    )
    .unwrap();
    assert!(save(&latest, Some("late"), None).is_err());
    seed_account(&c, "70");
    c.execute(
        "UPDATE github_accounts SET updated_at='2099' WHERE id='70'",
        [],
    )
    .unwrap();
    assert!(get_library_detail(path, "42:1").is_err());
    assert!(s.solve_feedback(&ids).unwrap().is_empty());
    assert!(save(&latest, Some("late"), None).is_err());
}

#[test]
fn trial_local_identity_keeps_originals_and_account_slots() {
    let (_dir, s, c) = fixture();
    let view = || get_library_detail(s.database_path(), "42:1").unwrap();
    c.execute_batch("INSERT INTO local_targets VALUES('t','项目','https://github.com/org/tool','org/tool',NULL);
 INSERT INTO local_targets VALUES('s1','Skill','https://github.com/org/tool/tree/main/a','org/tool/a',NULL);
 INSERT INTO local_targets VALUES('s2','Skill','https://github.com/org/tool/tree/main/b','org/tool/b',NULL);").unwrap();
    for (n, t) in [(1, "t"), (2, "t"), (3, "s1"), (4, "s2"), (5, "t")] {
        c.execute("INSERT INTO local_captures VALUES(?1,'title','POST_SENTINEL','https://example.org/'||?1,'','其他','RECOMMEND_SENTINEL',?1=5,1)",[n]).unwrap();
        c.execute("INSERT INTO local_origins VALUES(?,?)", params![n, t])
            .unwrap();
    }
    let hints = view().local_capture_sources;
    assert_eq!(hints.len(), 2);
    assert!(hints
        .iter()
        .all(|h| h.match_basis == "url_hint" && h.note.is_empty()));
    c.execute(
        "UPDATE local_targets SET github_repository_id='1' WHERE id='t'",
        [],
    )
    .unwrap();
    c.execute(
        "UPDATE repositories SET full_name='org/renamed' WHERE id='42:1'",
        [],
    )
    .unwrap();
    seed_repository(&c, "42:3", "42", "org/tool", None, None, "2026-01-01");
    assert!(get_library_detail(s.database_path(), "42:3")
        .unwrap()
        .local_capture_sources
        .is_empty());
    for n in 0..22 {
        c.execute("INSERT INTO inbox_items(id,account_id,original_url,normalized_url,item_type,user_note,status,repository_id)
    VALUES('i'||?1,'42','https://example.org/'||?1,'https://example.org/'||?1,'webpage','account','ready','42:1')",[n]).unwrap();
        c.execute(
            "INSERT INTO capture_source_links(source_id,target_url,repository_id)
     VALUES('i'||?1,'https://github.com/org/tool/tree/main/a','42:1')",
            [n],
        )
        .unwrap();
    }
    let detail = view();
    assert_eq!(detail.capture_sources.len(), 20);
    let entries = detail.local_capture_sources;
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].skill_path.as_deref(), Some("a"));
    assert_eq!(entries[1].original_urls, ["https://github.com/org/tool"]);
    assert!(entries
        .iter()
        .all(|h| h.match_basis == "github_id" && h.note == "RECOMMEND_SENTINEL"));
    c.execute(
        "UPDATE github_accounts SET connection_status='disconnected'",
        [],
    )
    .unwrap();
    assert!(view().local_capture_sources.is_empty());
}

#[test]
fn b2_trial_private_fields_stay_out_of_card_handoff_and_local_post_stays_out_of_gist() {
    use crate::{
        card_pipeline,
        packs::{build_pack, PackFormat, PackRequest},
    };
    let (_dir, store, c) = fixture();
    let before = get_library_detail(store.database_path(), "42:1")
        .unwrap()
        .trial
        .unwrap();
    store
        .save_trial_record(&TrialChange {
            original: before,
            note: Some("NOTE_SENTINEL".into()),
            tags: Some(vec!["TAG_SENTINEL".into()]),
        })
        .unwrap();
    c.execute_batch("INSERT INTO local_targets VALUES('t','项目','https://github.com/org/tool','org/tool','1');
        INSERT INTO local_captures VALUES('p','原帖','POST_SENTINEL','https://example.org/real','','其他','RECOMMEND_SENTINEL',0,1);
        INSERT INTO local_origins VALUES('p','t');").unwrap();
    let doc = get_library_detail(store.database_path(), "42:1").unwrap();
    assert_eq!(doc.local_capture_sources.len(), 1);
    let prompt = card_pipeline::build_prompt(&card_pipeline::load_card_input(&c, "42:1").unwrap());
    assert!(prompt.user.contains("Public description"));
    assert!(!prompt.system.contains("SENTINEL") && !prompt.user.contains("SENTINEL"));
    let pack: PackRequest = serde_json::from_value(serde_json::json!({
        "title":"找工具","problem":"提取表格","items":[{"repoId":"42:1","role":"main"}]
    }))
    .unwrap();
    for format in [PackFormat::Markdown, PackFormat::Agents, PackFormat::Json] {
        let output = build_pack(&c, &pack, format, "2026-12-19").unwrap();
        assert_eq!(output.item_count, 1);
        assert!(output.content.contains("org/tool"));
        assert!(!serde_json::to_string(&output).unwrap().contains("SENTINEL"));
    }
    for content in [
        serde_json::to_string_pretty(&store.export_annotation_snapshot("42").unwrap()).unwrap(),
        serde_json::to_string_pretty(&store.export_repository_library_snapshot("42").unwrap())
            .unwrap(),
    ] {
        assert!(content.contains("NOTE_SENTINEL") && content.contains("TAG_SENTINEL"));
        assert!(!content.contains("POST_SENTINEL") && !content.contains("RECOMMEND_SENTINEL"));
    }
}
