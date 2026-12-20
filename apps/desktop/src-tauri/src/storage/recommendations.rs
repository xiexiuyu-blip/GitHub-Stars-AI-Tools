use super::*;

const RECOMMENDATION_CATEGORY_OPTIONS: &[(&str, &str)] = &[
    ("ai-agent", "AI 与 Agent"),
    ("desktop", "桌面应用"),
    ("web", "Web 与前端"),
    ("backend", "后端与 API"),
    ("data", "数据与数据库"),
    ("devops", "DevOps 与基础设施"),
    ("developer-tools", "开发工具"),
    ("learning", "学习与文档"),
    ("other", "其他"),
];

const UPSERT_CANDIDATE: &str = "
    INSERT INTO github_recommendation_candidates (
      id, account_id, full_name, description, language, topics_json, html_url,
      stars_count, forks_count, pushed_at, status, rationale_zh, queries_json, last_seen_at, updated_at
    ) VALUES (
      ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'new', ?11, ?12,
      strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    )
    ON CONFLICT(account_id, full_name) DO UPDATE SET
      description = excluded.description, language = excluded.language, topics_json = excluded.topics_json,
      html_url = excluded.html_url, stars_count = excluded.stars_count, forks_count = excluded.forks_count,
      pushed_at = excluded.pushed_at, rationale_zh = excluded.rationale_zh, queries_json = excluded.queries_json,
      last_seen_at = excluded.last_seen_at, updated_at = excluded.updated_at";

struct IncomingCandidate<'a> {
    repository: &'a GitHubRepositoryRecommendation,
    full_name: String,
    topics_json: String,
}

impl AppStorage {
    pub fn replace_github_recommendation_candidates(
        &self,
        account_id: &str,
        rationale_zh: &str,
        queries: &[String],
        repositories: &[GitHubRepositoryRecommendation],
    ) -> Result<HashMap<String, GithubRecommendationCandidateState>, String> {
        let queries_json = serde_json::to_string(queries)
            .map_err(|error| format!("GitHub 推荐搜索式序列化失败：{error}"))?;
        let mut incoming = Vec::with_capacity(repositories.len());
        for repository in repositories {
            incoming.push(IncomingCandidate {
                repository,
                full_name: normalize_required_text(
                    &repository.full_name,
                    "GitHub 推荐候选仓库名称不能为空",
                )?,
                topics_json: serde_json::to_string(&repository.topics)
                    .map_err(|error| format!("GitHub 推荐 Topics 序列化失败：{error}"))?,
            });
        }
        // 存储和淘汰按去空格后的名称；状态回执仍按调用方传入的原名精确匹配。
        let retained_names = names_json(
            incoming
                .iter()
                .map(|candidate| candidate.full_name.as_str()),
        )?;
        let requested_names = names_json(
            repositories
                .iter()
                .map(|repository| repository.full_name.as_str()),
        )?;

        self.write(|tx| {
            if !incoming.is_empty() {
                let mut upsert = tx
                    .prepare(UPSERT_CANDIDATE)
                    .at("准备写入 GitHub 推荐候选")?;
                for candidate in &incoming {
                    let repository = candidate.repository;
                    upsert
                        .execute(params![
                            local_id::LocalId::Candidate.next(tx)?,
                            account_id,
                            candidate.full_name,
                            repository.description,
                            repository.language,
                            candidate.topics_json,
                            repository.html_url,
                            repository.stars_count,
                            repository.forks_count,
                            repository.pushed_at,
                            rationale_zh,
                            queries_json,
                        ])
                        .at("写入 GitHub 推荐候选")?;
                }
            }
            // 文档也用于榜单，只有确实属于本账号已淘汰候选的文档才随批次删除。
            tx.execute(
                "DELETE FROM github_recommendation_documents
                 WHERE account_id = ?1 AND full_name IN (
                   SELECT full_name FROM github_recommendation_candidates
                   WHERE account_id = ?1 AND full_name NOT IN (SELECT value FROM json_each(?2))
                 )",
                params![account_id, retained_names],
            )
            .at("清理已淘汰推荐候选的 README")?;
            tx.execute(
                "DELETE FROM github_recommendation_candidates
                 WHERE account_id = ?1 AND full_name NOT IN (SELECT value FROM json_each(?2))",
                params![account_id, retained_names],
            )
            .at("清理已淘汰的推荐候选")?;
            if incoming.is_empty() {
                Ok(HashMap::new())
            } else {
                candidate_states(tx, account_id, &requested_names)
            }
        })
    }

