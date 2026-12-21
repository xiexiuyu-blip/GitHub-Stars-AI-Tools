"""仅供 --baseline <完整 SHA> 复核 ARCH-03.3 原卡；不参与工作树的日常 discover。"""

import io
import re
import subprocess
import sys
import unittest
import zipfile


COMMANDS = set("""
archive_local_capture batch_generate_repository_ai_documents build_reference_pack_v2 cancel_ai_job
check_runtime_readiness clear_ai_api_key clear_app_settings clear_embedding_api_key
clear_github_token clear_local_database collect_capture_candidates commit_capture_batch
confirm_library_card copy_item_for_codex create_backup_now create_dev_backup create_reference_pack
create_tag delete_local_embedding_model delete_tag diagnose_ai_request disable_embedding_runtime
enable_local_embedding enqueue_cards_now enqueue_missing_cards explain_ai_search_topic
export_annotation_gist export_library_csv export_library_markdown export_repository_library_gist
extract_links_from_text fetch_github_ranking_readme fetch_github_recommendation_readme
fetch_inbox_pending fetch_repository_readme fetch_repository_readmes generate_ai_tag_network
generate_repository_ai_document get_ai_automation get_ai_queue_status get_app_identity
get_app_settings get_backend_status get_backup_status get_capture_source get_dashboard_stats
get_embedding_runtime_status get_github_auth_state get_graph_overview get_health_summary
get_item_progress get_library_detail get_library_item get_local_api_capture_token
get_local_api_search_token get_local_api_status get_local_api_token get_profile_stats
get_repo_community get_repository_annotation get_repository_detail get_repository_filter_counts
get_tag_network_data get_today_actions get_today_overview get_today_view get_vector_index_status
get_workspace_detail has_ai_api_key has_embedding_api_key import_annotation_gist
import_repository_library_gist list_ai_jobs list_ai_models list_backups list_discover
list_discover_feed list_github_rankings list_github_recommendation_candidates list_inbox
list_library_cards list_library_view list_local_captures list_personal_rankings list_ranking_board
list_repositories list_repository_languages list_scenarios list_tags list_workspace_cards
log_repository_usage macos_update_notice mcp_setup_status merge_knowledge_concepts
open_data_directory open_external_url pause_ai_queue prepare_knowledge preview_capture
preview_local_capture rebuild_vector_index reclassify_scenarios recommend_github_repositories
reconcile_inbox_repository refresh_discover refresh_discover_feed refresh_ranking_sources
regenerate_library_card request_restore_backup resume_ai_queue retry_embedding_setup
retry_failed_ai_jobs retry_item_step rotate_local_api_capture_token rotate_local_api_search_token
rotate_local_api_token save_ai_api_key save_app_settings save_capture_source
save_capture_source_body save_embedding_api_key save_github_token save_local_capture
save_repository_annotation scan_local_capabilities search_command_palette search_discover_github
search_library_semantic search_repositories set_ai_automation set_ai_daily_budget set_inbox_note
set_inbox_status set_library_reading set_local_api_enabled set_repository_reading_status
set_repository_scenario set_repository_tags solve_problem solve_rerank_v2 solve_v2
star_github_ranking_repository star_github_recommendation_candidate star_inbox_repository
star_local_repository start_full_scan stop_full_scan sync_github_stars test_ai_connection
test_embedding_connection translate_github_recommendation_readme
update_github_recommendation_candidate_status update_tag
""".split())
DTOS = set("""
AiSearchResponseData AiSearchResultData AnnotationSnapshot AnnotationSnapshotRepository
AnnotationSnapshotTag ApplyAiTagAssignmentsSummary DashboardStatsData
GithubRecommendationCandidateState GithubRecommendationCategoryCount LanguageBreakdownItem
LanguageDistributionItem MonthlyTrendItem ProfileStatsData RepositoryAiDocumentView
RepositoryAnnotationView RepositoryDetailView RepositoryFilterCounts RepositoryLibrarySnapshot
RepositoryLibrarySnapshotRepository RepositoryListItem RepositoryListPage RepositoryReadmeView
SearchCitationData SearchMatchReasonData TagItem TagNetworkData TagNetworkEdge TagNetworkNode
""".split())
BASE_TESTS = set("""
ai_acronym_search_rejects_substrings_and_unconfirmed_vector_hits
ai_document_candidates_exclude_nonempty_card_documents
ai_document_candidates_only_include_missing_or_changed_sources
ai_tag_assignments_do_not_create_empty_tags_for_unmatched_repositories
ai_tag_assignments_match_repository_full_names_robustly
chinese_coverage_does_not_count_overlapping_bigrams_as_separate_terms
create_tag_reuses_existing_name_for_account
disconnected_github_account_is_not_restored_as_connected_user
embedded_sqlite_executor_allows_dot_prefixed_lines_inside_sql_text
embedded_sqlite_executor_keeps_json_and_list_modes
export_annotation_snapshot_ignores_removed_repositories
export_repository_library_snapshot_includes_active_repositories
github_ranking_cache_round_trips_payload_and_timestamp
github_recommendation_candidates_persist_status
github_recommendation_candidates_support_category_filtering_before_pagination
github_recommendation_documents_persist_and_invalidate_stale_translation
has_card_document_requires_nonempty_card_json
import_annotation_snapshot_matches_repository_by_full_name
import_annotation_snapshot_skips_removed_repositories
import_repository_library_snapshot_creates_missing_repositories
import_repository_library_snapshot_merges_existing_full_name
imported_repository_library_row_merges_with_future_github_sync
initialization_preserves_incompatible_local_test_database
legacy_ai_document_save_preserves_cards_and_updates_legacy_documents
list_active_repositories_uses_supported_mode_and_tracks_renamed_full_name
list_readme_states_skips_removed_and_touch_only_updates_fetched_at
list_repositories_without_readme_only_returns_cache_less_active_repos_of_the_account
list_repository_page_applies_keyword_language_and_tag_intersection
list_repository_page_matches_keyword_across_readme_ai_and_tags
list_repository_tagging_sources_reads_all_repositories_without_limit
multi_term_keyword_search_requires_more_than_one_matching_term
personal_ranking_page_sorts_before_pagination
product_name_search_anchors_ai_expansion_to_original_query
profile_stats_counts_only_active_repositories_for_account
readme_retry_matches_exact_account_and_name_beyond_first_page
recent_github_account_restores_cached_user
replacing_recommendation_batch_removes_only_retired_candidate_documents
repository_detail_reads_persisted_readme_and_ai_document
repository_embedding_bucket_replacement_is_idempotent_and_readable
repository_filter_clause_combines_keyword_language_and_tag
repository_filter_counts_only_include_active_account_repositories
repository_knowledge_changes_invalidate_stored_embeddings
search_repositories_boosts_previous_result_context
search_repositories_does_not_create_matches_from_context_only
search_repositories_enforces_hard_result_limit search_repositories_reports_ai_enhanced_metadata
search_repositories_reports_local_knowledge_mode
search_row_preserves_context_reason_when_reason_limit_is_full
search_row_rejects_weak_keyword_but_accepts_vector_match
search_row_returns_readme_citation_when_readme_matches
search_row_scores_metadata_ai_summary_and_tags sql_like_pattern_escapes_wildcards_and_quotes
startup_removes_legacy_local_test_database_without_migrating
upsert_repositories_clears_license_when_github_returns_null
upsert_repositories_fills_archived_on_old_null_row
upsert_repositories_keeps_archived_when_sync_omits_it
upsert_repositories_overwrites_archived_on_same_id
upsert_repositories_updates_archived_on_full_name_conflict
upsert_repositories_updates_license_on_both_conflicts upsert_repositories_writes_archived_variants
upsert_repositories_writes_license_and_reads_it_back
vector_candidate_hash_is_independent_of_category_order
""".split())
# 两个旧执行器专用测试换成参数查询和点命令样式数据的行为用例，不保留被退役的 API。
REPLACEMENTS = {
    "embedded_sqlite_executor_keeps_json_and_list_modes": "sqlite_batch_reads_typed_scalar_and_ordered_rows",
    "embedded_sqlite_executor_allows_dot_prefixed_lines_inside_sql_text": "readme_round_trips_multiline_text_with_dot_prefixed_lines",
}
CARD_TESTS = {
    "local_ids_skip_committed_and_uncommitted_keys_at_the_same_clock_tick",
    "arch_03_3_projection_parity", "read_connections_refuse_writes_and_failed_commit_returns_no_receipt",
    "recent_account_reads_unsigned_id_but_does_not_trim_it",
    "hash_lookup_trims_unicode_whitespace_and_treats_null_or_absent_as_empty",
    "missing_readmes_deduplicate_only_within_each_chunk_and_sort_globally",
    "matches_baseline_stats_and_recent_item_projection", "null_empty_and_space_languages_tied_dates_and_tag_pairs",
    "language_percentages_use_displayed_counts_and_edges_are_capped",
    "invalid_historical_token_totals_fall_back_per_column", "recent_items_keep_list_normalization_and_json_errors",
    "failed_ai_tag_batch_leaves_no_new_tag_or_annotation",
    "failed_annotation_readback_restores_old_links_and_allows_retry",
    "failed_state_read_rolls_back_the_whole_replacement",
    "both_exports_use_the_pinned_snapshot_after_a_concurrent_rename",
    "repository_keyword_matches_wildcards_backslash_and_quote_literally",
    "repository_filters_intersect_account_keyword_language_tag_and_reading_status",
    "repository_pages_keep_account_fields_and_sort_before_pagination",
    "tag_batch_aborts_after_first_link_then_retries_without_duplicates",
    "ledger_01_confirmation_and_interrupted_settlement_reconcile_once",
    "backup_01_manual_changes_sources_tags_and_renames_survive_both_images",
}
REQUIRED_TESTS = (BASE_TESTS - REPLACEMENTS.keys()) | set(REPLACEMENTS.values()) | CARD_TESTS

