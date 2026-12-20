//! ranking commands.
use crate::*;

#[tauri::command]
pub(crate) async fn list_github_rankings(
    app_handle: tauri::AppHandle,
    request: ListGithubRankingsRequest,
) -> Result<RankingPage, String> {
    run_background_task("加载开源榜单", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let page = request.page.unwrap_or(1).max(1);
        let limit = request.limit.unwrap_or(20).clamp(1, 50);
        let language = request
            .language
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let cache_key = format!(
            "{}:{}:{}:{}:{}",
            request.account_id,
            request.kind.trim(),
            language.unwrap_or("all"),
            page,
            limit,
        );
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let cached = storage.get_github_ranking_cache(&cache_key)?;
        let starred_full_names = storage.list_active_repository_full_names(&request.account_id)?;

        if !request.force_refresh.unwrap_or(false) {
            if let Some(cache) = cached.as_ref() {
                if ranking_query::is_ranking_cache_fresh(cache.fetched_at, now) {
                    return parse_cached_ranking_page(cache, false, &starred_full_names);
                }
            }
        }

        let thirty_days_ago = (time::OffsetDateTime::now_utc() - time::Duration::days(30))
            .date()
            .to_string();
        let ninety_days_ago = (time::OffsetDateTime::now_utc() - time::Duration::days(90))
            .date()
            .to_string();
        let one_year_ago = (time::OffsetDateTime::now_utc() - time::Duration::days(365))
            .date()
            .to_string();
        let query = ranking_query::build_global_ranking_query(
            request.kind.trim(),
            language,
            ranking_query::RankingDateThresholds {
                thirty_days_ago: &thirty_days_ago,
                ninety_days_ago: &ninety_days_ago,
                one_year_ago: &one_year_ago,
            },
        )?;
        let token = auth::require_github_token()?;
        match github::search_repository_page(&token, &query, "stars", "desc", page, limit) {
            Ok(result) => {
                let accessible_total = result.total_count.min(1_000);
                let response = RankingPage {
                    kind: request.kind.trim().to_owned(),
                    items: result
                        .items
                        .into_iter()
                        .map(|repository| RankingItem {
                            is_starred: starred_full_names.contains(&repository.full_name),
                            full_name: repository.full_name,
                            description: repository.description,
                            language: repository.language,
                            topics: repository.topics,
                            html_url: repository.html_url,
                            stars_count: repository.stars_count,
                            forks_count: repository.forks_count,
                            pushed_at: repository.pushed_at,
                            starred_at: None,
                        })
                        .collect(),
                    total_count: accessible_total,
                    page,
                    limit,
                    has_more: page.saturating_mul(limit) < accessible_total,
                    generated_at: current_ranking_timestamp()?,
                    is_stale: false,
                    from_cache: false,
                };
                let payload_json = serde_json::to_string(&response)
                    .map_err(|error| format!("GitHub 排行榜缓存序列化失败：{error}"))?;
                storage.save_github_ranking_cache(&cache_key, &payload_json, now)?;
                Ok(response)
            }
            Err(error) => match cached.as_ref() {
                Some(cache) => parse_cached_ranking_page(cache, true, &starred_full_names),
                None => Err(error),
            },
        }
    })
    .await
}

#[tauri::command]
pub(crate) fn list_personal_rankings(
    app_handle: tauri::AppHandle,
    request: ListPersonalRankingsRequest,
) -> Result<RankingPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let page = request.page.unwrap_or(1).max(1);
    let limit = request.limit.unwrap_or(20).clamp(1, 50);
    let repository_page = storage.list_personal_ranking_page(
        limit,
        (page - 1).saturating_mul(limit),
        &request.account_id,
        request.language.as_deref(),
        request.kind.trim(),
    )?;
    let total_count = repository_page.total_count;

    Ok(RankingPage {
        kind: request.kind.trim().to_owned(),
        items: repository_page
            .items
            .into_iter()
            .map(|repository| RankingItem {
                full_name: repository.full_name,
                description: repository.description,
                language: repository.language,
                topics: repository.topics,
                html_url: repository.html_url,
                stars_count: repository.stars_count,
                forks_count: repository.forks_count,
                pushed_at: repository.pushed_at,
                starred_at: Some(repository.starred_at),
                is_starred: true,
            })
            .collect(),
        total_count,
        page,
        limit,
        has_more: page.saturating_mul(limit) < total_count,
        generated_at: current_ranking_timestamp()?,
        is_stale: false,
        from_cache: false,
    })
}