    pub fn list_github_recommendation_candidate_states(
        &self,
        account_id: &str,
        full_names: &[String],
    ) -> Result<HashMap<String, GithubRecommendationCandidateState>, String> {
        if full_names.is_empty() {
            return Ok(HashMap::new());
        }
        let names = names_json(full_names.iter().map(String::as_str))?;
        self.read(|db| candidate_states(db, account_id, &names))
    }

    pub fn update_github_recommendation_candidate_status(
        &self,
        account_id: &str,
        full_name: &str,
        status: &str,
    ) -> Result<GithubRecommendationCandidateState, String> {
        let status = normalize_recommendation_candidate_status(status)?;
        let name = normalize_required_text(full_name, "GitHub 推荐候选仓库名称不能为空")?;
        self.write(|tx| {
            tx.execute(
                "UPDATE github_recommendation_candidates
                 SET status = ?3, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                 WHERE account_id = ?1 AND full_name = ?2",
                params![account_id, name, status],
            )
            .at("更新 GitHub 推荐候选状态")?;
            tx.query_row(
                "SELECT id, full_name, status FROM github_recommendation_candidates
                 WHERE account_id = ?1 AND full_name = ?2",
                params![account_id, name],
                candidate_state,
            )
            .optional()
            .at("读取 GitHub 推荐候选状态")?
            .ok_or_else(|| "推荐候选项目不存在，请重新发现后再操作。".to_owned())
        })
    }

    pub fn list_github_recommendation_candidates(
        &self,
        account_id: &str,
        status: Option<&str>,
        category: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<GithubRecommendationCandidateList, String> {
        let status = normalize_optional_text(status)
            .map(normalize_recommendation_candidate_status)
            .transpose()?;
        let category = normalize_optional_text(category)
            .map(normalize_recommendation_category)
            .transpose()?;
        let limit = limit.clamp(1, 50);
        let classified = classified_candidates_cte(status.is_some());
        let (counts, rows) = self.read(|db| {
            let counts = query_rows(
                db,
                &format!("{classified} SELECT candidate_category, COUNT(*) FROM classified GROUP BY candidate_category"),
                params![account_id, status],
                "读取 GitHub 推荐候选类型统计",
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, usize>(1)?)),
            )?
            .into_iter()
            .collect::<HashMap<_, _>>();
            let rows = query_rows(
                db,
                &format!(
                    "{classified}
                     SELECT id, full_name, description, language, topics_json, html_url, stars_count,
                            forks_count, pushed_at, status, updated_at, rationale_zh, queries_json, candidate_category
                     FROM classified
                     WHERE (?3 IS NULL OR candidate_category = ?3)
                     ORDER BY CASE status WHEN 'marked' THEN 0 WHEN 'new' THEN 1 WHEN 'starred' THEN 2 ELSE 3 END,
                              last_seen_at DESC, updated_at DESC
                     LIMIT ?4 OFFSET ?5"
                ),
                params![account_id, status, category, limit, offset],
                "读取 GitHub 推荐候选列表",
                candidate_detail,
            )?;
            Ok((counts, rows))
        })?;
        let total_count = match category {
            Some(category) => counts.get(category).copied().unwrap_or_default(),
            None => counts.values().sum(),
        };
        let categories = RECOMMENDATION_CATEGORY_OPTIONS
            .iter()
            .map(|&(value, label)| GithubRecommendationCategoryCount {
                value: value.to_owned(),
                label: label.to_owned(),
                count: counts.get(value).copied().unwrap_or_default(),
            })
            .collect();
        let mut rationale_zh = String::new();
        let mut queries = Vec::new();
        let mut seen_queries = HashSet::new();
        let mut repositories = Vec::with_capacity(rows.len());
        for row in rows {
            if rationale_zh.is_empty() {
                rationale_zh = row.rationale_zh.unwrap_or_default();
            }
            for query in
                parse_json_string_array(&row.queries_json, "SQLite GitHub 推荐搜索式解析失败")?
            {
                let query = query.trim();
                if !query.is_empty() && seen_queries.insert(query.to_owned()) {
                    queries.push(query.to_owned());
                }
            }
            repositories.push(GitHubRepositoryRecommendation {
                candidate_id: Some(row.id),
                candidate_status: Some(row.status),
                candidate_updated_at: Some(row.updated_at),
                candidate_category: Some(row.candidate_category),
                full_name: row.full_name,
                description: row.description,
                language: row.language,
                topics: parse_json_string_array(
                    &row.topics_json,
                    "SQLite GitHub 推荐 Topics 解析失败",
                )?,
                html_url: row.html_url,
                stars_count: row.stars_count,
                forks_count: row.forks_count,
                pushed_at: row.pushed_at,
            });
        }
        if rationale_zh.is_empty() && !repositories.is_empty() {
            rationale_zh = "已从本地恢复最近发现的 GitHub 相似项目。".to_owned();
        }
        Ok(GithubRecommendationCandidateList {
            rationale_zh,
            queries,
            repositories,
            total_count,
            limit,
            offset,
            categories,
        })
    }
}