RETURN_HASH = "f4e1f8b3f09a01555b9a414f77d9d807f2dbbf4fd76c0c4202f4693e0bd6f127"
DTO_HASH = "23e8e44801861459068735dd7b1feb3ab73a7c84cf8b210e52232adf0690fbf1"


# 来自 git show f177503:apps/desktop/src-tauri/src/storage.rs，不从待测工作树生成期望值。
# 两个 #[cfg(test)] 方法（for_test、list_repository_sync_states）不属于生产 API。
OTHER_PUBLIC_TYPES = set("""
AiSearchMetadata AiTagAssignment AnnotationImportSummary AppStorage GithubRankingCacheEntry
GithubRecommendationCachedTranslation GithubRecommendationCandidateList RepositoryAiDocumentInput
RepositoryAiSource RepositoryEmbeddingState RepositoryLibraryImportSummary RepositoryListFilters
RepositorySearchOptions RepositoryTaggingSource StoredRepository StoredRepositoryEmbedding
VectorIndexCandidate
""".split())
PUBLIC_METHODS = set("""
apply_ai_tag_assignments clear_local_database count_active_repositories_for_account create_tag
database_path database_path_from_app_handle delete_tag ensure_repository_belongs_to_account
export_annotation_snapshot export_repository_library_snapshot from_app_handle
get_ai_document_source_hash get_dashboard_stats get_github_ranking_cache
get_github_recommendation_readme get_github_recommendation_translation get_profile_stats
get_readme_hash get_recent_github_account get_repository_ai_source get_repository_annotation
get_repository_detail get_repository_embedding_state get_repository_filter_counts
get_tag_network_data has_card_document import_annotation_snapshot
import_repository_library_snapshot list_active_repositories list_active_repository_full_names
list_dirty_embedding_repositories list_github_recommendation_candidate_states
list_github_recommendation_candidates list_personal_ranking_page list_readme_states
list_repositories_requiring_ai_document list_repositories_without_readme list_repository_languages
list_repository_page list_repository_tagging_sources list_repository_tagging_sources_by_ids
list_stored_repository_embeddings list_tags list_vector_index_candidates
mark_github_accounts_disconnected queue_dirty_embedding_repositories
replace_github_recommendation_candidates replace_repository_embeddings repository_by_full_name
save_github_ranking_cache save_github_recommendation_readme save_github_recommendation_translation
save_readme save_repository_ai_document save_repository_annotation search_repositories
set_repository_tags take_dirty_embedding_repositories touch_readme_fetched
update_github_recommendation_candidate_status update_tag upsert_github_account
""".split())
PUBLIC_FREE = {"SQLITE_DATABASE_FILE_NAME", "normalize_reading_status",
               "normalize_repository_full_name_lookup_key",
               "normalize_required_text",
               "requires_exact_ascii_query_anchor"}