#[tauri::command]
pub(crate) async fn fetch_github_ranking_readme(
    app_handle: tauri::AppHandle,
    request: FetchGithubRankingReadmeRequest,
) -> Result<GithubRecommendationReadme, String> {
    run_background_task("读取排行榜项目介绍", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let full_name = request.full_name.trim().to_owned();
        if let Some(readme) =
            storage.get_github_recommendation_readme(&request.account_id, &full_name)?
        {
            return github_recommendation_readme_response(
                &storage,
                &request.account_id,
                &full_name,
                readme,
                true,
            );
        }

        let token = auth::require_github_token()?;
        let readme = github::fetch_readme(&token, &full_name, &full_name)?
            .ok_or_else(|| format!("{full_name} 暂未提供 README"))?;
        storage.save_github_recommendation_readme(&request.account_id, &full_name, &readme)?;
        github_recommendation_readme_response(
            &storage,
            &request.account_id,
            &full_name,
            readme,
            false,
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn star_github_ranking_repository(
    app_handle: tauri::AppHandle,
    request: StarGithubRankingRepositoryRequest,
) -> Result<RankingStarResult, String> {
    run_background_task("加入 GitHub Stars", move || {
        let token = auth::require_github_token()?;
        let user = auth::verify_github_token(&token)?;
        if request.account_id != user.id.to_string() {
            return Err("当前 GitHub 账号与排行榜所属账号不一致，请重新连接后再操作。".to_owned());
        }
        let full_name = request.full_name.trim().to_owned();
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let lock = github::star_reconciliation_lock(storage.database_path(), &request.account_id)?;
        let _guard = lock.lock().map_err(|_| "收藏同步暂不可用".to_owned())?;
        github::star_repository(&token, &full_name)?;
        Ok(RankingStarResult {
            full_name,
            is_starred: true,
        })
    })
    .await
}

pub(crate) fn parse_cached_ranking_page(
    cache: &storage::GithubRankingCacheEntry,
    is_stale: bool,
    starred_full_names: &HashSet<String>,
) -> Result<RankingPage, String> {
    let mut response = serde_json::from_str::<RankingPage>(&cache.payload_json)
        .map_err(|error| format!("GitHub 排行榜缓存内容解析失败：{error}"))?;
    response.from_cache = true;
    response.is_stale = is_stale;
    for repository in &mut response.items {
        repository.is_starred = starred_full_names.contains(&repository.full_name);
    }
    Ok(response)
}

pub(crate) fn current_ranking_timestamp() -> Result<String, String> {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|error| format!("排行榜生成时间格式化失败：{error}"))
}

#[tauri::command]
pub(crate) async fn recommend_github_repositories(
    app_handle: tauri::AppHandle,
    request: RecommendGithubRepositoriesRequest,
) -> Result<GithubRecommendationResponse, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "GitHub 相似项目发现",
        progress_handle,
        "recommend-github-repositories",
        "ai",
        move || recommend_github_repositories_worker(app_handle, request),
    )
    .await
}

#[tauri::command]
pub(crate) fn list_github_recommendation_candidates(
    app_handle: tauri::AppHandle,
    request: ListGithubRecommendationCandidatesRequest,
) -> Result<GithubRecommendationPage, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let candidates = storage.list_github_recommendation_candidates(
        &request.account_id,
        request.status.as_deref(),
        request.category.as_deref(),
        request.limit.unwrap_or(12),
        request.offset.unwrap_or(0),
    )?;

    Ok(GithubRecommendationPage {
        rationale_zh: candidates.rationale_zh,
        queries: candidates.queries,
        results: candidates.repositories,
        total_count: candidates.total_count,
        limit: candidates.limit,
        offset: candidates.offset,
        categories: candidates.categories,
    })
}

