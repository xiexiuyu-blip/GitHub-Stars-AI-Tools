use crate::commands::ai_config::{
    embedding_storage_model, embedding_storage_version, hydrate_embedding_request_config,
    load_saved_embedding_request_config,
};
use crate::commands::vector_build::{rebuild_vector_index_worker, RebuildVectorIndexRequest};
use crate::events::{emit_task_progress, TaskProgressEvent, EMBEDDING_RUNTIME_EVENT};
use crate::storage::AppStorage;
use crate::{ai, embedding, vector_index};
use serde::Deserialize;
use tauri::{Emitter, Manager};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TestEmbeddingConnectionRequest {
    embedding_config: ai::EmbeddingRequestConfig,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EmbeddingRuntimeRequest {
    account_id: String,
    embedding_config: Option<ai::EmbeddingRequestConfig>,
}

#[tauri::command]
pub(crate) async fn test_embedding_connection(
    app_handle: tauri::AppHandle,
    request: TestEmbeddingConnectionRequest,
) -> Result<ai::EmbeddingTestResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = hydrate_embedding_request_config(&app_handle, Some(request.embedding_config))?
            .ok_or_else(|| "向量检索尚未启用".to_owned())?;
        let cache_dir = app_handle
            .path()
            .app_cache_dir()
            .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
        let service = embedding::EmbeddingService::new(config, cache_dir);
        service.prepare(&|_| {})?;
        let vector = service.embed_query("GitHub Stars 本地知识库向量检索测试")?;
        Ok(ai::EmbeddingTestResult {
            model: service.descriptor().model,
            dimensions: vector.len(),
        })
    })
    .await
    .map_err(|error| format!("Embedding 配置测试执行失败：{error}"))?
}

fn local_embedding_config() -> ai::EmbeddingRequestConfig {
    ai::EmbeddingRequestConfig {
        enabled: true,
        provider: embedding::LOCAL_PROVIDER_ID.to_owned(),
        download_source: Some(embedding::LOCAL_DOWNLOAD_SOURCE_MODELSCOPE.to_owned()),
        api_key: String::new(),
        base_url: None,
        model: embedding::LOCAL_MODEL_ID.to_owned(),
        dimensions: embedding::LOCAL_DIMENSIONS,
        min_score: 0.80,
        max_results: 8,
    }
}

fn emit_embedding_runtime_status(
    app_handle: &tauri::AppHandle,
    account_id: &str,
    status: embedding::EmbeddingRuntimeStatus,
) -> embedding::EmbeddingRuntimeStatus {
    let status = embedding::set_runtime_status(account_id, status).unwrap_or_else(|_| {
        embedding::EmbeddingRuntimeStatus::local(account_id, "error", "Embedding 状态保存失败")
    });
    let _ = app_handle.emit(EMBEDDING_RUNTIME_EVENT, status.clone());
    status
}

