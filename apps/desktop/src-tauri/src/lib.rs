mod ai;
mod auth;
mod background;
mod backup;
mod capture;
mod capture_match;
mod capture_source;
mod card_handler;
mod card_pipeline;
mod card_view;
mod commands;
mod community;
mod db;
mod desktop_host;
mod desktop_lifecycle;
mod dev_guard;
mod discover;
mod discover_channels;
mod discover_feeds;
mod discover_nl_search;
mod durable_followups;
mod embedding;
mod embedding_state;
mod events;
mod github;
#[cfg(test)]
mod http_fixture;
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
mod reading;
mod readme_follow;
mod repo_facts;
mod repository_snapshot;
mod scenarios;
mod search_lexicon;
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

use background::{acquire_background_task, run_background_task};
use commands::ai_config::{can_use_ai_without_api_key, load_card_ai_config};
use commands::backup::{apply_pending_restore_at_startup, start_auto_backup};
use commands::embedding_maintenance::start_embedding_maintenance;
#[cfg(test)]
use commands::post_sync::run_post_sync_steps;
use commands::post_sync::{Clock, PostSyncFlow, ReadmeFetcher, ReadmeRefresh};
use commands::readmes::README_FETCH_CONCURRENCY;
#[cfg(test)]
use commands::repositories::query_repository_page;
#[cfg(test)]
use commands::sync::collect_authoritative_star_pages;
use commands::sync::{sync_complete_message, StarSyncSummary};
use events::{StarSyncCommit, TaskProgressEvent};
use std::sync::Arc;
use storage::AppStorage;
use tauri::Manager;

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

enum Startup {
    Clearing,
    RestoreFailed,
    Ready(AppStorage),
}

