use super::*;

fn ids(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn stored_repositories(values: &[(&str, &str)]) -> Vec<storage::StoredRepository> {
    values
        .iter()
        .map(|(id, full_name)| storage::StoredRepository {
            id: (*id).to_owned(),
            full_name: (*full_name).to_owned(),
        })
        .collect()
}

#[test]
fn readme_fetch_targets_skip_cached_repositories_when_only_missing() {
    let repositories = stored_repositories(&[
        ("1001:1", "owner/cached"),
        ("1001:2", "owner/missing"),
        ("1001:3", "owner/error"),
    ]);
    let (targets, skipped_count, failures) =
        partition_readme_fetch_targets(repositories, true, |repository_id| match repository_id {
            "1001:1" => Ok(Some("readme-hash".to_owned())),
            "1001:2" => Ok(None),
            _ => Err("SQLite README 状态读取失败".to_owned()),
        });

    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].id, "1001:2");
    assert_eq!(skipped_count, 1);
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].repository_id, "1001:3");
    assert_eq!(failures[0].full_name, "owner/error");
}

#[test]
fn readme_fetch_targets_include_cached_repositories_when_forced() {
    let repositories =
        stored_repositories(&[("1001:1", "owner/cached"), ("1001:2", "owner/missing")]);
    let (targets, skipped_count, failures) =
        partition_readme_fetch_targets(repositories, false, |_| {
            panic!("强制抓取时不应预先读取 README hash")
        });
    let target_ids = targets
        .iter()
        .map(|repository| repository.id.as_str())
        .collect::<Vec<_>>();

    assert_eq!(ids(&target_ids), vec!["1001:1", "1001:2"]);
    assert_eq!(skipped_count, 0);
    assert!(failures.is_empty());
}

#[test]
fn repository_retry_filter_keeps_only_requested_active_repositories() {
    let repositories = stored_repositories(&[
        ("1001:1", "owner/first"),
        ("1001:2", "owner/second"),
        ("1001:3", "owner/third"),
    ]);

    let targets = filter_repositories_by_ids(
        repositories.clone(),
        Some(vec![
            "1001:3".to_owned(),
            " ".to_owned(),
            "missing".to_owned(),
            "1001:1".to_owned(),
        ]),
    );
    let target_ids = targets
        .iter()
        .map(|repository| repository.id.as_str())
        .collect::<Vec<_>>();

    assert_eq!(target_ids, vec!["1001:1", "1001:3"]);
    assert_eq!(
        filter_repositories_by_ids(repositories.clone(), None).len(),
        3
    );
    assert_eq!(
        filter_repositories_by_ids(repositories, Some(Vec::new())).len(),
        3
    );
}
