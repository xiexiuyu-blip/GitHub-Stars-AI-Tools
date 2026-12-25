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

// 019 会在增删个人标签时删除所有版本的向量。只在纯标签写入的同一事务里
// 保留受影响的公开版本，既不复活旧索引，也不影响本机失效和 020 待处理队列。
pub(crate) fn with_private_tag_edit<T>(
    tx: &rusqlite::Transaction<'_>,
    account: &str,
    repository: Option<&str>,
    tag: Option<&str>,
    edit: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let version = crate::embedding::PUBLIC_TEXT_VERSION;
    let mut query = tx
        .prepare_cached(
            "SELECT e.repo_id,e.source_hash,e.model,e.dimensions,e.vector_json,e.generated_at
         FROM repo_embeddings e JOIN repositories r ON r.id=e.repo_id
         WHERE r.account_id=?1 AND e.source_kind='repository_knowledge' AND e.model_version=?4
           AND e.repo_id IN (SELECT ?2 UNION ALL SELECT repo_id FROM repo_tags WHERE tag_id=?3)",
        )
        .at("核对公开检索索引")?;
    let saved = query
        .query_map(params![account, repository, tag, version], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })
        .at("核对公开检索索引")?
        .collect::<rusqlite::Result<Vec<_>>>()
        .at("读取公开检索索引")?;
    let result = edit()?;
    if !saved.is_empty() {
        let mut restore=tx.prepare_cached(
            "INSERT INTO repo_embeddings(repo_id,source_kind,source_hash,model,model_version,dimensions,vector_json,generated_at)
             VALUES(?1,'repository_knowledge',?2,?3,?4,?5,?6,?7)
             ON CONFLICT(repo_id,source_kind,model,model_version) DO NOTHING"
        ).at("准备保留公开检索索引")?;
        for (id, hash, model, dims, vector, time) in saved {
            restore
                .execute(params![id, hash, model, version, dims, vector, time])
                .at("保留公开检索索引")?;
        }
    }
    Ok(result)
}
