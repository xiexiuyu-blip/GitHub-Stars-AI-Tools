use super::AI_SEARCH_CANDIDATE_LIMIT;
use crate::commands::ai_config::{
    embedding_storage_model, embedding_storage_version, hydrate_embedding_request_config,
};
use crate::storage::AppStorage;
use crate::{ai, embedding, vector_index};
use std::collections::HashMap;
use tauri::Manager;

pub(super) struct VectorSearchOutcome {
    pub(super) scores: HashMap<String, f64>,
    pub(super) strict_scores: HashMap<String, f64>,
    pub(super) error: Option<String>,
    pub(super) max_results: usize,
}

pub(super) fn build_vector_search_scores(
    app_handle: &tauri::AppHandle,
    storage: &AppStorage,
    account_id: &str,
    query: &str,
    embedding_config: Option<ai::EmbeddingRequestConfig>,
    allow_broad_candidates: bool,
) -> Result<VectorSearchOutcome, String> {
    let Some(config) = hydrate_embedding_request_config(app_handle, embedding_config)? else {
        return Ok(VectorSearchOutcome {
            scores: HashMap::new(),
            strict_scores: HashMap::new(),
            error: None,
            max_results: 8,
        });
    };
    let cache_dir = app_handle
        .path()
        .app_cache_dir()
        .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
    let service = embedding::EmbeddingService::new(config.clone(), cache_dir);
    service.prepare(&|_| {})?;
    let query_vector = service.embed_query(query)?;
    let storage_model = embedding_storage_model(&config);
    let storage_version = embedding_storage_version(&config);
    let index = vector_index::ZvecRepositoryIndex::from_app_handle(app_handle)?;
    let is_local = config
        .provider
        .trim()
        .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID);
    let request = vector_index::VectorSearchRequest {
        account_id: account_id.to_owned(),
        model: storage_model.clone(),
        vector: query_vector,
        limit: AI_SEARCH_CANDIDATE_LIMIT,
        min_score: vector_candidate_min_score(is_local, config.min_score, allow_broad_candidates),
    };
    let sqlite_state = storage.get_repository_embedding_state(
        account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    let zvec_count = index
        .count(account_id, &storage_model, config.dimensions)
        .ok();
    let zvec_fingerprint = index
        .bucket_fingerprint(account_id, &storage_model, config.dimensions)
        .ok()
        .flatten();
    let mut hits = index.search(&request);
    let should_restore = vector_index_needs_restore(
        hits.is_err(),
        zvec_count,
        sqlite_state.count,
        zvec_fingerprint.as_deref(),
        &sqlite_state.fingerprint,
    );
    if should_restore {
        if sqlite_state.count == 0 {
            index.replace_bucket(account_id, &storage_model, config.dimensions, &[])?;
            hits = Ok(Vec::new());
        } else {
            let stored = storage.list_stored_repository_embeddings(
                account_id,
                &storage_model,
                config.dimensions,
                &storage_version,
            )?;
            let records = stored
                .into_iter()
                .map(|record| vector_index::RepositoryVectorRecord {
                    account_id: record.account_id,
                    repo_id: record.repo_id,
                    source_hash: record.source_hash,
                    model: record.model,
                    vector: record.vector,
                })
                .collect::<Vec<_>>();
            index.replace_bucket(account_id, &storage_model, config.dimensions, &records)?;
            hits = index.search(&request);
        }
    }
    let hits = hits?;
    let scores = hits
        .into_iter()
        .map(|hit| {
            let score = if is_local {
                embedding::normalize_local_similarity(hit.score)
            } else {
                hit.score
            };
            (hit.repo_id, f64::from(score))
        })
        .collect::<HashMap<_, _>>();
    let strict_scores = scores
        .iter()
        .filter(|(_, score)| **score >= f64::from(config.min_score))
        .map(|(repo_id, score)| (repo_id.clone(), *score))
        .collect::<HashMap<_, _>>();
    let message = scores
        .is_empty()
        .then(|| "向量索引尚无达到阈值的候选，已使用严格关键词检索。".to_owned());
    Ok(VectorSearchOutcome {
        scores,
        strict_scores,
        error: message,
        max_results: config.max_results.clamp(1, 10),
    })
}

fn vector_candidate_min_score(
    is_local: bool,
    configured_min_score: f32,
    allow_broad_candidates: bool,
) -> f32 {
    if allow_broad_candidates && is_local {
        embedding::raw_local_similarity_threshold(0.0)
    } else if allow_broad_candidates {
        0.0
    } else if is_local {
        embedding::raw_local_similarity_threshold(configured_min_score)
    } else {
        configured_min_score
    }
}

fn vector_index_needs_restore(
    search_failed: bool,
    zvec_count: Option<usize>,
    sqlite_count: usize,
    zvec_fingerprint: Option<&str>,
    sqlite_fingerprint: &str,
) -> bool {
    search_failed
        || zvec_count != Some(sqlite_count)
        || zvec_fingerprint != Some(sqlite_fingerprint)
}

#[cfg(test)]
mod tests;