fn names_json<'a>(names: impl Iterator<Item = &'a str>) -> Result<String, String> {
    serde_json::to_string(&names.collect::<Vec<_>>())
        .map_err(|error| format!("GitHub 推荐候选名称序列化失败：{error}"))
}

fn candidate_state(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<GithubRecommendationCandidateState> {
    Ok(GithubRecommendationCandidateState {
        id: row.get(0)?,
        full_name: row.get(1)?,
        status: row.get(2)?,
    })
}

fn candidate_states(
    db: &Connection,
    account_id: &str,
    names: &str,
) -> Result<HashMap<String, GithubRecommendationCandidateState>, String> {
    let states = query_rows(
        db,
        "SELECT id, full_name, status FROM github_recommendation_candidates
         WHERE account_id = ?1 AND full_name IN (SELECT value FROM json_each(?2))",
        params![account_id, names],
        "读取 GitHub 推荐候选状态",
        candidate_state,
    )?;
    Ok(states
        .into_iter()
        .map(|state| (state.full_name.clone(), state))
        .collect())
}

fn candidate_detail(row: &rusqlite::Row<'_>) -> rusqlite::Result<RecommendationCandidateDetailRow> {
    Ok(RecommendationCandidateDetailRow {
        id: row.get(0)?,
        full_name: row.get(1)?,
        description: row.get(2)?,
        language: row.get(3)?,
        topics_json: row.get(4)?,
        html_url: row.get(5)?,
        stars_count: row.get(6)?,
        forks_count: row.get(7)?,
        pushed_at: row.get(8)?,
        status: row.get(9)?,
        updated_at: row.get(10)?,
        rationale_zh: row.get(11)?,
        queries_json: row.get(12)?,
        candidate_category: row.get(13)?,
    })
}

fn normalize_recommendation_candidate_status(value: &str) -> Result<&'static str, String> {
    match value {
        "new" => Ok("new"),
        "marked" => Ok("marked"),
        "ignored" => Ok("ignored"),
        "starred" => Ok("starred"),
        _ => Err("推荐候选状态只能是 new、marked、ignored 或 starred".to_owned()),
    }
}

fn normalize_recommendation_category(value: &str) -> Result<&'static str, String> {
    RECOMMENDATION_CATEGORY_OPTIONS
        .iter()
        .find_map(|(category, _)| (*category == value).then_some(*category))
        .ok_or_else(|| "推荐候选类型无效，请重新选择。".to_owned())
}

