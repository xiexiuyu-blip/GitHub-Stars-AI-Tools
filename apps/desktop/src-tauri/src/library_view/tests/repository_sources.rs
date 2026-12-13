//! P2 · 仓库首页可以是另一仓库的推荐原文，也可能只是本机收集条目。
use super::*;
use crate::capture_source::{collect_candidates, save_source, SourceInput};

const LIST: &str = "https://github.com/acme/awesome-list";
const TOOL: &str = "https://github.com/acme/widget";

fn setup() -> Lab {
    let lab = Lab::new("repo-as-source");
    lab.with(|conn| {
        for (id, name) in [("acct:1", "acme/awesome-list"), ("acct:2", "acme/widget")] {
            let mut repo = Repo::new(id);
            repo.full_name = name.into();
            repo.save(conn);
        }
    });
    lab
}

fn save(lab: &Lab, link: &str) -> String {
    save_source(
        &lab.path,
        SourceInput {
            source_url: Some(LIST.into()),
            text: format!("推荐 {link}"),
            ..Default::default()
        },
        "paste_batch",
    )
    .unwrap()
    .source_id
}

fn sources(lab: &Lab, id: &str) -> Vec<LibraryCaptureSource> {
    get_library_detail(&lab.path, id).unwrap().capture_sources
}

#[test]
fn phase1_p2_repository_homepage_is_a_confirmed_source_for_another_repository() {
    let lab = setup();
    let id = save(&lab, TOOL);
    assert!(sources(&lab, "acct:2").is_empty());
    collect_candidates(&lab.path, &id, &[TOOL.into()]).unwrap();
    for bound in [false, true] {
        if bound {
            lab.with(|c| {
                c.execute(
                    "UPDATE inbox_items SET repository_id='acct:1' WHERE id=?1",
                    [&id],
                )
                .unwrap();
            });
        }
        let refs = sources(&lab, "acct:2");
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].kind, LibraryCaptureSourceKind::Recommendation);
        assert_eq!(refs[0].id, id);
        assert_eq!(refs[0].original_url, LIST);
        assert!(sources(&lab, "acct:1").is_empty());
    }
    lab.with(|c| {
        c.execute(
            "UPDATE capture_source_links SET needs_review=1 WHERE source_id=?1",
            [&id],
        )
        .unwrap();
    });
    assert!(sources(&lab, "acct:2").is_empty());
}

#[test]
fn phase1_p2_own_skill_is_not_a_recommendation_and_note_stays_local() {
    let lab = setup();
    let skill = format!("{LIST}/blob/main/skills/demo/SKILL.md");
    let id = save(&lab, &skill);
    collect_candidates(&lab.path, &id, &[skill]).unwrap();
    assert!(sources(&lab, "acct:1").is_empty());
    lab.with(|c| {
        c.execute(
            "UPDATE inbox_items SET repository_id='acct:1' WHERE id=?1",
            [&id],
        )
        .unwrap();
        c.execute(
            "UPDATE repositories SET full_name='acme/new-list' WHERE id='acct:1'",
            [],
        )
        .unwrap();
    });
    assert!(sources(&lab, "acct:1").is_empty());
    lab.with(|c| {
        c.execute(
            "UPDATE inbox_items SET user_note='自己留用' WHERE id=?1",
            [&id],
        )
        .unwrap();
    });
    let notes = sources(&lab, "acct:1");
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].kind, LibraryCaptureSourceKind::CaptureNote);
    assert_eq!(notes[0].user_note, "自己留用");
}
