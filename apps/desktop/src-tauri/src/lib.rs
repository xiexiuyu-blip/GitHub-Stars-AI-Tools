mod ai;
mod auth;
mod backup;
mod capture;
mod capture_source;
mod card_handler;
mod card_pipeline;
mod card_view;
mod commands;
mod community;
mod db;
mod dev_guard;
mod discover;
mod discover_feeds;
mod durable_followups;
mod embedding;
mod embedding_state;
mod github;
mod inbox_fetch;
mod inbox_identity;
mod inbox_view;
mod item_commands;
mod jobs;
mod library;
mod library_view;
mod local_api;
mod local_captures;
mod local_scan;
mod macos_notice;
mod mcp_setup;
mod pack_guard;
mod packs;
mod ranking_query;
mod rankings_live;
mod readme_follow;
mod repo_facts;
mod repository_snapshot;
mod scenarios;
mod solve;
mod solve_rerank;
mod spend_contract;
mod spend_guard;
mod spend_settlement;
mod storage;
#[cfg(test)]
mod test_scratch;
mod v2_ops;
mod vector_index;
mod web_fetch;

use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, OnceLock,
    },
    thread,
    time::Duration,
};
use storage::AppStorage;
use tauri::{Emitter, Manager};

const SYNC_SCENARIOS_CHANGED_EVENT: &str = "sync-scenarios-changed";
const TASK_PROGRESS_EVENT: &str = "task-progress";
const AI_STREAM_EVENT: &str = "ai-stream";
const APP_DISPLAY_NAME: &str = "Fox Stars Lab";
const APP_BUNDLE_NAME: &str = "Fox Stars Lab.app";
const APP_DMG_FILE_PATTERN: &str = "Fox-Stars-Lab_<version>.dmg";
const APP_REPOSITORY_URL: &str =
    "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/tree/fox-product-lab";
const APP_UPDATE_ENDPOINT: &str =
    "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases/latest/download/latest.json";
const EMBEDDING_RUNTIME_EVENT: &str = "embedding-runtime-status";
const README_FETCH_CONCURRENCY: usize = 6;
const GITHUB_RECOMMENDATION_REFERENCE_LIMIT: usize = 8;
const AI_SEARCH_CANDIDATE_LIMIT: usize = 30;
const AI_SEARCH_FINAL_LIMIT: usize = 10;
const DEFAULT_OPENAI_EMBEDDING_BASE_URL: &str = "https://api.openai.com/v1";
const EMBEDDING_API_KEY_ACCOUNT: &str = "embedding-api-key:openai-compatible";
const AI_API_KEY_PROVIDER_ACCOUNTS: &[&str] = &[
    "ai-api-key:openai",
    "ai-api-key:openai-compatible",
    "ai-api-key:anthropic",
];
const APP_SETTINGS_FILE: &str = "fox-stars-lab.settings.json";
const GITHUB_AUTH_STATE_TOTAL_TIMEOUT_SECONDS: u64 = 25;
const GITHUB_CONNECT_TOTAL_TIMEOUT_SECONDS: u64 = 25;

mod runtime;
pub(crate) use runtime::*;
mod library_commands;
pub(crate) use library_commands::*;
mod capture_commands;
pub(crate) use capture_commands::*;
mod solve_commands;
pub(crate) use solve_commands::*;
mod backup_commands;
pub(crate) use backup_commands::*;
mod knowledge_commands;
pub(crate) use knowledge_commands::*;
mod auth_commands;
pub(crate) use auth_commands::*;
mod ai_config_commands;
pub(crate) use ai_config_commands::*;
mod embedding_commands;
pub(crate) use embedding_commands::*;
mod settings_commands;
pub(crate) use settings_commands::*;
mod sync_commands;
pub(crate) use sync_commands::*;
mod repository_commands;
pub(crate) use repository_commands::*;
mod ai_search_commands;
pub(crate) use ai_search_commands::*;
mod ranking_commands;
pub(crate) use ranking_commands::*;
mod gist_commands;
pub(crate) use gist_commands::*;

