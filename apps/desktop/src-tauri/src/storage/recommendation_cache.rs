use super::*;

impl AppStorage {
    pub fn get_github_ranking_cache(
        &self,
        cache_key: &str,
    ) -> Result<Option<GithubRankingCacheEntry>, String> {
        let key = normalize_required_text(cache_key, "GitHub 排行榜缓存键不能为空")?;
        self.read(|db| {
            db.query_row(
                "SELECT payload_json, fetched_at FROM github_ranking_cache WHERE cache_key = ?1",
                [&key],
                |row| {
                    Ok(GithubRankingCacheEntry {
                        payload_json: row.get(0)?,
                        fetched_at: row.get(1)?,
                    })
                },
            )
            .optional()
            .at("读取 GitHub 排行榜缓存")
        })
    }

    pub fn save_github_ranking_cache(
        &self,
        cache_key: &str,
        payload_json: &str,
        fetched_at: i64,
    ) -> Result<(), String> {
        let key = normalize_required_text(cache_key, "GitHub 排行榜缓存键不能为空")?;
        let payload = normalize_required_text(payload_json, "GitHub 排行榜缓存内容不能为空")?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO github_ranking_cache (cache_key, payload_json, fetched_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(cache_key) DO UPDATE SET
                   payload_json = excluded.payload_json, fetched_at = excluded.fetched_at",
                params![key, payload, fetched_at],
            )
            .at("保存 GitHub 排行榜缓存")?;
            Ok(())
        })
    }

    pub fn get_github_recommendation_readme(
        &self,
        account_id: &str,
        full_name: &str,
    ) -> Result<Option<ReadmeDocument>, String> {
        let name = normalize_required_text(full_name, "GitHub 推荐候选仓库名称不能为空")?;
        self.read(|db| {
            db.query_row(
                "SELECT raw_markdown, content_hash, source_path, fetched_at
                 FROM github_recommendation_documents WHERE account_id = ?1 AND full_name = ?2",
                params![account_id, name],
                |row| {
                    Ok(ReadmeDocument {
                        repo_id: name.clone(),
                        raw_markdown: row.get(0)?,
                        content_hash: row.get(1)?,
                        source_path: row.get(2)?,
                        fetched_at: row.get(3)?,
                    })
                },
            )
            .optional()
            .at("读取推荐 README 缓存")
        })
    }

    pub fn save_github_recommendation_readme(
        &self,
        account_id: &str,
        full_name: &str,
        readme: &ReadmeDocument,
    ) -> Result<(), String> {
        let name = normalize_required_text(full_name, "GitHub 推荐候选仓库名称不能为空")?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO github_recommendation_documents (
                   account_id, full_name, raw_markdown, content_hash, source_path, fetched_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
                 ON CONFLICT(account_id, full_name) DO UPDATE SET
                   raw_markdown = excluded.raw_markdown,
                   content_hash = excluded.content_hash,
                   source_path = excluded.source_path,
                   fetched_at = excluded.fetched_at,
                   translation_markdown_zh = CASE WHEN translation_source_hash = excluded.content_hash THEN translation_markdown_zh END,
                   translation_model = CASE WHEN translation_source_hash = excluded.content_hash THEN translation_model END,
                   translation_input_tokens = CASE WHEN translation_source_hash = excluded.content_hash THEN translation_input_tokens END,
                   translation_output_tokens = CASE WHEN translation_source_hash = excluded.content_hash THEN translation_output_tokens END,
                   translation_source_char_count = CASE WHEN translation_source_hash = excluded.content_hash THEN translation_source_char_count END,
                   translation_translated_char_count = CASE WHEN translation_source_hash = excluded.content_hash THEN translation_translated_char_count END,
                   translation_is_truncated = CASE WHEN translation_source_hash = excluded.content_hash THEN translation_is_truncated END,
                   translation_source_hash = CASE WHEN translation_source_hash = excluded.content_hash THEN translation_source_hash END,
                   translation_generated_at = CASE WHEN translation_source_hash = excluded.content_hash THEN translation_generated_at END,
                   updated_at = excluded.updated_at",
                params![
                    account_id,
                    name,
                    readme.raw_markdown,
                    readme.content_hash,
                    readme.source_path,
                    readme.fetched_at,
                ],
            )
            .at("保存推荐 README 缓存")?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn save_github_recommendation_translation(
        &self,
        account_id: &str,
        full_name: &str,
        source_hash: &str,
        markdown_zh: &str,
        model: &str,
        input_tokens: u64,
        output_tokens: u64,
        source_char_count: usize,
        translated_char_count: usize,
        is_truncated: bool,
    ) -> Result<(), String> {
        let name = normalize_required_text(full_name, "GitHub 推荐候选仓库名称不能为空")?;
        self.write(|tx| {
            tx.execute(
                "UPDATE github_recommendation_documents SET
                   translation_markdown_zh = ?4, translation_model = ?5,
                   translation_input_tokens = ?6, translation_output_tokens = ?7,
                   translation_source_char_count = ?8, translation_translated_char_count = ?9,
                   translation_is_truncated = ?10, translation_source_hash = ?3,
                   translation_generated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
                   updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                 WHERE account_id = ?1 AND full_name = ?2 AND content_hash = ?3",
                params![
                    account_id,
                    name,
                    source_hash,
                    markdown_zh,
                    model,
                    input_tokens,
                    output_tokens,
                    source_char_count,
                    translated_char_count,
                    is_truncated,
                ],
            )
            .at("保存推荐 README 翻译缓存")?;
            if cached_translation(tx, account_id, &name, source_hash)?.is_none() {
                return Err("项目 README 已更新，请重新打开项目介绍后再翻译。".to_owned());
            }
            Ok(())
        })
    }

    pub fn get_github_recommendation_translation(
        &self,
        account_id: &str,
        full_name: &str,
        source_hash: &str,
    ) -> Result<Option<GithubRecommendationCachedTranslation>, String> {
        let name = normalize_required_text(full_name, "GitHub 推荐候选仓库名称不能为空")?;
        self.read(|db| cached_translation(db, account_id, &name, source_hash))
    }
}

fn cached_translation(
    db: &Connection,
    account_id: &str,
    name: &str,
    source_hash: &str,
) -> Result<Option<GithubRecommendationCachedTranslation>, String> {
    db.query_row(
        "SELECT translation_markdown_zh, translation_model, translation_input_tokens,
                translation_output_tokens, translation_source_char_count,
                translation_translated_char_count, translation_is_truncated
         FROM github_recommendation_documents
         WHERE account_id = ?1 AND full_name = ?2 AND translation_source_hash = ?3
           AND translation_markdown_zh IS NOT NULL",
        params![account_id, name, source_hash],
        |row| {
            Ok(GithubRecommendationCachedTranslation {
                markdown_zh: row.get(0)?,
                model: row.get(1)?,
                input_tokens: row.get(2)?,
                output_tokens: row.get(3)?,
                source_char_count: row.get(4)?,
                translated_char_count: row.get(5)?,
                is_truncated: row.get::<_, u8>(6)? != 0,
            })
        },
    )
    .optional()
    .at("读取推荐 README 翻译缓存")
}