#[tauri::command]
pub(crate) fn update_github_recommendation_candidate_status(
    app_handle: tauri::AppHandle,
    request: UpdateGithubRecommendationCandidateRequest,
) -> Result<storage::GithubRecommendationCandidateState, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    storage.update_github_recommendation_candidate_status(
        &request.account_id,
        &request.full_name,
        &request.status,
    )
}

#[tauri::command]
pub(crate) async fn fetch_github_recommendation_readme(
    app_handle: tauri::AppHandle,
    request: FetchGithubRecommendationReadmeRequest,
) -> Result<GithubRecommendationReadme, String> {
    run_background_task("读取推荐项目介绍", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let full_name = request.full_name.trim().to_owned();
        ensure_github_recommendation_candidate(&storage, &request.account_id, &full_name)?;

        if !request.force_refresh.unwrap_or(false) {
            if let Some(readme) =
                storage.get_github_recommendation_readme(&request.account_id, &full_name)?
            {
                return github_recommendation_readme_response(
                    &storage,
                    &request.account_id,
                    &full_name,
                    readme,
                    true,
                );
            }
        }

        let token = auth::require_github_token()?;
        let readme = github::fetch_readme(&token, &full_name, &full_name)?
            .ok_or_else(|| format!("{full_name} 暂未提供 README"))?;
        storage.save_github_recommendation_readme(&request.account_id, &full_name, &readme)?;
        github_recommendation_readme_response(
            &storage,
            &request.account_id,
            &full_name,
            readme,
            false,
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn translate_github_recommendation_readme(
    app_handle: tauri::AppHandle,
    request: TranslateGithubRecommendationReadmeRequest,
) -> Result<ai::AiReadmeTranslation, String> {
    run_background_task("翻译推荐项目介绍", move || {
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let full_name = request.full_name.trim().to_owned();
        ensure_github_recommendation_candidate(&storage, &request.account_id, &full_name)?;
        let readme = storage
            .get_github_recommendation_readme(&request.account_id, &full_name)?
            .ok_or_else(|| "请先加载项目 README，再生成中文翻译。".to_owned())?;
        if !request.force_refresh.unwrap_or(false) {
            if let Some(translation) = storage.get_github_recommendation_translation(
                &request.account_id,
                &full_name,
                &readme.content_hash,
            )? {
                return Ok(cached_github_translation_response(translation));
            }
        }

        let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
        let translation = ai::translate_readme(&ai_config, &full_name, &readme.raw_markdown)?;
        storage.save_github_recommendation_translation(
            &request.account_id,
            &full_name,
            &readme.content_hash,
            &translation.markdown_zh,
            &translation.model,
            translation.input_tokens,
            translation.output_tokens,
            translation.source_char_count,
            translation.translated_char_count,
            translation.is_truncated,
        )?;
        Ok(translation)
    })
    .await
}

pub(crate) fn ensure_github_recommendation_candidate(
    storage: &AppStorage,
    account_id: &str,
    full_name: &str,
) -> Result<(), String> {
    let candidate_exists = storage
        .list_github_recommendation_candidate_states(account_id, &[full_name.to_owned()])?
        .contains_key(full_name);
    if candidate_exists {
        Ok(())
    } else {
        Err("推荐候选项目不存在，请刷新发现列表后重试。".to_owned())
    }
}

pub(crate) fn github_recommendation_readme_response(
    storage: &AppStorage,
    account_id: &str,
    full_name: &str,
    readme: github::ReadmeDocument,
    from_cache: bool,
) -> Result<GithubRecommendationReadme, String> {
    let translation = storage
        .get_github_recommendation_translation(account_id, full_name, &readme.content_hash)?
        .map(cached_github_translation_response);
    Ok(GithubRecommendationReadme {
        full_name: full_name.to_owned(),
        raw_markdown: readme.raw_markdown,
        source_path: readme.source_path,
        fetched_at: readme.fetched_at,
        from_cache,
        translation,
    })
}

pub(crate) fn cached_github_translation_response(
    translation: storage::GithubRecommendationCachedTranslation,
) -> ai::AiReadmeTranslation {
    ai::AiReadmeTranslation {
        markdown_zh: translation.markdown_zh,
        model: translation.model,
        input_tokens: translation.input_tokens,
        output_tokens: translation.output_tokens,
        source_char_count: translation.source_char_count,
        translated_char_count: translation.translated_char_count,
        is_truncated: translation.is_truncated,
    }
}

#[tauri::command]
pub(crate) async fn star_github_recommendation_candidate(
    app_handle: tauri::AppHandle,
    request: StarGithubRecommendationCandidateRequest,
) -> Result<storage::GithubRecommendationCandidateState, String> {
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "加入 GitHub Stars",
        progress_handle,
        "star-github-recommendation-candidate",
        "sync",
        move || star_github_recommendation_candidate_worker(app_handle, request),
    )
    .await
}

pub(crate) fn star_github_recommendation_candidate_worker(
    app_handle: tauri::AppHandle,
    request: StarGithubRecommendationCandidateRequest,
) -> Result<storage::GithubRecommendationCandidateState, String> {
    let token = auth::require_github_token()?;
    let user = auth::verify_github_token(&token)?;
    let account_id = user.id.to_string();
    if request.account_id != account_id {
        return Err(
            "当前 GitHub 账号与候选项目所属账号不一致，请重新连接账号后再操作。".to_owned(),
        );
    }

    let storage = AppStorage::from_app_handle(&app_handle)?;
    let full_name = request.full_name.trim().to_owned();
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "star-github-recommendation-candidate",
            "sync",
            "github-star",
            0,
            2,
            format!("正在确认推荐候选 {}", full_name),
            Some(full_name.clone()),
        ),
    );
    let candidate = storage
        .list_github_recommendation_candidate_states(&account_id, std::slice::from_ref(&full_name))?
        .remove(&full_name)
        .ok_or_else(|| "推荐候选项目不存在，请重新发现后再操作。".to_owned())?;

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "star-github-recommendation-candidate",
            "sync",
            "github-star",
            1,
            2,
            format!("正在加入 {} 到 GitHub Stars", candidate.full_name),
            Some(candidate.full_name.clone()),
        ),
    );
    let lock = github::star_reconciliation_lock(storage.database_path(), &account_id)?;
    let _guard = lock.lock().map_err(|_| "收藏同步暂不可用".to_owned())?;
    github::star_repository(&token, &full_name)?;
    let next_candidate = storage.update_github_recommendation_candidate_status(
        &account_id,
        &candidate.full_name,
        "starred",
    )?;
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::succeeded(
            "star-github-recommendation-candidate",
            "sync",
            2,
            2,
            format!("{} 已加入 GitHub Stars", candidate.full_name),
        ),
    );

    Ok(next_candidate)
}