pub(crate) fn read_local_runtime_status(
    app_handle: &tauri::AppHandle,
    account_id: &str,
    enabled: bool,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    if !enabled {
        let cache_dir = app_handle
            .path()
            .app_cache_dir()
            .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
        let model_ready = embedding::local_model_is_ready(&cache_dir);
        let message = if model_ready {
            "本地模型已下载，打开开关即可启用向量检索"
        } else {
            "本地模型尚未下载，启用时会先确认约 490 MB 下载"
        };
        let mut status = embedding::EmbeddingRuntimeStatus::local(account_id, "disabled", message);
        status.enabled = false;
        status.model_ready = model_ready;
        status.cache_bytes = embedding::local_cache_size(&cache_dir);
        return Ok(status);
    }
    let cache_dir = app_handle
        .path()
        .app_cache_dir()
        .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
    let config = local_embedding_config();
    let storage_model = embedding_storage_model(&config);
    let storage_version = embedding_storage_version(&config);
    let storage = AppStorage::from_app_handle(app_handle)?;
    let candidates = storage.list_vector_index_candidates(
        account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    let sqlite_state = storage.get_repository_embedding_state(
        account_id,
        &storage_model,
        config.dimensions,
        &storage_version,
    )?;
    let index = vector_index::ZvecRepositoryIndex::from_app_handle(app_handle)?;
    let zvec_count = index
        .count(account_id, &storage_model, config.dimensions)
        .unwrap_or(0);
    let zvec_fingerprint = index
        .bucket_fingerprint(account_id, &storage_model, config.dimensions)
        .ok()
        .flatten();
    let model_ready = embedding::local_model_is_ready(&cache_dir);
    let index_ready = embedding_snapshot_is_ready(
        candidates.len(),
        sqlite_state.count,
        zvec_count,
        zvec_fingerprint.as_deref(),
        &sqlite_state.fingerprint,
    );
    let ready = model_ready && index_ready;
    let state = if !model_ready {
        "missing"
    } else if ready {
        "ready"
    } else {
        "partial"
    };
    let message = match state {
        "missing" => "本地模型尚未下载，打开开关后即可准备".to_owned(),
        "ready" => format!("本地向量检索可用，共 {zvec_count} 个仓库"),
        _ if sqlite_state.count == 0 => "模型已准备，尚未生成仓库向量".to_owned(),
        _ => "本地向量索引需要增量恢复或重建".to_owned(),
    };
    let mut status = embedding::EmbeddingRuntimeStatus::local(account_id, state, message);
    status.model_ready = model_ready;
    status.cache_bytes = embedding::local_cache_size(&cache_dir);
    status.indexed_count = zvec_count;
    status.total_count = candidates.len();
    Ok(status)
}

fn embedding_snapshot_is_ready(
    candidate_count: usize,
    sqlite_count: usize,
    zvec_count: usize,
    zvec_fingerprint: Option<&str>,
    sqlite_fingerprint: &str,
) -> bool {
    sqlite_count == candidate_count
        && zvec_count == sqlite_count
        && zvec_fingerprint == Some(sqlite_fingerprint)
}

pub(crate) fn run_local_embedding_setup(
    app_handle: tauri::AppHandle,
    account_id: String,
    download_source: Option<String>,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    if account_id.trim().is_empty() {
        return Err("缺少 GitHub 账号编号，无法建立向量索引".to_owned());
    }
    let download_source = embedding::LocalModelDownloadSource::parse(download_source.as_deref())?;
    embedding::begin_runtime_job(&account_id)?;
    let result: Result<embedding::EmbeddingRuntimeStatus, String> = (|| {
        emit_embedding_runtime_status(
            &app_handle,
            &account_id,
            embedding::EmbeddingRuntimeStatus::local(
                &account_id,
                "downloading",
                format!(
                    "正在从 {} 下载本地 Embedding 模型",
                    download_source.display_name()
                ),
            ),
        );
        let cache_dir = app_handle
            .path()
            .app_cache_dir()
            .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
        let provider = embedding::local_provider();
        let stage_account = account_id.clone();
        provider.prepare_with_source(&cache_dir, download_source, &|stage| {
            let (state, message) = match stage {
                "verifying" => ("verifying", "正在校验本地模型工件"),
                "loading" => ("loading", "正在加载本地 Embedding 模型"),
                _ => (
                    "downloading",
                    if download_source == embedding::LocalModelDownloadSource::ModelScope {
                        "正在从 ModelScope 国内源下载本地模型"
                    } else {
                        "正在从 Hugging Face 官方源下载本地模型"
                    },
                ),
            };
            emit_embedding_runtime_status(
                &app_handle,
                &stage_account,
                embedding::EmbeddingRuntimeStatus::local(&stage_account, state, message),
            );
        })?;
        emit_embedding_runtime_status(
            &app_handle,
            &account_id,
            embedding::EmbeddingRuntimeStatus::local(
                &account_id,
                "indexing",
                "正在批量生成仓库向量并写入 zvec",
            ),
        );
        let storage = AppStorage::from_app_handle(&app_handle)?;
        let claimed_dirty_ids = storage.take_dirty_embedding_repositories(&account_id, 500)?;
        let summary = match rebuild_vector_index_worker(
            app_handle.clone(),
            RebuildVectorIndexRequest {
                confirm_remote: false,
                account_id: account_id.clone(),
                embedding_config: Some(local_embedding_config()),
            },
        ) {
            Ok(summary) => summary,
            Err(error) => {
                emit_task_progress(
                    &app_handle,
                    TaskProgressEvent::failed(
                        "rebuild-vector-index",
                        "vector-index",
                        error.clone(),
                    ),
                );
                storage.queue_dirty_embedding_repositories(&account_id, &claimed_dirty_ids)?;
                return Err(error);
            }
        };
        storage.queue_dirty_embedding_repositories(&account_id, &summary.failed_repository_ids)?;
        let mut status = read_local_runtime_status(&app_handle, &account_id, true)?;
        status.state = if summary.failed_count == 0 {
            "ready"
        } else {
            "partial"
        }
        .to_owned();
        status.failed_count = summary.failed_count;
        status.can_retry = summary.failed_count > 0;
        status.message = if summary.failed_count == 0 {
            format!("本地向量检索已就绪，共 {} 个仓库", summary.total_count)
        } else {
            format!("本地向量索引部分完成，{} 个仓库失败", summary.failed_count)
        };
        Ok(emit_embedding_runtime_status(
            &app_handle,
            &account_id,
            status,
        ))
    })();
    embedding::finish_runtime_job(&account_id);
    match result {
        Ok(status) => Ok(status),
        Err(error) => {
            let mut status = read_local_runtime_status(&app_handle, &account_id, true)
                .unwrap_or_else(|_| {
                    embedding::EmbeddingRuntimeStatus::local(&account_id, "error", error.clone())
                });
            status.enabled = true;
            status.state = "error".to_owned();
            status.message = error.clone();
            status.can_retry = true;
            emit_embedding_runtime_status(&app_handle, &account_id, status);
            Err(error)
        }
    }
}

#[tauri::command]
pub(crate) async fn get_embedding_runtime_status(
    app_handle: tauri::AppHandle,
    request: EmbeddingRuntimeRequest,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = request
            .embedding_config
            .or(load_saved_embedding_request_config(&app_handle)?)
            .unwrap_or_else(local_embedding_config);
        if let Some(status) = embedding::runtime_status(&request.account_id) {
            let requested_local = config
                .provider
                .trim()
                .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID);
            let status_local = status.provider == embedding::LOCAL_PROVIDER_ID;
            let is_running = matches!(
                status.state.as_str(),
                "downloading" | "verifying" | "loading" | "indexing"
            );
            if is_running && status.enabled == config.enabled && requested_local == status_local {
                return Ok(status);
            }
        }
        if config
            .provider
            .trim()
            .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
        {
            read_local_runtime_status(&app_handle, &request.account_id, config.enabled)
        } else {
            let mut status = embedding::EmbeddingRuntimeStatus::local(
                &request.account_id,
                if config.enabled { "ready" } else { "disabled" },
                if config.enabled {
                    "远程 Embedding 配置已启用"
                } else {
                    "向量检索尚未启用"
                },
            );
            let profile = embedding::profile_for_config(&config);
            status.enabled = config.enabled;
            status.provider = profile.provider.clone();
            status.model = profile.model.clone();
            status.revision = Some(profile.revision.clone());
            status.profile_id = profile.profile_id();
            status.dimensions = profile.dimensions;
            Ok(status)
        }
    })
    .await
    .map_err(|error| format!("读取 Embedding 运行状态失败：{error}"))?
}

