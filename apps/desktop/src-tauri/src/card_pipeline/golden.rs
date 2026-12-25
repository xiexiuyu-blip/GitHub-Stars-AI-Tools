use super::*;
use std::collections::BTreeSet;

#[test]
fn b2_card_v4_all_nine_forms_and_two_boundaries() {
    let data: Value =
        serde_json::from_str(include_str!("fixtures/b2_card_v4_golden_samples.json")).unwrap();
    let schema = load_schema().unwrap();
    assert_eq!(data["schema_id"], schema["$id"]);
    assert_eq!(data["prompt_version"], PROMPT_VERSION);
    let samples = data["samples"].as_array().unwrap();
    assert_eq!(samples.len(), 11);
    let mut forms = BTreeSet::new();
    let categories = [
        "skills-mcp",
        "browser-scrape",
        "dev-infra",
        "media-gen",
        "desktop-productivity",
        "office-docs",
        "memory-knowledge",
        "awesome-lists",
        "ui-design",
        "content-creation",
    ]
    .map(|k| (k, k));
    for (n, row) in samples.iter().enumerate() {
        let id = format!("B2-CARD-{:02}", n + 1);
        assert_eq!(row["id"], id);
        let raw = &row["mock_input"];
        let readme = raw["readme_markdown"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(build_readme_excerpt);
        assert_eq!(readme.is_some(), raw["has_readme"], "{id}");
        let input = CardInput {
            account_id: "sample".into(),
            full_name: raw["full_name"].as_str().unwrap().into(),
            description: raw["description"].as_str().unwrap().into(),
            topics: serde_json::from_value(raw["topics"].clone()).unwrap(),
            language: raw["language"].as_str().map(str::to_owned),
            stars: raw["stars"].as_i64().unwrap(),
            pushed_on: raw["pushed_on"].as_str().map(str::to_owned),
            readme,
            readme_hash: None,
            categories: vec![],
            scenarios: vec![],
        };
        let mut card = validate_card(
            &row["card"],
            &categories,
            &[("vid", "视频"), ("img", "图片")],
        )
        .unwrap_or_else(|e| panic!("{id}: {e:?}"));
        let mut warnings = vec![];
        if input.readme.is_none() {
            apply_no_readme_limits(&mut card, &mut warnings);
        }
        refine_card(&mut card, &input, &mut warnings);
        let v = &card.value;
        assert_eq!(v["form"], row["target_form"], "{id}");
        forms.insert(v["form"].as_str().unwrap().to_owned());
        for (key, value) in row["card"].as_object().unwrap() {
            assert_eq!(v.get(key), Some(value), "{id} {key} {warnings:?}");
        }
        for (key, value) in row["assertions"].as_object().unwrap() {
            let yes = match key.as_str() {
                "expect_form" | "expect_audience" | "expect_scenario_tags" | "expect_maturity" => {
                    &v[&key[7..]] == value
                }
                "expect_risks_non_empty" => !v["risks"].as_array().unwrap().is_empty(),
                "expect_risks_empty_allowed" => v["risks"] == json!([]),
                "expect_scenario_tags_empty" => v["scenario_tags"] == json!([]),
                "expect_how_to_try_empty" => v["how_to_try"] == "",
                "expect_confidence_le" => {
                    v["confidence"].as_f64().unwrap() <= value.as_f64().unwrap()
                }
                "expect_one_liner_prefix" => v["one_liner_zh"]
                    .as_str()
                    .unwrap()
                    .starts_with(value.as_str().unwrap()),
                "expect_what_it_is_prefix" => v["what_it_is"]
                    .as_str()
                    .unwrap()
                    .starts_with(value.as_str().unwrap()),
                "expect_first_risk" => &v["risks"][0] == value,
                _ => panic!("未知断言 {key}"),
            };
            assert!(yes, "{id} {key}");
        }
        assert!(!v["one_liner_zh"].as_str().unwrap().contains("要会敲命令"));
        eprintln!("{id} {} 校验与整理通过", v["form"]);
    }
    assert_eq!(forms.len(), 9);
    assert_eq!(
        forms,
        serde_json::from_value(schema["properties"]["form"]["enum"].clone()).unwrap()
    );
}
