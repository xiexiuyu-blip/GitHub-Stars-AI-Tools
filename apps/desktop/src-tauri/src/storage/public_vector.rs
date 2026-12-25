//! 远端只接收公开元数据和说明。使用独立摘要域，旧缓存永远不能复用到远端。
use super::*;
use sha2::{Digest, Sha256};
pub(super) fn candidate(row: VectorIndexCandidateRow) -> Result<VectorIndexCandidate, String> {
    let mut topics = parse_json_string_array(&row.topics_json, "无法读取主题")?;
    let mut keys = parse_optional_json_array(row.keywords_json.as_deref())?;
    topics.sort();
    keys.sort();
    let mut parts = vec![format!("仓库：{}", row.full_name)];
    for (label, value) in [
        ("描述", row.description),
        ("语言", row.language),
        ("Topics", Some(topics.join("、"))),
        ("中文说明", row.summary_zh),
        ("关键词", Some(keys.join("、"))),
    ] {
        if let Some(text) = value.filter(|v| !v.trim().is_empty()) {
            parts.push(format!("{label}：{text}"));
        }
    }
    let knowledge_text = parts.join("\n");
    let source_hash = format!(
        "{:x}",
        Sha256::new()
            .chain_update(crate::embedding::PUBLIC_TEXT_VERSION)
            .chain_update([0])
            .chain_update(&knowledge_text)
            .finalize()
    );
    Ok(VectorIndexCandidate {
        account_id: row.account_id,
        repo_id: row.repo_id,
        full_name: row.full_name,
        knowledge_text,
        source_hash,
        existing_source_hash: row.existing_source_hash,
    })
}
