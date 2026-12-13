//! FLOW-01 用真实渲染器核对两种模式。标题是摘要，交接单正文和 JSON 保留题目全文。
use super::*;

#[test]
fn current_task_and_order_in_all_formats() {
    let db = temp_db();
    insert_snapshot_repos(&db.connection);
    let problem = "剪辑视频。不要上传原片，保留时间轴。";
    let mut tools = snapshot_request();
    tools.problem = problem.to_owned();
    tools.items.swap(0, 1);
    tools.items[0].role = PackRole::Main;
    tools.items[1].role = PackRole::Alternative;

    for mut request in [tools, direct_request(problem)] {
        request.title = "上一题的标题".to_owned();
        let direct = request.mode == PackMode::Direct;
        let md = pack_of(&db.connection, &request, PackFormat::Markdown);
        let agents = pack_of(&db.connection, &request, PackFormat::Agents);
        let json = pack_of(&db.connection, &request, PackFormat::Json);
        for output in [&md, &agents, &json] {
            assert_eq!(output.item_count, if direct { 0 } else { 2 });
            assert!(output.missing.is_empty());
            assert!(!output.content.contains(&request.title));
        }
        assert!(md.content.contains(&format!("## 这次要做的事\n{problem}")));
        assert!(agents
            .content
            .starts_with("# 交接单（长期放在工作文件夹里）：剪辑视频。\n"));
        assert!(agents.content.contains("## 工作规则"));
        assert!(!agents.content.contains("## 这次要做的事"));
        let data: Value = serde_json::from_str(&json.content).expect("程序用交接单");
        assert_eq!(data["task"]["problem"], problem);
        assert_eq!(
            data["task"]["mode"],
            if direct { "direct" } else { "use_tools" }
        );
        assert_eq!(data.get("directSteps").is_some(), direct);
        for text in [&md.content, &agents.content] {
            assert_eq!(text.contains("## 先这样做"), direct);
            if direct {
                assert!(!text.contains("blank/no-card") && !text.contains("acme/cover-kit"));
            } else {
                assert!(
                    text.find("1. blank/no-card").expect("第一项")
                        < text.find("2. acme/cover-kit").expect("第二项")
                );
            }
        }
        let items = data["items"].as_array().expect("工具清单");
        assert_eq!(items.len(), request.items.len());
        for (index, item) in items.iter().enumerate() {
            assert_eq!(item["rank"], index + 1);
            assert_eq!(item["repoId"], request.items[index].repo_id);
            assert_eq!(
                item["role"],
                if index == 0 { "main" } else { "alternative" }
            );
        }
    }
}
