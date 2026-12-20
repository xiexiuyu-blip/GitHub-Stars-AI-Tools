"""ARCH-03-3：对生产存储、历史迁移和 IPC 接缝的离线门禁（无需 Git / Rust 工具链）。"""
import hashlib
import re
import unittest
from functools import lru_cache
from pathlib import Path

if __package__:
    from . import sync_contract_test as wiring
    from .storage_contract_rust import (
        check_mounts, command_definitions, discovered_tests, dto_shapes, end, files_under,
        items, legacy, literal, load_modules, module_items, normalized, production,
        production_sources, profiled, public_contracts, split_args, storage_files, tokens,
    )
    from .storage_contract_sql import SQL, code_units, sql_report
else:
    import sync_contract_test as wiring
    from storage_contract_rust import (
        check_mounts, command_definitions, discovered_tests, dto_shapes, end, files_under,
        items, legacy, literal, load_modules, module_items, normalized, production,
        production_sources, profiled, public_contracts, split_args, storage_files, tokens,
    )
    from storage_contract_sql import SQL, code_units, sql_report

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "apps/desktop/src-tauri/src"
MIGRATIONS = ROOT / "packages/storage/migrations/fox"

# 本卡以 f1775030 的入口、返回结构、权限和已发布迁移为边界。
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
RETURN_HASH = "f4e1f8b3f09a01555b9a414f77d9d807f2dbbf4fd76c0c4202f4693e0bd6f127"
DTO_HASH = "23e8e44801861459068735dd7b1feb3ab73a7c84cf8b210e52232adf0690fbf1"
MIGRATION_HASH = "8e593d70ea9610b5e30eb587bf429b77152cfbe1ae91fb5394240ca8b8f3efb4"


