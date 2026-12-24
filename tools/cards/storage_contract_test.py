"""默认验证工作树并实跑挂载的 storage:: 用例；--baseline 完整提交仅检查对应 Git 归档。"""
import hashlib
import posixpath
import re
import sys
import unittest
from functools import lru_cache
from pathlib import Path

if __package__:
    from . import sync_contract_test as wiring
    from .storage_contract_run import run_mounted_tests
    from .storage_contract_rust import (
        check_mounts, command_definitions, discovered_tests, dto_shapes, end, files_under,
        items, legacy, literal, module_items, normalized, production,
        production_sources, profiled, public_contracts, split_args, storage_files, tokens,
    )
    from .storage_contract_sql import SQL, code_units, sql_report
else:
    import sync_contract_test as wiring
    from storage_contract_run import run_mounted_tests
    from storage_contract_rust import (
        check_mounts, command_definitions, discovered_tests, dto_shapes, end, files_under,
        items, legacy, literal, module_items, normalized, production,
        production_sources, profiled, public_contracts, split_args, storage_files, tokens,
    )
    from storage_contract_sql import SQL, code_units, sql_report

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "apps/desktop/src-tauri/src"
MIGRATIONS = ROOT / "packages/storage/migrations/fox"

# 追加的接口和字段不是漂移。只声明调用方实际依赖的接缝；原卡完整清单见显式归档模式。
CORE_API = {
    "from_app_handle": "(&AppHandle)->Result<Self,String>",
    "database_path": "(&self)->&Path",
    "list_repository_page": "(&self,usize,usize,RepositoryListFilters<'_>)->Result<RepositoryListPage,String>",
    "get_repository_detail": "(&self,&str,&str)->Result<RepositoryDetailView,String>",
    "set_repository_tags": "(&self,&str,&str,&[String])->Result<RepositoryAnnotationView,String>",
    "search_repositories": "(&self,RepositorySearchOptions<'_>)->Result<AiSearchResponseData,String>",
}
CORE_IPC = {
    "list_repositories": ("RepositoryListRequest", "RepositoryListPage"),
    "get_repository_detail": ("RepositoryDetailRequest", "RepositoryDetailView"),
    "list_tags": ("ListTagsRequest", "Vec<TagItem>"),
    "save_repository_annotation": ("SaveRepositoryAnnotationRequest", "RepositoryAnnotationView"),
    "search_repositories": ("SearchRepositoriesRequest", "AiSearchResponseData"),
}
CORE_FIELDS = {
    "RepositoryListPage": "items:Vec<RepositoryListItem> total_count:usize limit:usize offset:usize",
    "RepositoryListItem": "id:String account_id:String full_name:String",
    "RepositoryDetailView": "repository_id:String account_id:String readme:Option<RepositoryReadmeView>",
    "RepositoryAnnotationView": "repository_id:String reading_status:String tags:Vec<TagItem>",
    "TagItem": "id:String name:String account_id:String",
    "AiSearchResponseData": "ai_enhanced:bool",
}
# 对应 QUERY / TX / LEDGER / BACKUP 行为；其余已挂载用例按完整 Rust 路径动态对账。
CORE_CASES = {
    "repository_pages_keep_account_fields_and_sort_before_pagination",
    "tag_batch_aborts_after_first_link_then_retries_without_duplicates",
    "ledger_01_confirmation_and_interrupted_settlement_reconcile_once",
    "backup_01_manual_changes_sources_tags_and_renames_survive_both_images",
}
MIGRATION_HASH = "8e593d70ea9610b5e30eb587bf429b77152cfbe1ae91fb5394240ca8b8f3efb4"
UPSTREAM_MIGRATION_HASH = "b81188d77b7585a2ffaa606db77fd250c41ae7ac836bbb44a97161e436c53b7d"
UPSTREAM_FILES = {"001_initial_schema.sql", "002_embedding_invalidation.sql", "003_embedding_dirty_queue.sql"}


@lru_cache(maxsize=2)
def sources(src=SRC):
    return production_sources(src)


@lru_cache(maxsize=2)
def mounted_modules(src):
    return check_mounts(src, sources(src))


def digest(records):
    return hashlib.sha256("\n".join(sorted(records)).encode()).hexdigest()


def contract_type(value):
    # 移入子模块后，已有类型可能改用全路径或 use 导入。
    return value.replace("crate::storage::", "").replace("storage::", "").replace(
        "tauri::AppHandle", "AppHandle").replace("std::path::Path", "Path")