API_HASH = "5da5d3504eb0ffb47632b1e6bb68f7b330b557d7b6b7e73b232622164cb8a46e"
IPC_SIGNATURE_HASH = "d55e280c2017b358ecc790c84f0bd52392476dc4360a8f1e7643fcfaba289949"
DOMAIN_ANCHORS = {
    "annotations": "save_repository_annotation", "detail": "get_repository_detail",
    "embeddings": "replace_repository_embeddings", "library": "list_repository_page",
    "recommendation_cache": "get_github_ranking_cache", "recommendations": "replace_github_recommendation_candidates",
    "search": "search_repositories", "search_scoring": "score_search_row", "snapshots": "export_annotation_snapshot",
    "accounts": "upsert_github_account", "connection": "query_rows", "documents": "save_readme",
    "models": "RepositoryListPage", "rows": "RepositoryListRow", "schema": "sqlite_table_has_columns",
    "stats": "get_dashboard_stats", "local_id": "available_at",
}


def invalid(message):
    print(message, file=sys.stderr)
    return 2  # 输入、读取或验证器故障不是契约反证（退出 1）。


def run(card, rev):
    if not re.fullmatch(r"[0-9a-f]{40}", rev):
        return invalid("--baseline 需要完整的本地提交 ID")
    app_dir = "apps/desktop/src-tauri"
    members = [app_dir + "/" + path for path in ("src", "permissions", "capabilities", "tauri.conf.json",
               "gen/schemas/acl-manifests.json", "gen/schemas/capabilities.json")] + ["packages/storage/migrations"]
    git = ["git", "-C", str(card.ROOT)]
    try:
        if subprocess.check_output([*git, "cat-file", "-t", rev], text=True).strip() != "commit":
            return invalid("--baseline 必须指向提交本身")
        data = subprocess.check_output([*git, "archive", "--format=zip", rev, "--", *members])
        archive = zipfile.ZipFile(io.BytesIO(data))
    except (OSError, subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        return invalid(f"无法读取 {rev} 的提交归档：{error}")

    with archive as z:
        root = zipfile.Path(z)
        app_root = root / app_dir
        fox = root / members[-1] / "fox"

        class CardSnapshot(card.StorageSafety, unittest.TestCase):
            app = app_root
            migrations = fox

            def test_original_domains(self):
                tree = self.tree
                roots = [(a, b) for a, _, h, b in card.items(tree["lib.rs"]) if h == ["mod", "storage"]]
                self.assertEqual(roots, [([], None)])
                self.assertIn("storage.rs", tree)
                modules = {p: ({h[1] for _, h, _ in card.code_units(ts) if h[0] == "fn"} |
                               {h[1] for _, _, _, h, _ in card.module_items(ts) if h[0] == "struct"})
                           for p, ts in card.storage_files(tree).items() if p != "storage.rs"}
                missing = []
                for module, anchor in DOMAIN_ANCHORS.items():
                    found = modules.get(f"storage/{module}.rs", set()) | modules.get(f"storage/{module}/mod.rs", set())
                    if anchor not in found:
                        missing.append(f"{module}::{anchor}")
                self.assertEqual(missing, [], "历史卡的模块职责位置发生变化")

            def test_original_relocated_rust_cases(self):
                tests = card.mounted_modules(self.src)
                moved = card.discovered_tests({p: ts for p, ts in tests.items() if p != "storage.rs"})
                self.assertFalse(REQUIRED_TESTS - moved, "原卡要求旧用例迁出 storage.rs")

            def test_original_public_api_and_dtos(self):
                storage = card.storage_files(self.tree)
                api = card.public_contracts(storage)
                names = (DTOS | OTHER_PUBLIC_TYPES | PUBLIC_FREE |
                         {"AppStorage::" + name for name in PUBLIC_METHODS})
                self.assertFalse(names - api.keys(), f"缺少历史接口：{sorted(names - api.keys())}")
                self.assertEqual(card.digest(k + ":" + api[k] for k in names), API_HASH, "历史公开签名")
                shapes = dict(pair for ts in storage.values() for pair in card.dto_shapes(ts))
                self.assertFalse(DTOS - shapes.keys(), "缺少历史 DTO")
                self.assertEqual(card.digest(k + ":" + shapes[k] for k in DTOS), DTO_HASH, "历史 DTO 形状")

            def test_original_ipc_and_signatures(self):
                registered = card.wiring.check(**card.wiring.source(app_root, self.tree))
                returns, signatures = card.command_definitions(self.tree)
                check_ipc(card, registered, returns)
                self.assertEqual(card.digest(k + ":" + signatures[k] for k in COMMANDS), IPC_SIGNATURE_HASH)
                with self.assertRaisesRegex(ValueError, "IPC/ACL"):
                    check_ipc(card, registered | {"future_command"}, dict(returns, future_command="bool"))

            def test_card_did_not_add_a_migration(self):
                files = dict(card.files_under(fox))
                self.assertEqual(frozen_migrations(card, [(n, p.read_bytes()) for n, p in files.items()]),
                                 card.MIGRATION_HASH)
                path, rows = card.registry_rows(self.tree)
                self.assertEqual(path, "db/migrations.rs")
                self.assertEqual(len(rows), len(files))
                for row, name in zip(rows, sorted(files)):
                    original = ('Migration { version: "' + name[:3] + '", name: "' + card.migration_label(name) +
                                '", sql: include_str!("../../../../../packages/storage/migrations/fox/' + name + '"), }')
                    self.assertEqual(card.normalized(row).replace(",}", "}"),
                                     card.normalized(list(card.tokens(original))).replace(",}", "}"), name)
                other = {n for n, _ in card.files_under(fox.parent) if not n.startswith("fox/")}
                self.assertEqual(other, card.UPSTREAM_FILES)
                published = [(f"{i:03}_schema.sql", b"SELECT 1;\r\n") for i in range(1, 44)]
                for name in ("044_future.sql", "000_old.sql", "unversioned.sql", "sub/044_extra.sql"):
                    with self.subTest(name=name), self.assertRaises(ValueError):
                        frozen_migrations(card, published + [(name, b"")])

        result = unittest.TextTestRunner(verbosity=2).run(unittest.defaultTestLoader.loadTestsFromTestCase(CardSnapshot))
        if result.errors:
            return invalid("归档验证发生错误，不能作为契约反证")
        if rev == "f1775030a577ac6bda3873d0242278b6fe375ed5":
            failed = {case.id().rsplit(".", 1)[-1] for case, _ in result.failures}
            old = {name for ts in CardSnapshot.tree.values() for name in card.legacy(ts)}
            if (not {"test_01_no_legacy_execution_in_production", "test_02_parameterized_storage"} <= failed
                    or not {"execute_sqlite", ".mode json", ".mode list"} <= old
                    or not any(" · SQL 插值：" in problem for problem in card.sql_report(CardSnapshot.tree))):
                return invalid("归档未形成预期反证：须同时命中旧执行器、.mode 和动态 SQL 并触发对应断言")
            print("归档反证：旧执行器、.mode 与动态 SQL 断言均真实失败。", file=sys.stderr)
        return 0 if result.wasSuccessful() else 1


def frozen_migrations(card, files):
    if any(not re.match(r"(?:00[1-9]|0[1-3][0-9]|04[0-3])_", name) for name, _ in files):
        raise ValueError("历史卡仅允许 001–043")
    return card.migration_hash(files)


def check_ipc(card, registered, returns):
    if registered != COMMANDS or COMMANDS - returns.keys():
        raise ValueError("历史卡不能扩张或删减 IPC/ACL")
    if card.digest(k + ":" + returns[k] for k in COMMANDS) != RETURN_HASH:
        raise ValueError("历史命令返回类型发生变化")