// 先独占目录、续办清空或恢复，再激活。额度保护安装前不启动任何工作线程。
fn prepare_startup(app: &tauri::AppHandle) -> Result<Startup, Box<dyn std::error::Error>> {
    AppStorage::claim_process(app)?;
    if storage::local_clear::PROCESS.resume(&AppStorage::database_path_from_app_handle(app)?)? {
        return Ok(Startup::Clearing);
    }
    let restore_ready = apply_pending_restore_at_startup(app)?;
    if !restore_ready {
        return Ok(Startup::RestoreFailed);
    }
    AppStorage::activate_process(app)?;
    let storage = AppStorage::from_app_handle(app)?;
    spend_guard::ledger::recover(storage.database_path())?;
    spend_guard::install(&storage)?;
    Ok(Startup::Ready(storage))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let built = tauri::Builder::default()
        .on_window_event(desktop_lifecycle::window_event)
        .setup(|app| {
            enforce_dev_data_isolation(app.handle())?;
            let storage = match prepare_startup(app.handle()) {
                Ok(Startup::Ready(storage)) => storage,
                Ok(Startup::Clearing) => return Ok(()),
                Ok(Startup::RestoreFailed) => {
                    return commands::backup::show_failed_restore(app.handle())
                }
                Err(_) => return commands::backup::show_failed_startup(app.handle()),
            };
            if dev_guard::is_dev_identifier(&app.config().identifier) {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_title("Fox Stars Lab Dev");
                }
            }
            let generation = storage.generation().clone();
            start_embedding_maintenance(app.handle().clone(), generation.clone());
            let _ = local_api::start_if_enabled(storage.database_path());
            let database_path = storage.database_path().to_path_buf();
            let settings_handle = app.handle().clone();
            // 闭包只被放进处理器，这里不调用，所以启动时不读钥匙串。
            let handler = card_handler::RepoCardHandler::new(Arc::new(move || {
                load_card_ai_config(&settings_handle)
            }));
            item_commands::observe(app.handle().clone());
            let worker = jobs::start_worker_for_storage(&storage, vec![Arc::new(handler)]);
            app.manage(worker);
            durable_followups::start(storage);
            // 场景：补种子，库里还没有规则归类时给全部有效仓库做一次（不联网、不读钥匙串、不花钱）。
            // 放在后台线程里，失败只记日志，不挡启动。
            let scenarios_db = database_path.clone();
            let scenarios_generation = generation.clone();
            std::thread::spawn(move || {
                let Ok(_db) = scenarios_generation.enter() else {
                    return;
                };
                match scenarios::ensure_initial_classification(&scenarios_db) {
                    Ok(Some(stats)) => eprintln!(
                        "场景首次归类完成：{} 个仓库，写入 {} 条",
                        stats.repositories, stats.assigned
                    ),
                    Ok(None) => {}
                    Err(error) => eprintln!("场景首次归类没有完成：{error}"),
                }
            });
            start_auto_backup(app.handle().clone(), generation);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::system::get_backend_status,
            commands::library::get_today_overview,
            commands::library::get_today_actions,
            commands::library::list_workspace_cards,
            commands::library::get_workspace_detail,
            commands::library::search_command_palette,
            commands::jobs::list_ai_jobs,
            commands::jobs::pause_ai_queue,
            commands::jobs::resume_ai_queue,
            commands::jobs::retry_failed_ai_jobs,
            commands::jobs::cancel_ai_job,
            commands::jobs::set_ai_daily_budget,
            commands::jobs::get_ai_queue_status,
            commands::local_api::get_local_api_status,
            mcp_setup::mcp_setup_status,
            local_captures::preview_local_capture,
            local_captures::save_local_capture,
            local_captures::list_local_captures,
            local_captures::archive_local_capture,
            local_captures::star_local_repository,
            commands::local_api::set_local_api_enabled,
            commands::local_api::get_local_api_token,
            commands::local_api::rotate_local_api_token,
            commands::local_api::get_local_api_capture_token,
            commands::local_api::rotate_local_api_capture_token,
            commands::local_api::get_local_api_search_token,
            commands::local_api::rotate_local_api_search_token,
            commands::library::export_library_csv,
            commands::library::prepare_knowledge,
            commands::inbox::commit_capture_batch,
            commands::inbox::save_capture_source,
            commands::inbox::get_capture_source,
            commands::inbox::save_capture_source_body,
            commands::inbox::collect_capture_candidates,
            commands::inbox::preview_capture,
            commands::inbox::list_inbox,
            commands::inbox::fetch_inbox_pending,
            commands::inbox::set_inbox_status,
            commands::inbox::set_inbox_note,
            commands::solve::get_graph_overview,
            commands::solve::solve_problem,
            commands::solve::solve_v2,
            commands::solve::solve_rerank_v2,
            commands::packs::create_reference_pack,
            commands::packs::build_reference_pack_v2,
            commands::packs::copy_item_for_codex,
            commands::backup::create_dev_backup,
            commands::backup::list_backups,
            commands::backup::create_backup_now,
            commands::backup::request_restore_backup,
            commands::backup::get_backup_status,
            commands::library::export_library_markdown,
            commands::library::log_repository_usage,
            commands::rankings::list_ranking_board,
            commands::system::get_health_summary,
            commands::rankings::refresh_ranking_sources,
            commands::library::set_repository_reading_status,
            commands::library::merge_knowledge_concepts,
            commands::library::search_library_semantic,
            commands::jobs::enqueue_missing_cards,
            commands::jobs::confirm_library_card,
            commands::jobs::regenerate_library_card,
            commands::jobs::get_ai_automation,
            commands::jobs::set_ai_automation,
            commands::jobs::enqueue_cards_now,
            commands::jobs::start_full_scan,
            commands::jobs::stop_full_scan,
            commands::scenarios::list_scenarios,
            commands::scenarios::reclassify_scenarios,
            commands::scenarios::set_repository_scenario,
            commands::discovery::list_discover,
            commands::discovery::refresh_discover,
            commands::discovery::list_discover_feed,
            commands::discovery::refresh_discover_feed,
            commands::discovery::search_discover_github,
            commands::discovery::get_repo_community,
            commands::library::list_library_cards,
            commands::library::get_library_item,
            commands::library::list_library_view,
            commands::library::get_library_detail,
            item_commands::get_item_progress,
            item_commands::retry_item_step,
            commands::library::set_library_reading,
            commands::library::get_today_view,
            commands::inbox::extract_links_from_text,
            commands::system::get_app_identity,
            commands::system::open_data_directory,
            macos_notice::macos_update_notice,
            commands::accounts::get_github_auth_state,
            commands::accounts::save_github_token,
            commands::accounts::clear_github_token,
            commands::credentials::has_ai_api_key,
            commands::credentials::save_ai_api_key,
            commands::credentials::clear_ai_api_key,
            commands::credentials::has_embedding_api_key,
            commands::credentials::save_embedding_api_key,
            commands::credentials::clear_embedding_api_key,
            commands::embedding_runtime::test_embedding_connection,
            commands::embedding_runtime::get_embedding_runtime_status,
            commands::embedding_runtime::enable_local_embedding,
            commands::embedding_runtime::disable_embedding_runtime,
            commands::embedding_runtime::retry_embedding_setup,
            commands::embedding_runtime::delete_local_embedding_model,
            commands::vector_build::rebuild_vector_index,
            commands::vector_build::get_vector_index_status,
            commands::settings::get_app_settings,
            commands::settings::save_app_settings,
            commands::settings::clear_app_settings,
            commands::settings::clear_local_database,
            commands::settings::open_external_url,
            commands::ai_probe::test_ai_connection,
            commands::ai_probe::diagnose_ai_request,
            commands::ai_probe::list_ai_models,
            commands::readiness::check_runtime_readiness,
            commands::sync::sync_github_stars,
            commands::readmes::fetch_repository_readme,
            commands::readmes::fetch_repository_readmes,
            commands::repositories::list_repositories,
            commands::repositories::list_repository_languages,
            commands::repositories::get_repository_filter_counts,
            commands::repositories::get_repository_detail,
            commands::repositories::list_tags,
            commands::repositories::create_tag,
            commands::repositories::update_tag,
            commands::repositories::delete_tag,
            commands::repositories::get_repository_annotation,
            commands::repositories::save_repository_annotation,
            commands::repositories::set_repository_tags,
            commands::gist::export_annotation_gist,
            commands::gist::import_annotation_gist,
            commands::gist::export_repository_library_gist,
            commands::gist::import_repository_library_gist,
            commands::repositories::get_dashboard_stats,
            commands::repositories::get_tag_network_data,
            commands::tag_network::generate_ai_tag_network,
            commands::repositories::get_profile_stats,
            commands::documents::generate_repository_ai_document,
            commands::batch_documents::batch_generate_repository_ai_documents,
            commands::search::topic::explain_ai_search_topic,
            commands::search::search_repositories,
            commands::rankings::list_github_rankings,
            commands::rankings::list_personal_rankings,
            commands::rankings::fetch_github_ranking_readme,
            commands::capture_inbox::star_inbox_repository,
            commands::capture_inbox::reconcile_inbox_repository,
            commands::rankings::star_github_ranking_repository,
            commands::recommendations::recommend_github_repositories,
            commands::recommendations::list_github_recommendation_candidates,
            commands::recommendations::update_github_recommendation_candidate_status,
            commands::recommendations::fetch_github_recommendation_readme,
            commands::recommendations::translate_github_recommendation_readme,
            commands::recommendations::star_github_recommendation_candidate,
            local_scan::scan_local_capabilities,
            commands::spend::get_ai_spend_snapshot,
            commands::spend::set_ai_on_demand_budget,
            commands::spend::set_all_paid_ai_paused,
            commands::backup::restart_for_pending_restore,
            commands::library::save_trial_record,
            local_captures::get_local_capture_record,
            commands::solve::get_solve_feedback,
            commands::reading::open_reading,
            commands::reading::load_reading_image,
            commands::reading::star_reading_project,
            commands::reading::clear_reading_cache,
            commands::reading::read_segments,
            commands::reading::cancel_reading,
            commands::public_search::discover_intent,
            commands::public_search::search_public_projects,
            commands::public_search::verify_public_projects,
            commands::public_search::cancel_discovery,
            commands::public_search::list_discovery_marks,
            commands::discovery_channels::discovery_channels,
            commands::local_api::check_local_search,
            commands::spend::review_ai_estimates,
        ])
        .build(tauri::generate_context!());
    match built {
        Ok(app) => app.run(desktop_lifecycle::run_event),
        Err(error) => {
            eprintln!("Tauri 应用启动失败：{error}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod repository_snapshot_tests;
#[cfg(test)]
mod sync_contract_tests;