def check_api(api):
    for name in ("AppStorage", *CORE_FIELDS):
        if not api.get(name, "").startswith("pubstruct" + name + ":"):
            raise ValueError(f"storage facade 缺少公开类型 {name}")
    for method, signature in CORE_API.items():
        key = "AppStorage::" + method
        if contract_type(api.get(key, "")) != "pubfn" + method + signature:
            raise ValueError(f"storage facade 缺少或改变公开方法 {key}")


def migration_hash(files):
    """验证编号连续无重号；哈希仅覆盖已经发布、不允许改名或改字节的前缀。"""
    rows = {}
    for name, data in files:
        m = re.fullmatch(r"([0-9]{3})_[A-Za-z0-9_]+\.sql", name)
        if not m or not (version := int(m[1])):
            raise ValueError(f"迁移文件名不合法：{name}")
        if version in rows:
            raise ValueError(f"重复迁移 {version:03}")
        rows[version] = name + ":" + hashlib.sha256(data).hexdigest()
    if len(rows) < 43 or rows.keys() != set(range(1, len(rows) + 1)):
        raise ValueError("须保留 001–043，后续迁移只能连续追加")
    return digest(rows[v] for v in range(1, 44))


def registry_rows(tree):
    regs = [(p, h) for p, ts in tree.items() for _, _, _, h, _ in module_items(ts)
            if h[:2] == ["const", "MIGRATIONS"]]
    if len(regs) != 1 or "=" not in regs[0][1]:
        raise ValueError("缺少唯一的迁移登记表")
    path, h = regs[0]
    rows = h[h.index("=") + 1:]
    if rows[:2] != ["&", "["] or end(rows, 1) != len(rows):
        raise ValueError("无法识别迁移登记表")
    return path, list(split_args(rows[2:-1]))


def migration_label(name):
    return "capture_reconcile_v2" if name == "041_capture_inbox_star.sql" else name[4:-4]


def check_registry(tree, names):
    path, rows = registry_rows(tree)
    if len(rows) != len(names):
        raise ValueError("迁移登记项必须逐一对应磁盘文件")
    directory = posixpath.join("apps/desktop/src-tauri/src", posixpath.dirname(path))
    for row, name in zip(rows, sorted(names)):
        if row[:2] != ["Migration", "{"] or end(row, 1) != len(row):
            raise ValueError(f"不是静态迁移登记项：{name}")
        pairs = list(split_args(row[2:-1]))
        fields = {f[0]: f[2:] for f in pairs if len(f) >= 3 and f[1] == ":"}
        inc = fields.get("sql", [])
        if (len(fields) != len(pairs) or fields.get("version") != ['"' + name[:3] + '"']
                or fields.get("name") != ['"' + migration_label(name) + '"']
                or inc[:3] != ["include_str", "!", "("] or inc[4:] not in ([")"], [",", ")"])
                or (target := literal(inc[3])) is None
                or posixpath.normpath(posixpath.join(directory, target)) != "packages/storage/migrations/fox/" + name):
            raise ValueError("迁移登记版本、名称、顺序或 include 路径变化：" + name)


def check_ipc(registered, returns, signatures=None):
    missing = CORE_IPC.keys() - registered
    if missing:
        raise ValueError(f"缺少基线命令：{sorted(missing)}")
    if registered != returns.keys():
        raise ValueError(f"生产命令定义与实际注册不一致：{sorted(registered ^ returns.keys())}")
    for cmd, (request, result) in CORE_IPC.items():
        if contract_type(returns[cmd]) != "Result<" + result + ",String>":
            raise ValueError(f"{cmd} 的公开返回类型变化")
        if signatures is not None and not re.search(
                r"[(,]request:(?:\w+::)*" + request + r"[,)]", signatures[cmd]):
            raise ValueError(f"{cmd} 的 request 参数名或类型变化")


def check_shapes(shapes):
    for name, required in CORE_FIELDS.items():
        attrs, _, fields = shapes.get(name, "").partition(":")
        missing = set(required.split()) - set(fields.split(";"))
        if missing or not re.search(r'[(,]rename_all="camelCase"[,)]', attrs):
            raise ValueError(f"存储返回字段或 serde 映射变化：{name} {sorted(missing)}")


