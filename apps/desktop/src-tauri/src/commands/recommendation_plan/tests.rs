use super::*;

#[test]
fn recommendation_reference_ids_are_deduplicated_and_limited() {
    let repository_ids = vec![
        " 1001:1 ".to_owned(),
        "1001:2".to_owned(),
        "1001:1".to_owned(),
        "".to_owned(),
        "1001:3".to_owned(),
        "1001:4".to_owned(),
    ];

    let normalized_repository_ids = normalize_recommendation_reference_ids(repository_ids, 3);

    assert_eq!(
        normalized_repository_ids,
        vec![
            "1001:1".to_owned(),
            "1001:2".to_owned(),
            "1001:3".to_owned()
        ]
    );
}

#[test]
fn recommendation_search_failure_reports_all_failed_queries() {
    let failures = vec![
        GithubRecommendationSearchFailure {
            query: "react animation language:TypeScript".to_owned(),
            error: "GitHub API 请求失败：网络连接中断".to_owned(),
        },
        GithubRecommendationSearchFailure {
            query: "spring animation stars:>1000".to_owned(),
            error: "GitHub API 请求失败：请求超时".to_owned(),
        },
    ];

    let message = format_recommendation_search_failure(&failures);

    assert!(message.contains("所有 GitHub 搜索式都未完成"));
    assert!(message.contains("react animation language:TypeScript"));
    assert!(message.contains("网络连接中断"));
    assert!(message.contains("请检查网络连接、GitHub Token 权限或稍后重试"));
}

#[test]
fn recommendation_completion_progress_reports_partial_search_failures() {
    let progress = build_github_recommendation_completion_progress(
        3,
        12,
        1,
        "已找到 3 个 GitHub 候选项目，1 个搜索式暂未完成",
    );

    assert_eq!(progress.task_id, "recommend-github-repositories");
    assert_eq!(progress.status, "partial");
    assert_eq!(progress.stage, "partial-failure");
    assert_eq!(progress.current, 3);
    assert_eq!(progress.total, 3);
    assert!(progress.message.contains("搜索式暂未完成"));
}

#[test]
fn recommendation_completion_progress_reports_success_without_search_failures() {
    let progress =
        build_github_recommendation_completion_progress(8, 12, 0, "已找到 8 个 GitHub 候选项目");

    assert_eq!(progress.status, "succeeded");
    assert_eq!(progress.stage, "done");
    assert_eq!(progress.current, 8);
    assert_eq!(progress.total, 8);
}
