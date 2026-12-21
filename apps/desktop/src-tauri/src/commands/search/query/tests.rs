use super::*;

#[test]
fn conversational_queries_do_not_trigger_repository_retrieval() {
    for query in [
        "你好",
        "您好！",
        " hello ",
        "Hi?",
        "谢谢",
        "你是谁",
        "在吗～",
    ] {
        let reply = conversational_query_reply(query).expect("问候语应直接返回对话答复");
        assert!(reply.contains("最多返回 10 个"));
    }
    assert!(conversational_query_reply("找一个 Rust 向量数据库").is_none());
}
