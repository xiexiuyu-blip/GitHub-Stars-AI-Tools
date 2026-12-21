use super::*;

#[test]
fn ai_tag_assignments_are_merged_across_batches() {
    let assignments = merge_ai_tag_assignments(vec![
        storage::AiTagAssignment {
            tag_name: "React 动画".to_owned(),
            color: Some("#ec4899".to_owned()),
            repository_full_names: vec![
                "pmndrs/react-spring".to_owned(),
                "motiondivision/motion".to_owned(),
            ],
        },
        storage::AiTagAssignment {
            tag_name: "react 动画".to_owned(),
            color: None,
            repository_full_names: vec![
                "pmndrs/react-spring".to_owned(),
                "greensock/GSAP".to_owned(),
            ],
        },
        storage::AiTagAssignment {
            tag_name: " ".to_owned(),
            color: Some("#000000".to_owned()),
            repository_full_names: vec!["ignored/repo".to_owned()],
        },
    ]);

    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0].tag_name, "React 动画");
    assert_eq!(assignments[0].color.as_deref(), Some("#ec4899"));
    assert_eq!(
        assignments[0].repository_full_names,
        vec![
            "pmndrs/react-spring".to_owned(),
            "motiondivision/motion".to_owned(),
            "greensock/GSAP".to_owned(),
        ]
    );
}

#[test]
fn ai_tag_network_success_message_reports_partial_failures() {
    let summary = storage::ApplyAiTagAssignmentsSummary {
        tag_count: 6,
        linked_count: 18,
        skipped_repository_count: 0,
        failed_batch_count: 2,
        failures: vec![
            "第 2 / 4 批失败：请求超时".to_owned(),
            "第 3 / 4 批失败：响应解析失败".to_owned(),
        ],
    };

    assert_eq!(
        format_ai_tag_network_success_message(&summary),
        "AI 标签网络已生成：6 个标签，18 条仓库关联，2 个批次失败，可稍后重试补全"
    );
}

#[test]
fn ai_tag_network_completion_progress_uses_partial_status_for_batch_failures() {
    let summary = storage::ApplyAiTagAssignmentsSummary {
        tag_count: 6,
        linked_count: 18,
        skipped_repository_count: 0,
        failed_batch_count: 1,
        failures: vec![
            "第 2 / 4 批失败：请求超时".to_owned(),
            "连续 3 个批次失败，已停止处理剩余 1 个批次".to_owned(),
        ],
    };

    let progress = build_ai_tag_network_completion_progress(&summary, 3, 4);

    assert_eq!(progress.task_id, "generate-ai-tag-network");
    assert_eq!(progress.status, "partial");
    assert_eq!(progress.stage, "partial-failure");
    assert_eq!(progress.current, 3);
    assert_eq!(progress.total, 4);
    assert!(progress.message.contains("可稍后重试补全"));
    assert!(progress.message.contains("1 个批次失败"));
    assert!(!progress.message.contains("2 个批次失败"));
}

#[test]
fn ai_tag_network_completion_progress_uses_batch_total_for_success() {
    let summary = storage::ApplyAiTagAssignmentsSummary {
        tag_count: 6,
        linked_count: 18,
        skipped_repository_count: 0,
        failed_batch_count: 0,
        failures: Vec::new(),
    };

    let progress = build_ai_tag_network_completion_progress(&summary, 2, 2);

    assert_eq!(progress.status, "succeeded");
    assert_eq!(progress.current, 2);
    assert_eq!(progress.total, 2);
    assert!(progress.message.contains("18 条仓库关联"));
}