#[tauri::command]
pub(crate) async fn enable_local_embedding(
    app_handle: tauri::AppHandle,
    request: EmbeddingRuntimeRequest,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = request
            .embedding_config
            .or(load_saved_embedding_request_config(&app_handle)?)
            .unwrap_or_else(local_embedding_config);
        run_local_embedding_setup(app_handle, request.account_id, config.download_source)
    })
    .await
    .map_err(|error| format!("启用本地 Embedding 失败：{error}"))?
}

#[tauri::command]
pub(crate) async fn retry_embedding_setup(
    app_handle: tauri::AppHandle,
    request: EmbeddingRuntimeRequest,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    enable_local_embedding(app_handle, request).await
}

#[tauri::command]
pub(crate) fn disable_embedding_runtime(
    app_handle: tauri::AppHandle,
    request: EmbeddingRuntimeRequest,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    embedding::local_provider().unload()?;
    let mut status = embedding::EmbeddingRuntimeStatus::local(
        &request.account_id,
        "disabled",
        "向量检索已关闭，当前使用关键词检索",
    );
    status.enabled = false;
    Ok(emit_embedding_runtime_status(
        &app_handle,
        &request.account_id,
        status,
    ))
}

#[tauri::command]
pub(crate) fn delete_local_embedding_model(
    app_handle: tauri::AppHandle,
    request: EmbeddingRuntimeRequest,
) -> Result<embedding::EmbeddingRuntimeStatus, String> {
    if embedding::runtime_job_is_running() {
        return Err("本地 Embedding 正在准备，请等待完成后再删除模型".to_owned());
    }
    let saved_enabled = load_saved_embedding_request_config(&app_handle)?.is_some_and(|config| {
        config.enabled
            && config
                .provider
                .trim()
                .eq_ignore_ascii_case(embedding::LOCAL_PROVIDER_ID)
    });
    if saved_enabled
        || embedding::runtime_status(&request.account_id).is_some_and(|status| status.enabled)
    {
        return Err("请先关闭向量检索，再删除本地模型".to_owned());
    }
    let cache_dir = app_handle
        .path()
        .app_cache_dir()
        .map_err(|error| format!("无法定位模型缓存目录：{error}"))?;
    embedding::delete_local_model(&cache_dir)?;
    let mut status = embedding::EmbeddingRuntimeStatus::local(
        &request.account_id,
        "missing",
        "本地模型已删除，重新启用时会再次下载",
    );
    status.enabled = false;
    Ok(emit_embedding_runtime_status(
        &app_handle,
        &request.account_id,
        status,
    ))
}

#[cfg(test)]
mod tests;