pub(crate) fn recommend_github_repositories_worker(
    app_handle: tauri::AppHandle,
    request: RecommendGithubRepositoriesRequest,
) -> Result<GithubRecommendationResponse, String> {
    let selected_repository_ids = normalize_recommendation_reference_ids(
        request.repository_ids,
        GITHUB_RECOMMENDATION_REFERENCE_LIMIT,
    );
    if selected_repository_ids.is_empty() {
        return Err("请先选择至少一个仓库".to_owned());
    }

    let token = auth::require_github_token()?;
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let ai_config = hydrate_ai_request_config(&app_handle, request.ai_config)?;
    let sources = storage
        .list_repository_tagging_sources_by_ids(&request.account_id, &selected_repository_ids)?;
    if sources.is_empty() {
        return Err("选中的仓库不存在或不属于当前账号".to_owned());
    }

    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "recommend-github-repositories",
            "ai",
            "plan",
            0,
            sources.len(),
            "正在根据选中仓库生成 GitHub 搜索策略",
            None,
        ),
    );

    let selected_full_names = sources
        .iter()
        .map(|source| source.full_name.clone())
        .collect::<HashSet<_>>();
    let existing_full_names = storage.list_active_repository_full_names(&request.account_id)?;
    let briefs = sources
        .into_iter()
        .map(|source| ai::AiTagRepositoryBrief {
            full_name: source.full_name,
            description: source.description,
            language: source.language,
            topics: source.topics,
            ai_summary: source.ai_summary,
            suggested_tags: source.suggested_tags,
            stars_count: source.stars_count,
        })
        .collect::<Vec<_>>();
    let plan = ai::plan_github_recommendations(&ai_config, &briefs)?;
    let limit = request.limit.unwrap_or(12).clamp(1, 30);
    let per_query = ((limit + plan.queries.len()).max(6) / plan.queries.len()).clamp(5, 10);
    let mut seen_full_names = HashSet::new();
    let mut results = Vec::new();
    let mut search_failures = Vec::new();

    for (index, query) in plan.queries.iter().enumerate() {
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "recommend-github-repositories",
                "ai",
                "github-search",
                index + 1,
                plan.queries.len(),
                format!("正在搜索 GitHub：{query}"),
                None,
            ),
        );

        let repositories = match github::search_repositories(&token, query, per_query) {
            Ok(repositories) => repositories,
            Err(error) => {
                search_failures.push(GithubRecommendationSearchFailure {
                    query: query.clone(),
                    error,
                });
                continue;
            }
        };

        for repository in repositories {
            if selected_full_names.contains(&repository.full_name)
                || existing_full_names.contains(&repository.full_name)
                || !seen_full_names.insert(repository.full_name.clone())
            {
                continue;
            }

            results.push(repository);
            if results.len() >= limit {
                break;
            }
        }

        if results.len() >= limit {
            break;
        }
    }

    if results.is_empty() && search_failures.len() == plan.queries.len() {
        return Err(format_recommendation_search_failure(&search_failures));
    }

    let candidate_states = storage.replace_github_recommendation_candidates(
        &request.account_id,
        &plan.rationale_zh,
        &plan.queries,
        &results,
    )?;
    for repository in &mut results {
        if let Some(candidate_state) = candidate_states.get(&repository.full_name) {
            repository.candidate_id = Some(candidate_state.id.clone());
            repository.candidate_status = Some(candidate_state.status.clone());
        }
    }

    let completion_message = if search_failures.is_empty() {
        format!("已找到 {} 个 GitHub 候选项目", results.len())
    } else {
        format!(
            "已找到 {} 个 GitHub 候选项目，{} 个搜索式暂未完成",
            results.len(),
            search_failures.len(),
        )
    };

    let completion_progress = build_github_recommendation_completion_progress(
        results.len(),
        limit,
        search_failures.len(),
        completion_message,
    );
    emit_task_progress(&app_handle, completion_progress);

    Ok(GithubRecommendationResponse {
        rationale_zh: plan.rationale_zh,
        queries: plan.queries,
        search_failures,
        results,
    })
}