fn classified_candidates_cte(filter_status: bool) -> String {
    // 有状态筛选时保留 (account_id, status) 等值条件，两条查询复用同一分类及参数位置。
    let status_filter = if filter_status {
        "c.status = ?2"
    } else {
        "?2 IS NULL"
    };
    format!(
        r#"WITH searchable AS (
             SELECT c.*, LOWER(' ' || COALESCE(c.full_name, '') || ' ' || COALESCE(c.description, '') ||
                               ' ' || COALESCE(c.language, '') || ' ' || COALESCE(c.topics_json, '') || ' ') AS words
             FROM github_recommendation_candidates c
             WHERE c.account_id = ?1 AND {status_filter}
           ), classified AS (
             SELECT searchable.*,
               CASE
                 WHEN words LIKE '%"ai"%' OR words LIKE '%"agent"%' OR words LIKE '%"llm"%'
                   OR words LIKE '%artificial-intelligence%' OR words LIKE '%machine-learning%'
                   OR words LIKE '%large language model%' OR words LIKE '%openai%' OR words LIKE '% ai %' THEN 'ai-agent'
                 WHEN words LIKE '%"desktop"%' OR words LIKE '%"tauri"%' OR words LIKE '%"electron"%'
                   OR words LIKE '%"macos"%' OR words LIKE '%"gtk"%' OR words LIKE '% desktop %' THEN 'desktop'
                 WHEN words LIKE '%"frontend"%' OR words LIKE '%"react"%' OR words LIKE '%"vue"%'
                   OR words LIKE '%"svelte"%' OR words LIKE '%"nextjs"%' OR words LIKE '%"browser"%'
                   OR words LIKE '% web interface%' OR words LIKE '% web app%' THEN 'web'
                 WHEN words LIKE '%"backend"%' OR words LIKE '%"api"%' OR words LIKE '%"server"%'
                   OR words LIKE '%"graphql"%' OR words LIKE '%microservice%' OR words LIKE '% api server%' THEN 'backend'
                 WHEN words LIKE '%"database"%' OR words LIKE '%"sql"%' OR words LIKE '%"analytics"%'
                   OR words LIKE '%data-engineering%' OR words LIKE '%vector database%' THEN 'data'
                 WHEN words LIKE '%"devops"%' OR words LIKE '%"kubernetes"%' OR words LIKE '%"docker"%'
                   OR words LIKE '%"terraform"%' OR words LIKE '%"infrastructure"%' OR words LIKE '%"ci-cd"%'
                   OR words LIKE '%deployment tool%' THEN 'devops'
                 WHEN words LIKE '%"developer-tools"%' OR words LIKE '%"cli"%' OR words LIKE '%"sdk"%'
                   OR words LIKE '%"editor"%' OR words LIKE '%"linter"%' OR words LIKE '%command line%'
                   OR words LIKE '%developer tool%' THEN 'developer-tools'
                 WHEN words LIKE '%"tutorial"%' OR words LIKE '%"documentation"%' OR words LIKE '%"awesome"%'
                   OR words LIKE '%"course"%' OR words LIKE '% learning %' OR words LIKE '% tutorial%' THEN 'learning'
                 ELSE 'other'
               END AS candidate_category
             FROM searchable
           )"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_state_read_rolls_back_the_whole_replacement() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        let path = dir.path().join("recommendations.sqlite3");
        crate::db::migrations::migrate_database(&path)?;
        let storage = AppStorage::for_test(path);
        let account = "fixture-account";
        storage.write(|tx| {
            tx.execute(
                "INSERT INTO github_accounts (id, login, token_ref) VALUES (?1, ?2, ?3)",
                params![account, "fixture", "test"],
            )
            .at("创建测试账号")?;
            Ok(())
        })?;
        let keep = GitHubRepositoryRecommendation {
            candidate_id: None,
            candidate_status: None,
            candidate_updated_at: None,
            candidate_category: None,
            full_name: "owner/O'Brien_%".to_owned(),
            description: None,
            language: None,
            topics: Vec::new(),
            html_url: String::new(),
            stars_count: 0,
            forks_count: 0,
            pushed_at: None,
        };
        let retired = GitHubRepositoryRecommendation {
            full_name: "owner/retired".to_owned(),
            ..keep.clone()
        };
        let initial = storage.replace_github_recommendation_candidates(
            account,
            "原批次",
            &[],
            &[keep.clone(), retired.clone()],
        )?;
        storage.update_github_recommendation_candidate_status(
            account,
            &keep.full_name,
            "marked",
        )?;
        storage.save_github_recommendation_readme(
            account,
            &retired.full_name,
            &ReadmeDocument {
                repo_id: retired.full_name.clone(),
                raw_markdown: "# 旧文档".to_owned(),
                content_hash: "hash".to_owned(),
                source_path: "README.md".to_owned(),
                fetched_at: "2026-01-01T00:00:00Z".to_owned(),
            },
        )?;
        // 写入和清理均能成功，只有最后将状态读回为 String 时才会失败。
        storage.write(|tx| {
            tx.execute_batch(
                "CREATE TRIGGER corrupt_retained_id AFTER DELETE ON github_recommendation_candidates
                 BEGIN
                   UPDATE github_recommendation_candidates SET id = zeroblob(1)
                   WHERE account_id = OLD.account_id;
                 END;",
            )
            .at("安装读回故障夹具")
        })?;

        let batch = std::slice::from_ref(&keep);
        let failure =
            storage.replace_github_recommendation_candidates(account, "新批次", &[], batch);
        assert!(matches!(failure, Err(error) if error.contains("读取 GitHub 推荐候选状态")));
        let page = storage.list_github_recommendation_candidates(account, None, None, 10, 0)?;
        assert_eq!(page.total_count, 2);
        assert_eq!(page.rationale_zh, "原批次");
        assert_eq!(
            page.repositories[0].candidate_status.as_deref(),
            Some("marked")
        );
        assert!(storage
            .get_github_recommendation_readme(account, &retired.full_name)?
            .is_some());

        storage.write(|tx| {
            tx.execute_batch("DROP TRIGGER corrupt_retained_id")
                .at("移除读回故障夹具")
        })?;
        let retried =
            storage.replace_github_recommendation_candidates(account, "新批次", &[], batch)?;
        assert_eq!(retried[&keep.full_name].id, initial[&keep.full_name].id);
        assert_eq!(retried[&keep.full_name].status, "marked");
        assert!(storage
            .get_github_recommendation_readme(account, &retired.full_name)?
            .is_none());
        Ok(())
    }
}
