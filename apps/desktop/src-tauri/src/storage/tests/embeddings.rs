use super::super::{RepositoryAiDocumentInput, StoredRepositoryEmbedding};
use super::{connection, seed_account, seed_repository, temp_storage, AppStorage};
use crate::github::ReadmeDocument;

fn replace_test_repository_embedding(storage: &AppStorage, source_hash: &str) {
    let record = StoredRepositoryEmbedding {
        account_id: "1001".to_owned(),
        repo_id: "1001:1".to_owned(),
        source_hash: source_hash.to_owned(),
        model: "embedding-test".to_owned(),
        vector: vec![1.0, 0.0],
    };
    storage
        .replace_repository_embeddings("1001", "embedding-test", 2, "v-test", &[record])
        .expect("写入测试向量");
}

fn test_repository_embedding_count(storage: &AppStorage) -> usize {
    storage
        .get_repository_embedding_state("1001", "embedding-test", 2, "v-test")
        .expect("读取测试向量状态")
        .count
}

#[test]
fn repository_embedding_bucket_replacement_is_idempotent_and_readable() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES ('1001:1', '1001', 'owner', 'repo', 'owner/repo', 'Vector repository', 'Rust', '[]', 'https://github.com/owner/repo', 10, 1, '2026-01-01T00:00:00Z');
"#,
        )
        .expect("写入向量持久化测试数据");
    let first = StoredRepositoryEmbedding {
        account_id: "1001".to_owned(),
        repo_id: "1001:1".to_owned(),
        source_hash: "hash-1".to_owned(),
        model: "embedding-test".to_owned(),
        vector: vec![1.0, 0.0],
    };
    storage
        .replace_repository_embeddings(
            "1001",
            "embedding-test",
            2,
            "v-test",
            std::slice::from_ref(&first),
        )
        .expect("首次保存向量");
    let updated = StoredRepositoryEmbedding {
        source_hash: "hash-2".to_owned(),
        vector: vec![0.0, 1.0],
        ..first
    };
    storage
        .replace_repository_embeddings(
            "1001",
            "embedding-test",
            2,
            "v-test",
            std::slice::from_ref(&updated),
        )
        .expect("相同仓库向量应幂等更新");

    let records = storage
        .list_stored_repository_embeddings("1001", "embedding-test", 2, "v-test")
        .expect("应能读取保存的向量");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].source_hash, "hash-2");
    assert_eq!(records[0].vector, vec![0.0, 1.0]);
    assert_eq!(
        storage
            .get_repository_embedding_state("1001", "embedding-test", 2, "v-test")
            .expect("应能读取当前账号的向量状态")
            .count,
        1
    );
}

