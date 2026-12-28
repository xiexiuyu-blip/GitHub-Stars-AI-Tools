"""仅解析仓库中的命令接线。反例在内存里变更，不改产品权限或生成文件。"""
import json
from pathlib import Path
import re
import unittest

if __package__:
    from .storage_contract_rust import end, exported_paths, module_items, module_scope, production, production_sources, split_args
else:
    from storage_contract_rust import end, exported_paths, module_items, module_scope, production, production_sources, split_args

try:
    import tomllib
except ModuleNotFoundError:  # Python 3.10
    tomllib = None

APP = Path(__file__).resolve().parents[2] / "apps/desktop/src-tauri"
ALLOW = "allow-gsat-commands"
SYNC = "sync_github_stars"
PROBE = "arch_sync_forbidden_probe"
# 即使同时删除注册和两份授权，下列旧入口也不能静默消失。
KEEP = set("""
sync_github_stars get_github_auth_state save_github_token clear_github_token
get_local_api_search_token rotate_local_api_search_token
get_local_api_capture_token rotate_local_api_capture_token
get_app_settings save_app_settings clear_app_settings check_runtime_readiness
fetch_repository_readmes fetch_repository_readme get_repository_detail
list_repositories list_repository_languages get_repository_filter_counts list_tags
get_repository_annotation list_github_recommendation_candidates get_dashboard_stats
list_library_view get_library_detail get_item_progress retry_item_step list_scenarios get_today_view
retry_failed_ai_jobs regenerate_library_card generate_repository_ai_document
batch_generate_repository_ai_documents star_github_recommendation_candidate
star_github_ranking_repository star_inbox_repository reconcile_inbox_repository fetch_github_ranking_readme fetch_github_recommendation_readme
get_backup_status list_backups create_backup_now request_restore_backup create_dev_backup
import_annotation_gist export_annotation_gist import_repository_library_gist
export_repository_library_gist export_library_markdown export_library_csv
""".split())


def permission_310(text):
    # 只接受仓内单条权限和双引号命令数组。出现其他 TOML 结构时必须报错，不能略过。
    match = re.fullmatch(
        r'\s*\[\[permission\]\]\s+identifier\s*=\s*("[-\w]+")\s+'
        r'description\s*=\s*("[^"\n]*")\s+commands\.allow\s*=\s*\[([^]]*)\]\s*', text)
    if not match:
        raise ValueError("Python 3.10 无法识别此权限格式，请核对 gsat-commands.toml")
    identifier, description, items = match.groups()
    return {"identifier": json.loads(identifier), "description": json.loads(description),
            "commands": {"allow": json.loads("[" + items.rstrip().removesuffix(",") + "]")}}


def source(app=None, tree=None):
    app = APP if app is None else app

    def read(name):
        return json.loads((app / name).read_text(encoding="utf-8"))

    text = (app / "permissions/gsat-commands.toml").read_text(encoding="utf-8")
    permissions = tomllib.loads(text)["permission"] if tomllib else [permission_310(text)]
    return dict(rust=production_sources(app / "src") if tree is None else tree,
                permission=next(p for p in permissions if p["identifier"] == ALLOW),
                acl=read("gen/schemas/acl-manifests.json")["__app-acl__"]["permissions"][ALLOW],
                capability=read("capabilities/default.json"),
                generated=read("gen/schemas/capabilities.json")["main-window"],
                app=read("tauri.conf.json")["app"])


def declarations(tree):
    for path, code in tree.items():
        if path != "main.rs":  # 二进制入口与库不是同一个名字空间
            ts = production(code) if isinstance(code, str) else code
            yield from module_items(ts, module_scope(path))


def relative(scope, path):
    if path[:1] == ("crate",):
        return path[1:]
    if path[:1] == ("self",):
        path = path[1:]
    while path[:1] == ("super",):
        scope, path = scope[:-1], path[1:]
    return scope + path