# 来自 git show f177503:apps/desktop/src-tauri/src/storage.rs，不从待测工作树生成期望值。
# 两个 #[cfg(test)] 方法（for_test、list_repository_sync_states）不属于生产 API。
PUBLIC_TYPES = DTOS | set("""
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
API_NAMES = PUBLIC_TYPES | PUBLIC_FREE | {"AppStorage::" + n for n in PUBLIC_METHODS}
API_HASH = "5da5d3504eb0ffb47632b1e6bb68f7b330b557d7b6b7e73b232622164cb8a46e"
IPC_SIGNATURE_HASH = "d55e280c2017b358ecc790c84f0bd52392476dc4360a8f1e7643fcfaba289949"
UPSTREAM_MIGRATION_HASH = "b81188d77b7585a2ffaa606db77fd250c41ae7ac836bbb44a97161e436c53b7d"
DOMAIN_ANCHORS = {
    "annotations": "save_repository_annotation", "detail": "get_repository_detail",
    "embeddings": "replace_repository_embeddings", "library": "list_repository_page",
    "recommendation_cache": "get_github_ranking_cache", "recommendations": "replace_github_recommendation_candidates",
    "search": "search_repositories", "search_scoring": "score_search_row", "snapshots": "export_annotation_snapshot",
    "accounts": "upsert_github_account", "connection": "query_rows", "documents": "save_readme",
    "models": "RepositoryListPage", "rows": "RepositoryListRow", "schema": "sqlite_table_has_columns",
    "stats": "get_dashboard_stats", "local_id": "available_at",
}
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


@lru_cache(maxsize=1)
def sources():
    return production_sources(SRC)


def digest(records):
    return hashlib.sha256("\n".join(sorted(records)).encode()).hexdigest()


def check_api(api):
    if missing := API_NAMES - api.keys():
        raise ValueError(f"缺少基线生产公开接口：{sorted(missing)}")
    if digest(k + ":" + api[k] for k in API_NAMES) != API_HASH:
        raise ValueError("AppStorage 方法、公开类型字段、函数或常量与 f177503 签名不一致")


def migration_hash(files):
    rows = {}
    for name, data in files:
        m = re.fullmatch(r"([0-9]{3})_[A-Za-z0-9_]+\.sql", name)
        if not m or not 1 <= (version := int(m[1])) <= 43:
            raise ValueError(f"本卡禁止新增或改名数据库迁移：{name}（仅 001–043）")
        if version in rows:
            raise ValueError(f"重复迁移 {version:03}")
        rows[version] = name + ":" + hashlib.sha256(data).hexdigest()
    if rows.keys() != set(range(1, 44)):
        raise ValueError("必须保留 001–043 的每个迁移")
    return digest(rows.values())


def check_registry(ts, names):
    # 同时查登记顺序、版本与真正 include 的路径；磁盘未出现 044 也不能在 Rust 里追加内联迁移。
    regs = [h for _, _, h, _ in items(ts) if h[:2] == ["const", "MIGRATIONS"]]
    if len(regs) != 1:
        raise ValueError("缺少唯一的迁移登记表")
    h = regs[0]
    rows = h[h.index("=")+1:]
    if rows[:2] != ["&", "["] or end(rows, 1) != len(rows):
        raise ValueError("无法识别迁移登记表")
    records = list(split_args(rows[2:-1]))
    names = sorted(names)
    if len(records) != len(names):
        raise ValueError("迁移登记项必须逐一对应 001–043")
    for row, name in zip(records, names):
        # 041 在 f177503 的登记名不是 SQL 文件名。
        label = "capture_reconcile_v2" if name == "041_capture_inbox_star.sql" else name[4:-4]
        wanted = list(tokens('Migration { version: "' + name[:3] + '", name: "' + label +
                             '", sql: include_str!("../../../../../packages/storage/migrations/fox/' + name + '"), }'))
        if normalized(row).replace(",}", "}") != normalized(wanted).replace(",}", "}"):
            raise ValueError("迁移登记版本、名称、顺序或 include 路径变化：" + name)


def check_ipc(registered, returns):
    missing = COMMANDS - (registered & returns.keys())
    if missing:
        raise ValueError(f"缺少基线命令的注册、授权或返回签名：{sorted(missing)}")
    if registered != COMMANDS:
        raise ValueError("本卡不能扩张 IPC/ACL")
    if digest(k + ":" + returns[k] for k in COMMANDS) != RETURN_HASH:
        raise ValueError("基线命令返回类型发生变化")


def check_shapes(shapes):
    if not DTOS <= shapes.keys() or digest(k + ":" + shapes[k] for k in DTOS) != DTO_HASH:
        raise ValueError(f"存储返回字段、类型或 serde 映射变化；缺少 {sorted(DTOS-shapes.keys())}")


class StorageContract(unittest.TestCase):
    def test_00_facade_mounts_production_and_tests(self):
        tree = sources()
        with self.subTest(contract="磁盘与生产/测试 mod 图"):
            check_mounts(SRC, tree)
        storage = storage_files(tree)
        modules = {p: ({h[1] for _, h, _ in code_units(ts) if h[0] == "fn"} |
                       {h[1] for _, _, _, h, _ in module_items(ts) if h[0] == "struct"})
                   for p, ts in storage.items() if p != "storage.rs"}
        for module, anchor in DOMAIN_ANCHORS.items():
            with self.subTest(domain=module):
                names = modules.get(f"storage/{module}.rs", set()) | modules.get(f"storage/{module}/mod.rs", set())
                self.assertIn(anchor, names, f"生产 facade 未加载 {module} 的真实实现 {anchor}")

    def test_01_no_legacy_execution_in_production(self):
        tree = sources()
        self.assertIn("lib.rs", tree)
        actual = sorted({f"{p}: {v}" for p, ts in tree.items() for v in legacy(ts)})
        self.assertFalse(actual, "\n".join(actual))

    def test_02_parameterized_storage(self):
        tree = sources()
        storage = storage_files(tree)
        problems = sql_report(tree)
        if problems:
            self.fail("\n".join(problems[:12]) + f"\n共 {len(problems)} 处")
        self.assertTrue(any(
            SQL.search(s) and re.search(r"\?|[:@$][A-Za-z_]\w*", s)
            for ts in storage.values() for t in ts if (s := literal(t)) is not None
        ), "找不到绑定参数的生产 SQL")

    def test_03_migration_bytes_and_registry(self):
        files = dict(files_under(MIGRATIONS))
        self.assertEqual(migration_hash((n, p.read_bytes()) for n, p in files.items()), MIGRATION_HASH,
                         "001–043 的旧迁移名或原始字节变化")
        other = {n: p for n, p in files_under(MIGRATIONS.parent) if not n.startswith("fox/")}
        self.assertEqual(set(other), {"001_initial_schema.sql", "002_embedding_invalidation.sql",
                                      "003_embedding_dirty_queue.sql"}, "本卡不能在 fox 目录外追加迁移")
        self.assertEqual(digest(n + ":" + hashlib.sha256(p.read_bytes()).hexdigest() for n, p in other.items()),
                         UPSTREAM_MIGRATION_HASH, "上游历史迁移原始字节变化")
        check_registry(sources()["db/migrations.rs"], files)

    def test_04_ipc_returns_and_acl(self):
        registered = wiring.check(**wiring.source())
        returns, signatures = command_definitions(sources())
        check_ipc(registered, returns)
        self.assertEqual(digest(k + ":" + signatures[k] for k in COMMANDS), IPC_SIGNATURE_HASH,
                         "IPC 参数名、类型、命令属性或签名发生变化")

    def test_05_public_storage_api_and_dtos(self):
        tree = storage_files(sources())
        check_api(public_contracts(tree))
        shapes = dict(pair for ts in tree.values() for pair in dto_shapes(ts))
        check_shapes(shapes)

    def test_06_moved_rust_cases_are_still_discoverable(self):
        tests = load_modules(SRC, [("storage.rs", "storage")], testing=True)
        moved = discovered_tests({p: ts for p, ts in tests.items() if p != "storage.rs"})
        required = (BASE_TESTS - REPLACEMENTS.keys()) | set(REPLACEMENTS.values()) | CARD_TESTS
        missing = required - moved
        self.assertFalse(missing, f"{len(missing)} 个迁移用例未从同域生产/测试模块发现（含 ignore）：{sorted(missing)}")


class Counterexamples(unittest.TestCase):
    def test_legacy_after_test_items_and_inside_child_modules(self):
        prefix = '/* 注释里有 { /* } */ } */ #[cfg(test)] mod tests { fn probe(){execute_sqlite();} }'
        self.assertFalse(list(legacy(production(prefix))))
        for old in ('execute_sqlite(p, s)', 'r#".mode json"#', r'"SELECT 1;\n.mode list"',
                    r'Command::new(r"C:\tools\sqlite3.exe")', 'Command::new("sqlite3")'):
            with self.subTest(old=old):
                self.assertTrue(list(legacy(production(prefix + "fn live() {" + old + ";}"))))

    def test_untrusted_sql_and_fixed_fragments(self):
        def problems(body):
            return sql_report({"storage/queries.rs": production("fn live() {" + body + "}")})
        good = '''
            let order = if by_name { "name" } else { "id" };
            let slots = vec!["?"; ids.len()].join(",");
            let q = format!("SELECT name FROM tags WHERE id IN ({slots}) ORDER BY {order}");
            db.prepare(&q)?.query_map(params_from_iter(ids), read)?;
        '''
        self.assertFalse(problems(good))
        for bad in (
            'db.execute(&format!("UPDATE tags SET name = {name}"), [])?;',
            'let clause = user; let q = format!(r#"SELECT id FROM tags {clause}"#);',
            'let q = format!("SELECT name FROM tags WHERE id = {}", sql_text(id));',
            'let q = format!("SELECT name FROM tags LIMIT {}", limit);',
            'let mut sql = String::from("SELECT id FROM tags WHERE name="); sql.push_str(name);',
            'let mut sql = String::from("SELECT id FROM tags WHERE name="); sql += name;',
            'let q = "SELECT id FROM tags WHERE name=:name".replace(":name", name);',
            'let text = String::from("SELECT id FROM tags WHERE name=") + name; db.prepare(&text);',
            'let text = format!("{base}{name}"); db.execute(&text, []);',
            good.replace('vec!["?"; ids.len()]', 'ids'),
            good.replace('else { "id" }', 'else { user_order }'),
        ):
            with self.subTest(bad=bad):
                self.assertTrue(problems(bad))

    def test_cte_and_typed_filter_check_the_origins_not_just_the_hole_name(self):
        sample = '''
            struct PageFilter { sql: String }
            fn make(raw: &str) -> PageFilter { PageFilter { sql: "name = ?1".into() } }
            impl PageFilter {
                fn and(&mut self, fragment: &'static str) { self.sql.push_str(fragment); }
            }
            fn cte(flag: bool, name: &str) -> String {
                let clause = if flag { "account_id=?1" } else { "?1 IS NULL" };
                format!("WITH c AS (SELECT id FROM tags WHERE {clause})")
            }
            fn read_page(db: &Connection, skip: usize, size: usize, f: &PageFilter, order: &'static str, value: &str) {
                let c = cte(true, value);
                let q = format!("{c} SELECT id FROM c WHERE {} ORDER BY {order}", f.sql);
                db.query_row(&q, [value], read);
            }
            fn caller(f: &PageFilter, value: &str) { read_page(db, 0, 10, f, "id", value); }
        '''
        def check(s):
            return sql_report({"storage/queries.rs": production(s)})
        self.assertFalse(check(sample))
        for old, bad in [('sql: "name = ?1".into()', 'sql: raw.into()'),
                         ("fragment: &'static str", "fragment: &str"), ("order: &'static str", "order: &str"),
                         ('f, "id", value', 'f, Box::leak(value.to_owned().into_boxed_str()), value'),
                         ("self.sql.push_str(fragment)", "self.sql = data()"),
                         ('else { "?1 IS NULL" }', 'else { name }')]:
            with self.subTest(bad=bad):
                self.assertTrue(check(sample.replace(old, bad)))

    def test_real_mounts_in_both_profiles(self):
        # 内存 zip 与 --baseline 共用读取器；不落盘、不借用正在重构的 facade。
        import io
        import zipfile

        def check(facade, test_mod="mod child;", root="mod storage;"):
            with zipfile.ZipFile(io.BytesIO(), "w") as z:
                for p, src in {
                    "lib.rs": root, "main.rs": "", "storage.rs": facade,
                    "storage/domain.rs": "fn live(){}",
                    "storage/tests/mod.rs": test_mod,
                    "storage/tests/child.rs": "#[test] fn real_case(){}",
                }.items():
                    z.writestr(p, src)
                src = zipfile.Path(z)
                prod = production_sources(src)
                tests = check_mounts(src, prod)
                self.assertNotIn("storage/tests/child.rs", prod)
                self.assertIn("real_case", discovered_tests(tests))

        good = "mod domain; #[cfg(test)] mod tests;"
        check(good)
        for facade, test_mod, root in (
            ("// mod domain;\n#[cfg(test)] mod tests;", "mod child;", "mod storage;"),
            ("#[cfg(test)] mod domain; #[cfg(test)] mod tests;", "mod child;", "mod storage;"),
            ("mod domain; mod tests;", "mod child;", "mod storage;"),
            (good, "mod child {}", "mod storage;"),
            (good, "#[cfg(not(test))] mod child;", "mod storage;"),
            (good, "mod child;", "#[cfg(test)] mod storage;"),
            (good, "mod child;", "fn decoy(){ mod storage; }"),
            ("#[cfg(any())] mod domain; #[cfg(test)] mod tests;", "mod child;", "mod storage;"),
        ):
            with self.subTest(facade=facade, test_mod=test_mod, root=root), self.assertRaises(ValueError):
                check(facade, test_mod, root)

    def test_only_enabled_rust_tests_count(self):
        ts = profiled(list(tokens("""
            #[test] fn one() {}
            #[ignore = "slow"] #[test] fn ignored() {}
            fn ordinary() { #[test] fn nested_decoy(){} }
            #[cfg(not(test))] mod no { #[test] fn unreachable(){} }
            mod yes { #[test] fn two(){} }
        """)), testing=True, strict=True)
        self.assertEqual(discovered_tests({"storage/tests/probe.rs": ts}), {"one", "two"})

    def test_public_contracts_must_be_visible_via_facade(self):
        child = production("pub struct Model { pub id: String } "
                           "pub(crate) fn normalize(v: &str) -> String { v.into() } "
                           "impl AppStorage { pub fn count(&self) -> usize { 0 } }")
        def api(facade):
            return public_contracts({"storage.rs": production(facade), "storage/models.rs": child})

        direct = api("pub struct Model { pub id: String } pub(crate) fn normalize(v: &str)->String{v.into()}")
        moved = api("mod models; pub(crate) use self::models::{Model, normalize};")
        self.assertEqual({k: moved[k] for k in ("Model", "normalize")}, {k: direct[k] for k in ("Model", "normalize")})
        self.assertIn("AppStorage::count", moved)
        for facade in ("mod models;", "mod models; use models::*;",
                       "mod models; #[cfg(test)] pub use models::*;"):
            self.assertNotIn("Model", api(facade))
        wrong_owner = public_contracts({"storage.rs": production(
            "impl Other { pub fn count(&self) -> usize {0} } #[cfg(test)] impl AppStorage {pub fn count(&self) -> usize {0}}")})
        self.assertNotIn("AppStorage::count", wrong_owner)

    def test_sql_execution_checks_inputs_even_without_sql_keywords(self):
        for call in ["db.prepare(input)", "db.execute(input, [])",
                     "db.query_row(input, [], map)", "query_rows(db, input, [], step, map)",
                     "query_rows::<String>(db, input, [], step, map)",
                     "rusqlite::Connection::prepare(db, input)",
                     'let mut q = String::from("SELECT id"); write!(q, "{}", input); db.prepare(&q)',
                     'let mut q = String::from("SELECT id"); modify(&mut q); db.prepare(&q)',
                     'let q = "SELECT id"; let q = input; db.prepare(q)',
                     'tagging_sources(db, input, [], step)',
                     'db.prepare(input); let input = "SELECT 1"',
                     'let q = "SELECT 1"; for q in inputs { db.prepare(q); }',
                     'let q = "SELECT 1".to_owned(); db.prepare(&q.replace("1", input))']:
            with self.subTest(call=call):
                self.assertTrue(sql_report({"storage/extra.rs": production("fn x(input:&str){" + call + ";}")}))

    def test_stats_fragments_check_every_forwarded_argument(self):
        sample = '''
            fn active_from(account: &str, tables: &'static str) -> String {
                let tail = if account.is_empty() { "" } else { " WHERE account=?1" };
                format!("FROM {tables}{tail}")
            }
            fn aggregate(db: &Connection, sql: &str) { db.prepare(sql); }
            fn run(db: &Connection, input: &str) {
                let tables = active_from(input, "repos");
                let sql = format!("SELECT id {tables}");
                aggregate(db, &sql);
            }
        '''
        def report(s):
            return sql_report({"storage/stats.rs": production(s)})
        self.assertFalse(report(sample))
        for old, new in [('input, "repos"', "input, Box::leak(input.to_owned().into_boxed_str())"),
                         ('{tables}{tail}', '{tables}{account}'), ('aggregate(db, &sql)', 'aggregate(db, input)'),
                         ("fn aggregate", "pub(crate) fn aggregate"),
                         ("db.prepare(sql);", "db.prepare(&format!(\"{sql}{}\", db.path()));")]:
            with self.subTest(change=new):
                self.assertTrue(report(sample.replace(old, new)))

    def test_prepared_statistic_checks_statement_origin_not_account(self):
        sample = '''
            fn aggregate(stmt: Statement, account: Option<&str>) { stmt.query(params_from_iter(account)); }
            fn stats(db: &Connection, account: Option<&str>, input: &str) {
                let stmt = db.prepare("SELECT COUNT(*) FROM repositories WHERE account_id = ?1");
                aggregate(stmt, account);
            }
        '''
        def report(source):
            return sql_report({"storage/stats.rs": production(source)})
        self.assertFalse(report(sample))
        self.assertTrue(report(sample.replace('"SELECT COUNT(*) FROM repositories WHERE account_id = ?1"', "input")))

    def test_this_card_has_no_new_migration(self):
        files = [(f"{i:03}_schema.sql", b"SELECT 1;\r\n") for i in range(1, 44)]
        original = migration_hash(files)
        for extra in ("044_future.sql", "000_old.sql", "unversioned.sql", "sub/044_extra.sql"):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                migration_hash(files + [(extra, b"")])
        self.assertNotEqual(original, migration_hash(files[:-1] + [(files[-1][0], b"SELECT 1;\n")]))
        with self.assertRaises(ValueError):
            migration_hash(files[:-1])
        with self.assertRaises(ValueError):
            migration_hash(files + [("001_other.sql", b"")])
        ts = sources()["db/migrations.rs"]
        names = dict(files_under(MIGRATIONS))
        for old, new in [('"043"', '"044"'), ('"local_project_identity"', '"extra"')]:
            with self.subTest(change=new), self.assertRaises(ValueError):
                check_registry([new if t == old else t for t in ts], names)

    def test_contract_drift_without_touching_product_files(self):
        tree = sources()
        returns, _ = command_definitions(tree)
        registered = wiring.check(**wiring.source())
        with self.assertRaisesRegex(ValueError, "IPC/ACL"):
            check_ipc(registered | {"future_command"}, dict(returns, future_command="bool"))
        with self.assertRaisesRegex(ValueError, "返回类型"):
            check_ipc(registered, dict(returns, list_repositories="String"))
        with self.assertRaisesRegex(ValueError, "缺少基线命令"):
            check_ipc(registered - {"list_repositories"}, returns)
        shapes = dict(pair for ts in storage_files(tree).values() for pair in dto_shapes(ts))
        sample = '#[derive(Serialize)] #[serde(rename_all="camelCase")] struct TagItem { name: String }'
        shapes.update(dto_shapes(production(sample)))
        with self.assertRaisesRegex(ValueError, "存储返回字段"):
            check_shapes(shapes)


if __name__ == "__main__":
    import sys

    # 整合时可以重现改前红灯；discover 路径不导入 Git、不需要提交历史、也不解包到磁盘。
    if len(sys.argv) == 3 and sys.argv[1] == "--baseline":
        import io
        import subprocess
        import zipfile

        rev = sys.argv[2]
        if not re.fullmatch(r"[0-9a-f]{40}", rev):
            raise SystemExit("--baseline 需要完整的本地提交 ID")
        app = "apps/desktop/src-tauri/"
        members = [app + p for p in ("src", "permissions", "capabilities", "tauri.conf.json",
                    "gen/schemas/acl-manifests.json", "gen/schemas/capabilities.json")]
        members.append("packages/storage/migrations")
        archive = subprocess.check_output(["git", "-C", str(ROOT), "archive", "--format=zip", rev, "--", *members])
        with zipfile.ZipFile(io.BytesIO(archive)) as z:
            snapshot = zipfile.Path(z)
            wiring.APP = snapshot / app.rstrip("/")
            SRC = wiring.APP / "src"
            MIGRATIONS = snapshot / members[-1] / "fox"
            unittest.main(argv=[sys.argv[0], "-v"])
    else:
        unittest.main()