pub(crate) fn format_recommendation_search_failure(
    search_failures: &[GithubRecommendationSearchFailure],
) -> String {
    let first_failure = search_failures
        .first()
        .map(|failure| format!("首个失败搜索式：{}，原因：{}", failure.query, failure.error))
        .unwrap_or_else(|| "没有返回可用候选项目。".to_owned());

    format!(
        "GitHub 相似项目发现失败：所有 GitHub 搜索式都未完成。{first_failure} 请检查网络连接、GitHub Token 权限或稍后重试。"
    )
}

pub(crate) fn build_github_recommendation_completion_progress(
    result_count: usize,
    _limit: usize,
    search_failure_count: usize,
    message: impl Into<String>,
) -> TaskProgressEvent {
    let completed_count = result_count.max(1);
    let message = message.into();

    if search_failure_count > 0 {
        TaskProgressEvent::partial(
            "recommend-github-repositories",
            "ai",
            completed_count,
            completed_count,
            message,
        )
    } else {
        TaskProgressEvent::succeeded(
            "recommend-github-repositories",
            "ai",
            completed_count,
            completed_count,
            message,
        )
    }
}

pub(crate) fn normalize_recommendation_reference_ids(
    repository_ids: Vec<String>,
    limit: usize,
) -> Vec<String> {
    let mut seen_repository_ids = HashSet::new();
    let mut normalized_repository_ids = Vec::new();
    for repository_id in repository_ids {
        let repository_id = repository_id.trim().to_owned();
        if repository_id.is_empty() || !seen_repository_ids.insert(repository_id.clone()) {
            continue;
        }
        normalized_repository_ids.push(repository_id);
        if normalized_repository_ids.len() >= limit {
            break;
        }
    }

    normalized_repository_ids
}
