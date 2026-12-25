use crate::background::run_background_task_with_failure_progress;
use crate::commands::ai_config::{
    embedding_display_model, embedding_storage_model, embedding_storage_version,
    hydrate_embedding_request_config,
};
use crate::events::{emit_task_progress, TaskProgressEvent};
use crate::storage::AppStorage;
use crate::{ai, embedding, storage, vector_index};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::Manager;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RebuildVectorIndexRequest {
    pub(crate) account_id: String,
    pub(crate) embedding_config: Option<ai::EmbeddingRequestConfig>,
    #[serde(default)]
    pub(crate) confirm_remote: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VectorIndexStatusRequest {
    account_id: String,
    embedding_config: Option<ai::EmbeddingRequestConfig>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VectorIndexBuildSummary {
    pub(super) total_count: usize,
    indexed_count: usize,
    restored_count: usize,
    skipped_count: usize,
    pub(super) failed_count: usize,
    failures: Vec<String>,
    #[serde(skip_serializing)]
    pub(super) failed_repository_ids: Vec<String>,
}

enum VectorBuildState {
    Restored,
    Indexed,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VectorIndexStatusData {
    enabled: bool,
    model: Option<String>,
    dimensions: Option<usize>,
    sqlite_count: usize,
    zvec_count: usize,
    ready: bool,
    message: String,
}

#[tauri::command]
pub(crate) async fn rebuild_vector_index(
    app_handle: tauri::AppHandle,
    request: RebuildVectorIndexRequest,
) -> Result<VectorIndexBuildSummary, String> {
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let progress_handle = app_handle.clone();
    run_background_task_with_failure_progress(
        "重建向量索引",
        app_handle.clone(),
        "rebuild-vector-index",
        "vector-index",
        move || {
            let _db = storage.generation().enter()?;
            rebuild_vector_index_worker(progress_handle, request)
        },
    )
    .await
}

fn confirm_rebuild(provider: &str, confirmed: bool) -> Result<(), String> {
    if !provider
        .trim()
        .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
        && !confirmed
    {
        return Err("远端检索输入已更新。重建可能产生费用，请确认后再开始。".into());
    }
    Ok(())
}

#[test]
fn b2_remote_index_never_upgrades_on_an_implicit_request() {
    let old: RebuildVectorIndexRequest =
        serde_json::from_value(serde_json::json!({"accountId":"42"})).unwrap();
    assert!(!old.confirm_remote);
    assert!(confirm_rebuild("openai-compatible", old.confirm_remote).is_err());
    assert!(confirm_rebuild(embedding::LOCAL_PROVIDER_ID, old.confirm_remote).is_ok());
    let explicit: RebuildVectorIndexRequest =
        serde_json::from_value(serde_json::json!({"accountId":"42","confirmRemote":true})).unwrap();
    assert!(confirm_rebuild("openai-compatible", explicit.confirm_remote).is_ok());
}

pub(crate) fn rebuild_vector_index_worker(
    app_handle: tauri::AppHandle,
    request: RebuildVectorIndexRequest,
) -> Result<VectorIndexBuildSummary, String> {
    let config = hydrate_embedding_request_config(&app_handle, request.embedding_config)?
        .ok_or_else(|| "请先在设置中启用并配置向量检索".to_owned())?;
    confirm_rebuild(&config.provider, request.confirm_remote)?;
    let cache_dir = app_handle
        .path()
        .app_cache_dir()
        .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
    let service = embedding::EmbeddingService::new(config.clone(), cache_dir);
    service.prepare(&|_| {})?;
    let storage_model = embedding_storage_model(&config);
    let storage_version = embedding_storage_version(&config);
    let storage = AppStorage::from_app_handle(&app_handle)?;
    let candidates = storage.list_vector_index_candidates(
        &request.account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    let stored_embeddings = storage.list_stored_repository_embeddings(
        &request.account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    // 旧远端索引不参与新版本恢复。后台维护只构造本地模型，远端必须显式确认重建。
    let stored_by_repo = stored_embeddings
        .into_iter()
        .map(|record| (record.repo_id.clone(), record))
        .collect::<HashMap<_, _>>();
    let index = vector_index::ZvecRepositoryIndex::from_app_handle(&app_handle)?;
    let mut built_records = Vec::with_capacity(candidates.len());
    let mut summary = VectorIndexBuildSummary {
        total_count: candidates.len(),
        indexed_count: 0,
        restored_count: 0,
        skipped_count: 0,
        failed_count: 0,
        failures: Vec::new(),
        failed_repository_ids: Vec::new(),
    };
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "rebuild-vector-index",
            "vector-index",
            "embedding",
            0,
            summary.total_count.max(1),
            "正在生成并恢复仓库向量",
            None,
        ),
    );

    let mut pending_candidates = Vec::new();
    for candidate in candidates {
        let can_restore = candidate.existing_source_hash.as_deref()
            == Some(candidate.source_hash.as_str())
            || stored_by_repo
                .get(&candidate.repo_id)
                .is_some_and(|record| record.source_hash == candidate.source_hash);
        if can_restore {
            if let Some(stored) = stored_by_repo.get(&candidate.repo_id) {
                summary.restored_count += 1;
                built_records.push((
                    VectorBuildState::Restored,
                    candidate.full_name,
                    stored.clone(),
                ));
                continue;
            }
        }
        pending_candidates.push(candidate);
    }
    emit_task_progress(
        &app_handle,
        TaskProgressEvent::running(
            "rebuild-vector-index",
            "vector-index",
            "embedding",
            summary.restored_count,
            summary.total_count.max(1),
            format!(
                "已恢复 {} 个本地向量，准备批量生成 {} 个向量",
                summary.restored_count,
                pending_candidates.len()
            ),
            None,
        ),
    );

    let batch_size = if config
        .provider
        .trim()
        .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
    {
        embedding::LOCAL_BATCH_SIZE
    } else {
        1
    };
    for batch in pending_candidates.chunks(batch_size) {
        let texts = batch
            .iter()
            .map(|candidate| candidate.knowledge_text.clone())
            .collect::<Vec<_>>();
        match service.embed_passages(&texts) {
            Ok(vectors) if vectors.len() == batch.len() => {
                for (candidate, vector) in batch.iter().zip(vectors) {
                    summary.indexed_count += 1;
                    built_records.push((
                        VectorBuildState::Indexed,
                        candidate.full_name.clone(),
                        storage::StoredRepositoryEmbedding {
                            account_id: candidate.account_id.clone(),
                            repo_id: candidate.repo_id.clone(),
                            source_hash: candidate.source_hash.clone(),
                            model: storage_model.clone(),
                            vector,
                        },
                    ));
                }
            }
            Ok(_) => {
                summary.failed_count += batch.len();
                summary
                    .failed_repository_ids
                    .extend(batch.iter().map(|candidate| candidate.repo_id.clone()));
                if summary.failures.len() < 20 {
                    summary
                        .failures
                        .push("Embedding 批量返回数量不匹配".to_owned());
                }
            }
            Err(error) => {
                summary.failed_count += batch.len();
                summary
                    .failed_repository_ids
                    .extend(batch.iter().map(|candidate| candidate.repo_id.clone()));
                if summary.failures.len() < 20 {
                    summary
                        .failures
                        .push(format!("{}：{error}", batch[0].full_name));
                }
            }
        }
        emit_task_progress(
            &app_handle,
            TaskProgressEvent::running(
                "rebuild-vector-index",
                "vector-index",
                "embedding",
                summary.indexed_count + summary.restored_count + summary.failed_count,
                summary.total_count.max(1),
                format!(
                    "向量索引进度：新生成 {}，本地恢复 {}，失败 {}",
                    summary.indexed_count, summary.restored_count, summary.failed_count
                ),
                batch.first().map(|candidate| candidate.full_name.clone()),
            ),
        );
    }

    let mut vector_records = built_records
        .iter()
        .map(|(_, _, record)| record.clone())
        .collect::<Vec<_>>();
    storage.replace_repository_embeddings(
        &request.account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
        &vector_records,
    )?;
    let current_source_hashes = storage
        .list_vector_index_candidates(
            &request.account_id,
            &storage_model,
            config.dimensions,
            &storage_version,
        )?
        .into_iter()
        .map(|candidate| (candidate.repo_id, candidate.source_hash))
        .collect::<HashMap<_, _>>();
    built_records.retain(|(state, full_name, record)| {
        if current_source_hashes.get(&record.repo_id) == Some(&record.source_hash) {
            return true;
        }

        match state {
            VectorBuildState::Restored => summary.restored_count -= 1,
            VectorBuildState::Indexed => summary.indexed_count -= 1,
        }
        summary.failed_count += 1;
        summary.failed_repository_ids.push(record.repo_id.clone());
        if summary.failures.len() < 20 {
            summary
                .failures
                .push(format!("{full_name}：内容在重建期间发生变化，请重新重建"));
        }
        false
    });
    if built_records.len() != vector_records.len() {
        vector_records = built_records
            .iter()
            .map(|(_, _, record)| record.clone())
            .collect();
        storage.replace_repository_embeddings(
            &request.account_id,
            &storage_model,
            config.dimensions,
            &storage_version,
            &vector_records,
        )?;
    }
    let zvec_records = vector_records
        .into_iter()
        .map(|record| vector_index::RepositoryVectorRecord {
            account_id: record.account_id,
            repo_id: record.repo_id,
            source_hash: record.source_hash,
            model: record.model,
            vector: record.vector,
        })
        .collect::<Vec<_>>();
    index.replace_bucket(
        &request.account_id,
        &storage_model,
        config.dimensions,
        &zvec_records,
    )?;

    emit_task_progress(
        &app_handle,
        if summary.failed_count == 0 {
            TaskProgressEvent::succeeded(
                "rebuild-vector-index",
                "vector-index",
                summary.total_count,
                summary.total_count,
                format!(
                    "向量索引完成：新生成 {}，本地恢复 {}",
                    summary.indexed_count, summary.restored_count
                ),
            )
        } else {
            TaskProgressEvent::partial(
                "rebuild-vector-index",
                "vector-index",
                summary.total_count,
                summary.total_count,
                format!(
                    "向量索引部分完成：成功 {}，失败 {}",
                    summary.indexed_count + summary.restored_count,
                    summary.failed_count
                ),
            )
        },
    );
    Ok(summary)
}

#[tauri::command]
pub(crate) async fn get_vector_index_status(
    app_handle: tauri::AppHandle,
    request: VectorIndexStatusRequest,
) -> Result<VectorIndexStatusData, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(config) = hydrate_embedding_request_config(&app_handle, request.embedding_config)?
        else {
            return Ok(VectorIndexStatusData {
                enabled: false,
                model: None,
                dimensions: None,
                sqlite_count: 0,
                zvec_count: 0,
                ready: false,
                message: "向量检索尚未启用".to_owned(),
            });
        };
        let storage_model = embedding_storage_model(&config);
        let storage_version = embedding_storage_version(&config);
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let sqlite_state = storage.get_repository_embedding_state(
            &request.account_id,
            &storage_model,
            config.dimensions,
            &storage_version,
        )?;
        let index = vector_index::ZvecRepositoryIndex::from_app_handle(&app_handle)?;
        let zvec_count = index
            .count(&request.account_id, &storage_model, config.dimensions)
            .unwrap_or(0);
        let zvec_fingerprint = index
            .bucket_fingerprint(&request.account_id, &storage_model, config.dimensions)
            .ok()
            .flatten();
        let ready = sqlite_state.count > 0
            && zvec_count == sqlite_state.count
            && zvec_fingerprint.as_deref() == Some(sqlite_state.fingerprint.as_str());
        Ok(VectorIndexStatusData {
            enabled: true,
            model: Some(embedding_display_model(&config)),
            dimensions: Some(config.dimensions),
            sqlite_count: sqlite_state.count,
            zvec_count,
            ready,
            message: if ready {
                format!("向量索引可用，共 {zvec_count} 个仓库")
            } else if sqlite_state.count > 0 {
                "zvec 索引需要从 SQLite 恢复，请执行重建".to_owned()
            } else {
                "尚未生成仓库向量，请执行重建".to_owned()
            },
        })
    })
    .await
    .map_err(|error| format!("读取向量索引状态失败：{error}"))?
}