class StorageSafety:
    """工作树与归档共用同一生产图扫描、SQL 规则和已发布迁移字节检查。"""

    app = wiring.APP
    migrations = MIGRATIONS

    @classmethod
    def setUpClass(cls):
        cls.src = cls.app / "src"
        cls.tree = sources(cls.src)

    def test_01_no_legacy_execution_in_production(self):
        actual = sorted({f"{p}: {v}" for p, ts in self.tree.items() for v in legacy(ts)})
        self.assertFalse(actual, "\n".join(actual))

    def test_02_parameterized_storage(self):
        problems = sql_report(self.tree)
        if problems:
            self.fail("\n".join(problems[:12]) + f"\n共 {len(problems)} 处")
        self.assertTrue(any(
            SQL.search(s) and re.search(r"\?|[:@$][A-Za-z_]\w*", s)
            for ts in storage_files(self.tree).values() for t in ts if (s := literal(t)) is not None
        ), "找不到绑定参数的生产 SQL")

    def test_03_migration_bytes_and_registry(self):
        files = dict(files_under(self.migrations))
        self.assertEqual(migration_hash((n, p.read_bytes()) for n, p in files.items()), MIGRATION_HASH,
                         "001–043 的旧迁移名或原始字节变化")
        other = dict(files_under(self.migrations.parent))
        self.assertFalse(UPSTREAM_FILES - other.keys(), "缺少上游历史迁移")
        self.assertEqual(digest(n + ":" + hashlib.sha256(other[n].read_bytes()).hexdigest() for n in UPSTREAM_FILES),
                         UPSTREAM_MIGRATION_HASH, "上游历史迁移原始字节变化")
        check_registry(self.tree, files)


class StorageContract(StorageSafety, unittest.TestCase):
    def test_reviewed_spend_scope_migration(self):
        file = self.migrations / "044_spend_scope_ledger.sql"
        self.assertEqual(hashlib.sha256(file.read_bytes()).hexdigest(),
                         "325aeef86dd620aa61ec36077b91b28edbf11b387344220c257764beba79be81")

    def test_00_facade_mounts_production_and_tests(self):
        cases = discovered_tests(mounted_modules(self.src))
        missing = CORE_CASES - cases
        self.assertFalse(missing, f"缺少已挂载、可执行的存储契约用例：{sorted(missing)}")

    def test_04_ipc_returns_and_acl(self):
        registered = wiring.check(**wiring.source(self.app, self.tree))
        check_ipc(registered, *command_definitions(self.tree))

    def test_05_public_storage_api_and_dtos(self):
        storage = storage_files(self.tree)
        check_api(public_contracts(storage))
        check_shapes(dict(pair for ts in storage.values() for pair in dto_shapes(ts)))