fn enforce_dev_data_isolation(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let identifier = app.config().identifier.clone();
    auth::configure_credential_service(&identifier);
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("应用数据目录解析失败，已停止启动，避免误开正式库：{error}"))?;
    if dev_guard::must_refuse_production_data_dir(cfg!(debug_assertions), &identifier, &data_dir) {
        return Err(dev_guard::production_data_dir_refusal_message().into());
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            enforce_dev_data_isolation(app.handle())?;
            // 恢复必须在任何数据库连接之前：后面的嵌入维护和 AppStorage 都会开库。
            let restore_ready = apply_pending_restore_at_startup(app.handle())?;
            if dev_guard::is_dev_identifier(&app.config().identifier) {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_title("Fox Stars Lab Dev");
                }
            }
            // 旧版 AI 功能（整批解析、标签网络、AI 搜索……）和队列共用同一个每日额度：
            // 必须在起任何后台线程、打开数据库之前装上闸，并且只靠路径，不依赖数据库能不能打开。
            // 以前装在「打开数据库成功」的分支里，那一步失败时闸门就一直是开着的。
            match AppStorage::database_path_from_app_handle(app.handle()) {
                Ok(path) => spend_guard::install(&path),
                Err(error) => eprintln!("额度闸门没有装上，旧版 AI 功能会被拒绝：{error}"),
            }
            start_embedding_maintenance(app.handle().clone());
            if let Ok(storage) = AppStorage::from_app_handle(app.handle()) {
                let _ = local_api::start_if_enabled(storage.database_path());
                let database_path = storage.database_path().to_path_buf();
                let settings_handle = app.handle().clone();
                // 闭包只被放进处理器，这里不调用，所以启动时不读钥匙串。
                let handler = card_handler::RepoCardHandler::new(Arc::new(move || {
                    load_card_ai_config(&settings_handle)
                }));
                item_commands::observe(app.handle().clone());
                let worker = jobs::start_worker(&database_path, vec![Arc::new(handler)]);
                app.manage(worker);
                if restore_ready {
                    durable_followups::start(storage);
                }
                // 场景：补种子，库里还没有规则归类时给全部有效仓库做一次（不联网、不读钥匙串、不花钱）。
                // 放在后台线程里，失败只记日志，不挡启动。
                let scenarios_db = database_path.clone();
                std::thread::spawn(move || {
                    match scenarios::ensure_initial_classification(&scenarios_db) {
                        Ok(Some(stats)) => eprintln!(
                            "场景首次归类完成：{} 个仓库，写入 {} 条",
                            stats.repositories, stats.assigned
                        ),
                        Ok(None) => {}
                        Err(error) => eprintln!("场景首次归类没有完成：{error}"),
                    }
                });
            }
            start_auto_backup(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_backend_status,
            get_today_overview,
            get_today_actions,
            list_workspace_cards,
            get_workspace_detail,
            search_command_palette,
            list_ai_jobs,
            pause_ai_queue,
            resume_ai_queue,
            retry_failed_ai_jobs,
            cancel_ai_job,
            set_ai_daily_budget,
            get_ai_queue_status,
            get_local_api_status,
            mcp_setup::mcp_setup_status,
            local_captures::preview_local_capture,
            local_captures::save_local_capture,
            local_captures::list_local_captures,
            local_captures::archive_local_capture,
            local_captures::star_local_repository,
            set_local_api_enabled,
            get_local_api_token,
            rotate_local_api_token,
            get_local_api_capture_token,
            rotate_local_api_capture_token,
            get_local_api_search_token,
            rotate_local_api_search_token,
            export_library_csv,
            prepare_knowledge,
            commit_capture_batch,
            save_capture_source,
            get_capture_source,
            save_capture_source_body,
            collect_capture_candidates,
            preview_capture,
            list_inbox,
            fetch_inbox_pending,
            set_inbox_status,
            set_inbox_note,
            get_graph_overview,
            solve_problem,
            solve_v2,
            solve_rerank_v2,
            create_reference_pack,
            build_reference_pack_v2,
            copy_item_for_codex,
            create_dev_backup,
            list_backups,
            create_backup_now,
            request_restore_backup,
            get_backup_status,
            export_library_markdown,
            log_repository_usage,
            list_ranking_board,
            get_health_summary,
            refresh_ranking_sources,
            set_repository_reading_status,
            merge_knowledge_concepts,
            search_library_semantic,
            enqueue_missing_cards,
            confirm_library_card,
            regenerate_library_card,
            get_ai_automation,
            set_ai_automation,
            enqueue_cards_now,
            start_full_scan,
            stop_full_scan,
            list_scenarios,
            reclassify_scenarios,
            set_repository_scenario,
            list_discover,
            refresh_discover,
            list_discover_feed,
            refresh_discover_feed,
            search_discover_github,
            get_repo_community,
            list_library_cards,
            get_library_item,
            list_library_view,
            get_library_detail,
            item_commands::get_item_progress,
            item_commands::retry_item_step,
            set_library_reading,
            get_today_view,
            extract_links_from_text,
            get_app_identity,
            open_data_directory,
            macos_notice::macos_update_notice,
            get_github_auth_state,
            save_github_token,
            clear_github_token,
            has_ai_api_key,
            save_ai_api_key,
            clear_ai_api_key,
            has_embedding_api_key,
            save_embedding_api_key,
            clear_embedding_api_key,
            test_embedding_connection,
            get_embedding_runtime_status,
            enable_local_embedding,
            disable_embedding_runtime,
            retry_embedding_setup,
            delete_local_embedding_model,
            rebuild_vector_index,
            get_vector_index_status,
            get_app_settings,
            save_app_settings,
            clear_app_settings,
            clear_local_database,
            open_external_url,
            test_ai_connection,
            diagnose_ai_request,
            list_ai_models,
            check_runtime_readiness,
            sync_github_stars,
            fetch_repository_readme,
            fetch_repository_readmes,
            list_repositories,
            list_repository_languages,
            get_repository_filter_counts,
            get_repository_detail,
            list_tags,
            create_tag,
            update_tag,
            delete_tag,
            get_repository_annotation,
            save_repository_annotation,
            set_repository_tags,
            export_annotation_gist,
            import_annotation_gist,
            export_repository_library_gist,
            import_repository_library_gist,
            get_dashboard_stats,
            get_tag_network_data,
            generate_ai_tag_network,
            get_profile_stats,
            generate_repository_ai_document,
            batch_generate_repository_ai_documents,
            explain_ai_search_topic,
            search_repositories,
            list_github_rankings,
            list_personal_rankings,
            fetch_github_ranking_readme,
            commands::capture_inbox::star_inbox_repository,
            commands::capture_inbox::reconcile_inbox_repository,
            star_github_ranking_repository,
            recommend_github_repositories,
            list_github_recommendation_candidates,
            update_github_recommendation_candidate_status,
            fetch_github_recommendation_readme,
            translate_github_recommendation_readme,
            star_github_recommendation_candidate,
            local_scan::scan_local_capabilities,
        ])
        .run(tauri::generate_context!())
        .expect("Tauri 应用运行失败");
}

#[cfg(test)]
mod repository_snapshot_tests;
#[cfg(test)]
mod sync_contract_tests;

#[cfg(test)]
mod lib_tests;