def startup_bodies(tree):
    """从公开的 crate::run 跟随普通函数调用与重导出；未调用函数里的注册表不算。"""
    functions, aliases = {}, {}
    for scope, _, vis, h, body in declarations(tree):
        if body is not None and h[0] in {"fn", "async", "unsafe"} and "fn" in h:
            functions[scope + (h[h.index("fn")+1],)] = (vis, body)
        elif h[0] == "use":
            for path, name in exported_paths(h[1:]):
                if name != "*":
                    aliases[scope + (name,)] = (vis, relative(scope, path))

    def resolve(path, public=False):
        seen = set()
        while path not in seen and path not in functions:
            seen.add(path)
            for n in range(len(path), 0, -1):
                entry = aliases.get(path[:n])
                if entry and (not public or entry[0] == "pub"):
                    path = entry[1] + path[n:]
                    break
            else:
                return None
        if path in functions and (not public or functions[path][0] == "pub"):
            return path
        return None

    entry = resolve(("run",), public=True)
    if not entry:
        raise ValueError("缺少可达的公开 run 入口")
    pending, visited = [entry], set()
    while pending:
        key = pending.pop()
        if key in visited:
            continue
        visited.add(key)
        body = functions[key][1]
        yield body
        for i, token in enumerate(body):
            if token != "(" or not i or not body[i-1].isidentifier():
                continue
            start = i-1
            while start >= 2 and body[start-1] == "::" and body[start-2].isidentifier():
                start -= 2
            if body[start-1:start] != ["."]:
                callee = resolve(relative(key[:-1], tuple(body[start:i:2])))
                if callee:
                    pending.append(callee)


def registration(rust):
    tables = []
    for body in startup_bodies(rust):
        for i, t in enumerate(body):
            if t != "invoke_handler" or body[i-1:i] != ["."]:
                continue
            if body[i+1:i+7] != ["(", "tauri", "::", "generate_handler", "!", "["]:
                raise ValueError("新增的命令注册形式需要核实")
            stop = end(body, i+6)
            if body[stop:stop+1] != [")"]:
                raise ValueError("无法确定完整的命令表")
            commands = []
            for path in split_args(body[i+7:stop-1]):
                if not path or len(path) % 2 != 1 or not all(p.isidentifier() for p in path[::2]) or any(
                        t != "::" for t in path[1::2]):
                    raise ValueError("新增的命令注册形式需要核实")
                commands.append(path[-1])
            tables.append(commands)
    if len(tables) != 1:
        raise ValueError("无法确定 run 实际挂载的唯一命令表")
    if SYNC not in tables[0]:
        raise ValueError("缺少同步处理器注册")
    return tables[0]


def check(rust, permission, acl, capability, generated, app):
    commands = registration(rust)
    registered = set(commands)
    if len(commands) != len(registered) or PROBE in registered or not KEEP <= registered:
        raise ValueError(f"重复注册、探针泄漏或兼容入口缺失 {sorted(KEEP - registered)}")
    for label, grant in [("TOML", permission), ("生成 ACL", acl)]:
        allowed = grant["commands"]["allow"]
        if (grant["identifier"] != ALLOW or grant["commands"].get("deny")
                or len(set(allowed)) != len(allowed) or registered != set(allowed)):
            raise ValueError(f"{label} 与注册不一致 {sorted(registered ^ set(allowed))}")
    if "main" not in [w.get("label", "main") for w in app["windows"]]:
        raise ValueError("缺少 main 窗口")
    selected = app["security"].get("capabilities", [])
    if selected and "main-window" not in selected:
        raise ValueError("未启用主窗口能力")
    for cap in (capability, generated):
        if (cap["identifier"] != "main-window" or cap["windows"] != ["main"]
                or cap.get("webviews") or cap.get("remote") or not cap.get("local", True)
                or not {ALLOW, "core:default"} <= set(cap["permissions"])
                or set(cap["permissions"]) != set(generated["permissions"])):
            raise ValueError("主窗口能力或作用域不一致")
    return registered


