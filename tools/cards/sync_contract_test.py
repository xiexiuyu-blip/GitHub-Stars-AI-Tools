"""仅解析仓库中的命令接线。反例在内存里变更，不改产品权限或生成文件。"""
import json
from pathlib import Path
import re
import unittest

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


def source():
    def read(name):
        return json.loads((APP / name).read_text(encoding="utf-8"))

    text = (APP / "permissions/gsat-commands.toml").read_text(encoding="utf-8")
    permissions = tomllib.loads(text)["permission"] if tomllib else [permission_310(text)]
    rust = (APP / "src/lib.rs").read_text(encoding="utf-8")
    rust += "\n" + (APP / "src/sync_commands.rs").read_text(encoding="utf-8")
    return dict(rust=rust,
                permission=next(p for p in permissions if p["identifier"] == ALLOW),
                acl=read("gen/schemas/acl-manifests.json")["__app-acl__"]["permissions"][ALLOW],
                capability=read("capabilities/default.json"),
                generated=read("gen/schemas/capabilities.json")["main-window"],
                app=read("tauri.conf.json")["app"])


def registration(rust):
    # 锁定 run 实际装配的宏，拒绝把测试、注释或其他命令同名字符串算作注册。
    code = re.sub(r"//[^\n]*|/\*.*?\*/", "", rust.split("pub fn run() {", 1)[1].split("\n}", 1)[0],
                  flags=re.S)
    matches = re.findall(r"\.invoke_handler\s*\(\s*tauri::generate_handler!\s*\[([^]]*)\]\s*\)", code)
    if len(matches) != 1:
        raise ValueError("无法确定 run 中的命令表")
    paths = [word.strip() for word in matches[0].rstrip().rstrip(",").split(",")]
    if any(not re.fullmatch(r"\w+(?:::\w+)*", path) for path in paths):
        raise ValueError("新增的命令注册形式需要核实")
    if SYNC not in paths:
        raise ValueError("缺少同步处理器注册")
    return [path.split("::")[-1] for path in paths]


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
                    sample[layer] = re.sub(r"(?m)^\s*sync_github_stars\s*,", "\n // sync_github_stars,",
                                           sample[layer])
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
        command = rust.split("async fn sync_github_stars(", 1)[1].split("\n}", 1)[0]
        worker = rust.split("fn sync_github_stars_worker(", 1)[1].split("\n}", 1)[0]
        self.assert_ordered(command, "request_id:Option<u32>",
                            "sync_github_stars_worker(app_handle,request_id)")
        self.assert_ordered(worker, "github::star_reconciliation_lock(", "letguard=lock.lock()", "collect_authoritative_star_pages(", "Ok(page_items)})?;",
                            "repository_snapshot::finish(&storage,account_id.clone(),user.login,request_id,&repositories,",
                            "|completed|{drop(guard);emit_task_progress(&app_handle,completed)}",
                            "|created_ids,on_scenarios_changed|{run_post_sync_steps(",
                            "PostSyncFlow{on_scenarios_changed,storage:&storage,account_id:&account_id,",
                            "},created_ids,", "app_handle.emit(SYNC_SCENARIOS_CHANGED_EVENT,commit)")
        folder = APP / "src/repository_snapshot"
        flow = (folder / "mod.rs").read_text(encoding="utf-8")
        self.assert_ordered(flow.split("fn commit_snapshot(", 1)[1].split("\n}", 1)[0],
                            "Snapshot::validate(account,rows)?", "store::commit(storage.database_path(),account,&snapshot)")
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
                            "transaction_with_behavior(TransactionBehavior::Immediate)",
                            "read_states(&tx,account)", "write_snapshot(&tx,account,snapshot,&previous)",
                            "mark_removed(&tx,", "read_states(&tx,account)",
                            "durable_followups::store::record(&tx,account,&created_ids,&removed,active_count)?;",
                            "tx.commit()", "Ok(receipt)")
        self.assert_ordered(rust.split("pub fn run() {", 1)[1].split("\n}", 1)[0],
                            "letrestore_ready=apply_pending_restore_at_startup(app.handle())?;",
                            "ifletOk(storage)=AppStorage::from_app_handle(app.handle())",
                            "ifrestore_ready{durable_followups::start(storage);}")
        self.assert_ordered(rust.split("fn run_post_sync_steps(", 1)[1].split("\n}", 1)[0],
                            "steps.resume_pending()", "steps.refresh_other_readmes(")
        self.assert_ordered(rust.split("impl PostSyncSteps for PostSyncFlow", 1)[1].split("\n}", 1)[0],
                            "fnresume_pending(", "Some(durable_followups::after_commit(self))")

    def test_macos_notice_is_a_local_main_window_command(self):
        self.assertIn("macos_update_notice", check(**source()))

    def test_project_wiring(self):
        check(**source())