#[test]
fn vector_candidate_hash_is_independent_of_category_order() {
    let (_scratch, storage) = temp_storage();
    let db = connection(&storage);
    seed_account(&db, "1001");
    seed_repository(
        &db,
        "1001:1",
        "1001",
        "owner/repo",
        Some("Vector repository"),
        Some("Rust"),
        "2026-01-01",
    );
    db.execute_batch(r#"
UPDATE repositories SET topics_json = '["vector","database"]' WHERE id = '1001:1';
INSERT INTO repo_readmes (repo_id, raw_markdown, content_hash, source_path, fetched_at)
VALUES ('1001:1', 'README', 'hash-readme', 'README.md', '2026-01-01');
INSERT INTO repo_ai_documents (repo_id, summary_zh, keywords_json, suggested_tags_json, model, prompt_version, source_hash, generated_at)
VALUES ('1001:1', '向量仓库', '["检索","索引"]', '["工具","数据库"]', 'test', 'v1', 'hash-readme', '2026-01-01');
INSERT INTO tags (id, account_id, name) VALUES ('t1','1001','本地'), ('t2','1001','收藏');
INSERT INTO repo_tags (repo_id, tag_id) VALUES ('1001:1','t1'), ('1001:1','t2');
"#).unwrap();
    let candidate = || {
        let mut rows = storage
            .list_vector_index_candidates("1001", "embedding-test", 2, "v-test")
            .unwrap();
        assert_eq!(rows.len(), 1);
        rows.pop().unwrap()
    };
    let first = candidate();
    db.execute_batch(r#"
UPDATE repositories SET topics_json = '["database","vector"]' WHERE id = '1001:1';
UPDATE repo_ai_documents SET keywords_json = '["索引","检索"]', suggested_tags_json = '["数据库","工具"]' WHERE repo_id = '1001:1';
DELETE FROM repo_tags WHERE repo_id = '1001:1';
DELETE FROM tags WHERE account_id = '1001';
INSERT INTO tags (id, account_id, name) VALUES ('t1','1001','收藏'), ('t2','1001','本地');
INSERT INTO repo_tags (repo_id, tag_id) VALUES ('1001:1','t1'), ('1001:1','t2');
"#).unwrap();
    let reordered = candidate();
    for field in [
        "Topics：database、vector",
        "关键词：检索、索引",
        "建议标签：工具、数据库",
        "个人标签：收藏、本地",
    ] {
        assert!(
            first.knowledge_text.contains(field),
            "候选知识缺少规范化内容：{field}"
        );
    }
    assert!(!first.source_hash.is_empty());
    assert_eq!(first.knowledge_text, reordered.knowledge_text);
    assert_eq!(first.source_hash, reordered.source_hash);
}

#[test]
fn repository_knowledge_changes_invalidate_stored_embeddings() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
INSERT INTO repositories (id, account_id, owner, name, full_name, description, language, topics_json, html_url, stars_count, forks_count, starred_at)
VALUES ('1001:1', '1001', 'owner', 'repo', 'owner/repo', 'Vector repository', 'Rust', '[]', 'https://github.com/owner/repo', 10, 1, '2026-01-01T00:00:00Z');
"#,
        )
        .expect("写入向量失效测试数据");

    replace_test_repository_embedding(&storage, "metadata-1");
    connection(&storage)
        .execute_batch("UPDATE repositories SET description = description WHERE id = '1001:1';")
        .expect("写入未变化的仓库元数据");
    assert_eq!(test_repository_embedding_count(&storage), 1);
    connection(&storage)
        .execute_batch("UPDATE repositories SET description = 'Changed' WHERE id = '1001:1';")
        .expect("更新仓库元数据");
    assert_eq!(test_repository_embedding_count(&storage), 0);

    let readme = ReadmeDocument {
        repo_id: "1001:1".to_owned(),
        raw_markdown: "# Original".to_owned(),
        content_hash: "readme-1".to_owned(),
        source_path: "README.md".to_owned(),
        fetched_at: "2026-01-01T00:00:00Z".to_owned(),
    };
    replace_test_repository_embedding(&storage, "readme-1");
    storage.save_readme(&readme).expect("首次保存 README");
    assert_eq!(test_repository_embedding_count(&storage), 0);
    replace_test_repository_embedding(&storage, "readme-1");
    storage.save_readme(&readme).expect("重复保存 README");
    assert_eq!(test_repository_embedding_count(&storage), 1);
    let changed_readme = ReadmeDocument {
        raw_markdown: "# Changed".to_owned(),
        content_hash: "readme-2".to_owned(),
        ..readme
    };
    storage
        .save_readme(&changed_readme)
        .expect("保存更新后的 README");
    assert_eq!(test_repository_embedding_count(&storage), 0);

    let keywords = vec!["向量".to_owned()];
    let suggested_tags = vec!["数据库".to_owned()];
    replace_test_repository_embedding(&storage, "ai-1");
    storage
        .save_repository_ai_document(RepositoryAiDocumentInput {
            repository_id: "1001:1",
            summary_zh: "原摘要",
            readme_zh: None,
            keywords: &keywords,
            suggested_tags: &suggested_tags,
            model: "test-model",
            prompt_version: "v1",
            source_hash: "readme-2",
            input_tokens: 1,
            output_tokens: 1,
        })
        .expect("首次保存 AI 文档");
    assert_eq!(test_repository_embedding_count(&storage), 0);
    replace_test_repository_embedding(&storage, "ai-1");
    storage
        .save_repository_ai_document(RepositoryAiDocumentInput {
            repository_id: "1001:1",
            summary_zh: "更新摘要",
            readme_zh: None,
            keywords: &keywords,
            suggested_tags: &suggested_tags,
            model: "test-model",
            prompt_version: "v1",
            source_hash: "readme-2",
            input_tokens: 1,
            output_tokens: 1,
        })
        .expect("更新 AI 文档");
    assert_eq!(test_repository_embedding_count(&storage), 0);

    let tag = storage
        .create_tag("1001", "数据库", Some("#3b82f6"))
        .expect("创建标签");
    replace_test_repository_embedding(&storage, "tag-1");
    storage
        .set_repository_tags("1001:1", "1001", std::slice::from_ref(&tag.id))
        .expect("关联标签");
    assert_eq!(test_repository_embedding_count(&storage), 0);
    replace_test_repository_embedding(&storage, "tag-2");
    storage
        .update_tag("1001", &tag.id, "数据库", Some("#10b981"))
        .expect("只更新标签颜色");
    assert_eq!(test_repository_embedding_count(&storage), 1);
    storage
        .update_tag("1001", &tag.id, "向量数据库", Some("#10b981"))
        .expect("更新标签名称");
    assert_eq!(test_repository_embedding_count(&storage), 0);
    replace_test_repository_embedding(&storage, "tag-3");
    storage.delete_tag("1001", &tag.id).expect("删除标签");
    assert_eq!(test_repository_embedding_count(&storage), 0);

    let dirty = storage
        .list_dirty_embedding_repositories("1001", 10)
        .expect("知识变化应进入 Embedding 待处理队列");
    assert_eq!(dirty, vec!["1001:1"]);
    let dirty_count: i64 = connection(&storage)
        .query_row(
            "SELECT COUNT(*) FROM embedding_dirty_queue WHERE account_id = ?1",
            ["1001"],
            |row| row.get(0),
        )
        .expect("应能读取待处理队列行数");
    assert_eq!(dirty_count, 1);
    let claimed = storage
        .take_dirty_embedding_repositories("1001", 10)
        .expect("后台任务应能原子领取待处理仓库");
    assert_eq!(claimed, vec!["1001:1"]);
    assert!(storage
        .list_dirty_embedding_repositories("1001", 10)
        .expect("已领取仓库不应继续留在队列")
        .is_empty());
    storage
        .queue_dirty_embedding_repositories("1001", &claimed)
        .expect("处理失败时应能重新入队");
    let completed = storage
        .take_dirty_embedding_repositories("1001", 10)
        .expect("重试完成后应能再次领取待处理仓库");
    assert_eq!(completed, claimed);
    assert!(storage
        .list_dirty_embedding_repositories("1001", 10)
        .expect("应能读取已清理队列")
        .is_empty());
}