class OngoingContracts(unittest.TestCase):
    def test_sequential_migration_extends_but_cannot_rewrite_history(self):
        files = [(f"{i:03}_schema.sql", b"SELECT 1;\r\n") for i in range(1, 44)]
        extra = ("044_future.sql", b"SELECT 2;")
        self.assertEqual(migration_hash(files), migration_hash(files + [extra]))
        self.assertNotEqual(migration_hash(files), migration_hash([(files[0][0], b"SELECT 1;\n")] + files[1:]))
        for invalid in (files[1:], files + [("045_gap.sql", b"")], files + [extra, extra],
                        files + [("000_old.sql", b"")], files + [("sub/044_extra.sql", b"")]):
            with self.subTest(last=invalid[-1][0]), self.assertRaises(ValueError):
                migration_hash(invalid)

    def test_registry_follows_the_mounted_module_and_includes_the_append(self):
        names = ["043_prior.sql", "044_future.sql"]
        entries = ['Migration { name: "' + n[4:-4] + '", version: "' + n[:3] +
                   '", sql: include_str!("../../../../../../packages/storage/migrations/fox/' + n + '") }'
                   for n in names]

        def registry(rows):
            return {"db/catalog/versions.rs": production("const MIGRATIONS: &[Migration] = &[" +
                                                         ",".join(rows) + "];")}

        check_registry(registry(entries), names)
        for invalid in (entries[:-1], entries[::-1],
                        [entries[0], entries[1].replace("044_future.sql", "043_prior.sql")]):
            with self.subTest(rows=invalid), self.assertRaisesRegex(ValueError, "迁移登记"):
                check_registry(registry(invalid), names)

    def test_compatible_ipc_growth_requires_real_definition_and_acl(self):
        data = wiring.source()
        original = wiring.check(**data)
        returns, _ = command_definitions(sources())
        extended = original | {"future_command"}
        check_ipc(extended, dict(returns, future_command="bool"))
        with self.assertRaisesRegex(ValueError, "定义"):
            check_ipc(extended, returns)
        data["permission"]["commands"]["allow"].append("future_command")
        with self.assertRaisesRegex(ValueError, "TOML"):
            wiring.check(**data)

    def test_facade_accepts_new_methods_but_keeps_the_typed_page_entry(self):
        api = public_contracts(storage_files(sources()))
        check_api(dict(api, **{"AppStorage::future_page": "pubfnfuture_page(&self)->usize"}))
        for broken in (None, "pubfnlist_repository_page(&self)->String"):
            with self.subTest(signature=broken), self.assertRaisesRegex(ValueError, "list_repository_page"):
                sample = dict(api)
                del sample["AppStorage::list_repository_page"]
                if broken:
                    sample["AppStorage::list_repository_page"] = broken
                check_api(sample)

    def test_new_dto_field_preserves_the_published_page_contract(self):
        shapes = dict(pair for ts in storage_files(sources()).values() for pair in dto_shapes(ts))
        original = shapes["RepositoryListPage"]
        check_shapes(dict(shapes, RepositoryListPage=original + ";new_hint:Option<String>"))
        for broken in (original.replace("total_count:usize", "total_count:String"),
                       original.replace("camelCase", "snake_case")):
            with self.subTest(shape=broken), self.assertRaisesRegex(ValueError, "字段"):
                check_shapes(dict(shapes, RepositoryListPage=broken))

    def test_directory_facade_and_nested_cases_follow_real_mounts(self):
        import io
        import zipfile

        def mounted(mod):
            with zipfile.ZipFile(io.BytesIO(), "w") as z:
                for path, body in {
                    "lib.rs": "mod storage;", "main.rs": "",
                    "storage/mod.rs": "mod queries; #[cfg(test)] mod tests;",
                    "storage/queries.rs": "fn query() {}",
                    "storage/tests.rs": mod,
                    "storage/tests/pages.rs": "#[test] fn page_case() {}",
                }.items():
                    z.writestr(path, body)
                src = zipfile.Path(z)
                return discovered_tests(check_mounts(src, production_sources(src)))

        self.assertEqual(mounted("mod pages; #[test] fn another_case() {}"), {"page_case", "another_case"})
        with self.assertRaisesRegex(ValueError, "未挂载"):
            mounted("mod pages {}")

    def test_sql_sources_and_bindings_in_a_new_mounted_storage_module(self):
        import io
        import zipfile

        def report(body):
            with zipfile.ZipFile(io.BytesIO(), "w") as z:
                for path, code in {
                    "main.rs": "", "lib.rs": "mod storage;", "storage.rs": "mod next;",
                    "storage/next.rs": "mod pages;",
                    "storage/next/pages.rs": "fn load(input: &str) {" + body + ";}",
                }.items():
                    z.writestr(path, code)
                src = zipfile.Path(z)
                tree = production_sources(src)
                check_mounts(src, tree)
                return sql_report(tree)

        self.assertFalse(report('db.query_row("SELECT id FROM tags WHERE name=?1", [input], read)'))
        self.assertFalse(report("""db.query_row("SELECT '?1' /* :comment */", [], read)"""))
        for bad in ('db.prepare(input)', 'let tail = input; db.execute(&format!("DELETE FROM tags {tail}"), [])',
                    'db.query_row("SELECT id FROM tags WHERE name=?1", [], read)',
                    'let sql = "SELECT id FROM tags WHERE name=:name"; db.query_row(sql, params![], read)'):
            with self.subTest(bad=bad):
                self.assertTrue(report(bad), bad)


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

        def check(facade, test_mod="mod child;", root="mod storage;", main=""):
            with zipfile.ZipFile(io.BytesIO(), "w") as z:
                for p, src in {
                    "lib.rs": root, "main.rs": main, "storage.rs": facade,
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
        with self.assertRaisesRegex(ValueError, "facade"):
            check(good, root="#[cfg(test)] mod storage;", main="mod storage;")
        for facade, test_mod, root in (
            ("// mod domain;\n#[cfg(test)] mod tests;", "mod child;", "mod storage;"),
            ("#[cfg(test)] mod domain; #[cfg(test)] mod tests;", "mod child;", "mod storage;"),
            ("mod domain; mod tests;", "mod child;", "mod storage;"),
            (good, "mod child {}", "mod storage;"),
            (good, "#[cfg(not(test))] mod child;", "mod storage;"),
            (good, "mod child;", "#[cfg(test)] mod storage;"),
            (good, "mod child;", "#[cfg(any())] mod storage;"),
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
        self.assertNotIn("Model", public_contracts({
            "storage/mod.rs": production("mod lib;"), "storage/lib.rs": child,
        }))
        for facade in ("mod models;", "mod models; use models::*;",
                       "mod models; #[cfg(test)] pub use models::*;"):
            self.assertNotIn("Model", api(facade))
        wrong_owner = public_contracts({"storage.rs": production(
            "impl Other { pub fn count(&self) -> usize {0} } #[cfg(test)] impl AppStorage {pub fn count(&self) -> usize {0}}")})
        self.assertNotIn("AppStorage::count", wrong_owner)

    def test_directory_modules_preserve_sql_adapter_visibility_and_order_proof(self):
        adapter = production("pub(super) fn aggregate(db: &Connection, sql: &str) { db.prepare(sql); }")
        for facade in ("storage.rs", "storage/mod.rs"):
            with self.subTest(facade=facade):
                self.assertTrue(any("不能对 storage 外公开" in p for p in sql_report({facade: adapter})))

        read = production('fn page(kind: &str) { let order = crate::ranking_query::personal_ranking_order_clause(kind)?;'
                          'db.prepare(&format!("SELECT id FROM tags ORDER BY {order}")); }')
        builder = ('fn personal_ranking_order_clause(kind: &str) -> Result<&str, &str> {'
                   'match kind { "id" => Ok("id"), _ => Err("unsupported"), } }')
        for path in ("ranking_query.rs", "ranking_query/mod.rs"):
            with self.subTest(path=path):
                self.assertFalse(sql_report({path: production(builder), "storage/pages.rs": read}))
                self.assertTrue(sql_report({path: production(builder.replace('Ok("id")', "Ok(kind)")),
                                            "storage/pages.rs": read}))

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

    def test_published_migrations_and_registry_cannot_drift(self):
        files = [(f"{i:03}_schema.sql", b"SELECT 1;\r\n") for i in range(1, 44)]
        original = migration_hash(files)
        for extra in ("000_old.sql", "unversioned.sql", "sub/044_extra.sql"):
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                migration_hash(files + [(extra, b"")])
        self.assertNotEqual(original, migration_hash(files[:-1] + [(files[-1][0], b"SELECT 1;\n")]))
        with self.assertRaises(ValueError):
            migration_hash(files[:-1])
        with self.assertRaises(ValueError):
            migration_hash(files + [("001_other.sql", b"")])
        tree = sources()
        names = dict(files_under(MIGRATIONS))
        for old, new in [('"043"', '"044"'), ('"local_project_identity"', '"extra"')]:
            with self.subTest(change=new), self.assertRaises(ValueError):
                check_registry({p: [new if t == old else t for t in ts] for p, ts in tree.items()}, names)

    def test_contract_drift_without_touching_product_files(self):
        tree = sources()
        returns, _ = command_definitions(tree)
        registered = wiring.check(**wiring.source())
        with self.assertRaisesRegex(ValueError, "定义"):
            check_ipc(registered, dict(returns, future_command="bool"))
        with self.assertRaisesRegex(ValueError, "返回类型"):
            check_ipc(registered, dict(returns, list_repositories="String"))
        with self.assertRaisesRegex(ValueError, "缺少基线命令"):
            check_ipc(registered - {"list_repositories"}, returns)
        _, signatures = command_definitions(tree)
        changed = signatures["list_repositories"].replace("request:", "renamed:")
        with self.assertRaisesRegex(ValueError, "request"):
            check_ipc(registered, returns, dict(signatures, list_repositories=changed))
        shapes = dict(pair for ts in storage_files(tree).values() for pair in dto_shapes(ts))
        sample = '#[derive(Serialize)] #[serde(rename_all="camelCase")] struct TagItem { name: String }'
        shapes.update(dto_shapes(production(sample)))
        with self.assertRaisesRegex(ValueError, "存储返回字段"):
            check_shapes(shapes)


def main(argv):
    if argv[1:2] == ["--baseline"]:
        if len(argv) != 3:
            print("--baseline 需要一个完整的本地提交 ID", file=sys.stderr)
            return 2
        if __package__:
            from .storage_contract_snapshot import run
        else:
            from storage_contract_snapshot import run
        return run(sys.modules[__name__], argv[2])

    program = unittest.main(module=sys.modules[__name__], argv=argv, exit=False)
    if not program.result.wasSuccessful():
        return 1
    # unittest discover 只跑结构门禁；直接运行本入口还要对账同一工作树的 Cargo 结果。
    run_mounted_tests(ROOT, mounted_modules(SRC))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