class SyncWiring(unittest.TestCase):
    def test_only_the_mounted_application_handler_counts_after_a_split(self):
        tree = {
            "lib.rs": "mod startup; pub use startup::run;",
            "startup.rs": "pub fn run() { handlers::install(builder); } mod handlers;",
            "startup/handlers.rs": """
                pub(super) fn install(b: Builder) {
                    b.invoke_handler(tauri::generate_handler![commands::sync_github_stars, other]);
                }
                fn unused(b: Builder) { b.invoke_handler(tauri::generate_handler![decoy]); }
            """,
        }
        self.assertEqual(registration(tree), [SYNC, "other"])
        for bad in (tree["startup.rs"].replace("handlers::install(builder)", "unrelated()"),
                    tree["startup.rs"].replace("handlers::install(builder)", 'log("handlers::install(builder)")')):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                registration(dict(tree, **{"startup.rs": bad}))

    def test_permission_compatibility(self):
        text = (APP / "permissions/gsat-commands.toml").read_text(encoding="utf-8")
        self.assertEqual(permission_310(text), source()["permission"])
        with self.assertRaises(ValueError):
            permission_310(text + '\ncommands.deny = ["sync_github_stars"]')

    def test_broken_samples(self):
        for layer, error in [("permission", "TOML"), ("acl", "生成 ACL"), ("rust", "处理器注册"),
                             ("capability", "主窗口"), ("generated", "主窗口"), ("deny", "生成 ACL")]:
            with self.subTest(layer=layer):
                sample = source()
                if layer == "rust":
                    sample[layer] = {path: [PROBE if t == SYNC else t for t in ts]
                                     for path, ts in sample[layer].items()}
                elif layer in ("permission", "acl"):
                    sample[layer]["commands"]["allow"].remove(SYNC)
                elif layer == "deny":
                    sample["acl"]["commands"]["deny"] = [SYNC]
                elif layer == "capability":
                    sample[layer]["permissions"].remove(ALLOW)
                else:
                    sample[layer]["windows"] = ["other"]
                with self.assertRaisesRegex(ValueError, error):
                    check(**sample)

    def assert_ordered(self, source_text, *pieces):
        code = re.sub(r"\s+", "", re.sub(r"//[^\n]*", "", source_text))
        cursor = 0
        for piece in pieces:
            at = code.find(piece, cursor)
            self.assertGreaterEqual(at, 0, f"同步通知接线或顺序变更，请核对 {piece}")
            cursor = at + len(piece)

    def test_command_delivers_the_two_stages(self):
        # 真正的回滚、先提交后通知、后处理对象由 Rust 文件库测试验证。
        # 再锁定生产命令装配、两个通知出口和同一事务，防止绕过已测试模块。
        rust = source()["rust"]
        def unit(prefix):
            matches = ["".join(h + body) for _, _, _, h, body in declarations(rust)
                       if h[:len(prefix)] == prefix and body is not None]
            self.assertEqual(len(matches), 1, f"缺少唯一的生产声明：{prefix}")
            return matches[0]

        command = unit(["async", "fn", SYNC])
        worker = unit(["fn", "sync_github_stars_worker"])
        self.assert_ordered(command, "request_id:Option<u32>",
                            "sync_handle(AppStorage::from_app_handle(&app_handle)?)?;",
                            "sync_github_stars_worker(app_handle,request_id,storage)")
        self.assert_ordered(unit(["fn", "sync_handle"]), "storage.bind_github()")
        self.assertNotIn("upsert_github_account", worker)
        self.assert_ordered(worker, "storage.check_github()?;", "auth::require_github_token()",
                            "verify_github_token_for_required_action(&storage,&token)?",
                            "ifstorage.check_github()?!=account_id",
                            "github::star_reconciliation_lock(", "letguard=lock.lock()",
                            "collect_authoritative_star_pages(", "storage.check_github()?;",
                            "github::fetch_starred_repositories_page(", "storage.check_github()?;",
                            "Ok(page_items)})?;", "_active=storage.generation().enter()?;",
                            "repository_snapshot::finish(&storage,account_id.clone(),user.login,request_id,&repositories,",
                            "|completed|{drop(guard);ifstorage.check_github().is_ok(){emit_task_progress(&app_handle,completed)}}",
                            "|created_ids,on_scenarios_changed|{ifstorage.check_github().is_err(){return;}run_post_sync_steps(",
                            "PostSyncFlow{on_scenarios_changed,storage:&storage,account_id:&account_id,",
                            "},created_ids,", "ifstorage.check_github().is_ok(){let_=app_handle.emit(SYNC_SCENARIOS_CHANGED_EVENT,commit)",
                            "storage.check_github()?;", "Ok(result)")
        folder = APP / "src/repository_snapshot"
        flow = (folder / "mod.rs").read_text(encoding="utf-8")
        self.assert_ordered(flow.split("fn commit_snapshot(", 1)[1].split("\n}", 1)[0],
                            "Snapshot::validate(account,rows)?", "store::commit(storage,account,&snapshot)")
        self.assert_ordered(flow.split("fn finish(", 1)[1].split("\n}", 1)[0],
                            "letreceipt=commit_snapshot(storage,&account_id,rows)?;",
                            'TaskProgressEvent::succeeded("sync-stars","sync",',
                            "completed.sync_commit=request_id.map(", "account_id:account_id.clone()",
                            "emit_done(completed)", "follow(&receipt.created_ids,",
                            "scenarios_changed=true", "ifletSome(commit)=&commit",
                            "emit_scenarios(commit)", "Ok(StarSyncSummary{")
        store = (folder / "store.rs").read_text(encoding="utf-8")
        self.assert_ordered(store.split("fn write_snapshot(", 1)[1].split("\n}", 1)[0],
                            "sources::preserve(tx,", "release_names(tx,", "write_rows(tx,", "changes::record(tx,")
        self.assert_ordered(store.split("fn store_one(", 1)[1].split("\n}", 1)[0],
                            "Snapshot::validate(", "write_snapshot(tx,account,&snapshot,&previous)")
        self.assert_ordered(store.split("fn commit(", 1)[1].split("\n}", 1)[0],
                            "_active=storage.generation().enter()?;",
                            "transaction_with_behavior(TransactionBehavior::Immediate)",
                            "storage.check_session_in(&tx,Some(account))?;",
                            "read_states(&tx,account)", "write_snapshot(&tx,account,snapshot,&previous)",
                            "mark_removed(&tx,", "read_states(&tx,account)",
                            "durable_followups::store::record(&tx,account,&created_ids,&removed,active_count)?;",
                            "tx.commit()", "Ok(receipt)")
        setup = ["".join(body) for body in startup_bodies(rust) if "apply_pending_restore_at_startup" in body]
        self.assertEqual(len(setup), 1, "恢复检查未在实际启动路径装配")
        self.assert_ordered(setup[0],
                            "AppStorage::claim_process(app)?;",
                            "ifstorage::local_clear::PROCESS.resume(",
                            "AppStorage::database_path_from_app_handle(app)?",
                            "returnOk(Startup::Clearing);",
                            "letrestore_ready=apply_pending_restore_at_startup(app)?;",
                            "if!restore_ready{returnOk(Startup::RestoreFailed);}",
                            "AppStorage::activate_process(app)?;",
                            "letstorage=AppStorage::from_app_handle(app)?;",
                            "spend_guard::ledger::recover(storage.database_path())?;",
                            "spend_guard::install(&storage)?;", "Ok(Startup::Ready(storage))")
        self.assert_ordered(unit(["fn", "run_post_sync_steps"]),
                            "steps.resume_pending()", "steps.refresh_other_readmes(")
        self.assert_ordered(unit(["impl", "PostSyncSteps", "for", "PostSyncFlow"]),
                            "fnresume_pending(", "Some(durable_followups::after_commit(self))")

    def test_startup_error_stops_services_and_has_no_main_window_permissions(self):
        content = source()
        bodies = ["".join(body) for body in startup_bodies(content["rust"])]
        setup, = [body for body in bodies if ".setup(" in body and "prepare_startup(" in body]
        self.assert_ordered(setup,
                            ".setup(|app|{", "enforce_dev_data_isolation(app.handle())?;",
                            "letstorage=matchprepare_startup(app.handle()){",
                            "Ok(Startup::Ready(storage))=>storage,",
                            "Ok(Startup::Clearing)=>returnOk(()),",
                            "Ok(Startup::RestoreFailed)=>{returncommands::backup::show_failed_restore(app.handle())}",
                            "Err(_)=>returncommands::backup::show_failed_startup(app.handle()),",
                            "start_embedding_maintenance(", "local_api::start_if_enabled(",
                            "jobs::start_worker_for_storage(&storage,", "durable_followups::start(storage);",
                            "start_auto_backup(")
        for key in ("generated", "capability"):
            self.assertEqual(content[key]["windows"], ["main"])
        html = (APP.parent / "public/startup-error.html").read_text(encoding="utf-8")
        self.assertIn("没有启动同步、AI 任务或本机接口", html)
        self.assertIn("完全退出", html)
        self.assertNotRegex(html.lower(), r"<(?:script|a |link|img|iframe|meta[^>]+refresh)|https?:|invoke")

    def test_macos_notice_is_a_local_main_window_command(self):
        self.assertIn("macos_update_notice", check(**source()))

    def test_project_wiring(self):
        check(**source())
