"""ARCH-03.4B 契约。日常 discover 不依赖 Git 历史，也不永久冻结整个前端。

卡片验收：--baseline <下列完整 SHA>，比较本地提交与实际工作树（含未跟踪文件）。
归档复核可加 --candidate <候选完整 SHA>。缺对象返回 2，不 fetch、不回退到 HEAD。
"""
import argparse
from copy import deepcopy
from contextlib import contextmanager, nullcontext
from difflib import SequenceMatcher
from importlib import import_module
from hashlib import sha256
from io import BytesIO
import os
from pathlib import Path
import re
import subprocess
import sys
import unittest
import zipfile

if __package__:
    from . import command_contract_test as ipc, storage_contract_test as storage
    from . import storage_contract_rust as rust
else:
    import command_contract_test as ipc
    import storage_contract_test as storage
    import storage_contract_rust as rust


ROOT = Path(__file__).resolve().parents[2]
BASE = "e5781808aeaceb36efce9d40db242bf59559b4da"
APP = "apps/desktop/src-tauri"
SRC = APP + "/src/"
FOX = "packages/storage/migrations/fox"
DOMAINS = ("inbox_fetch", "rankings_live", "web_fetch")
SCRIPTS = {"tools/cards/arch03_contract_test.py", "tools/cards/arch03_2_transport_test.py"}
DOCS = {"docs/ARCHITECTURE.md", "docs/ROADMAP.md", "docs/TEST_PLAN.md",
        "docs/backlog/engineering.md", "docs/plans/next-cycle.md"}
LIB, FIXTURE = SRC + "lib.rs", SRC + "http_fixture.rs"
MANIFEST, LOCK = APP + "/Cargo.toml", APP + "/Cargo.lock"
TEST_SOURCES = {"http_fixture.rs", *(d + "/transport_tests.rs" for d in DOMAINS)}
ALLOWED = (DOCS | SCRIPTS | {LIB, MANIFEST, LOCK}
           | {SRC + d + ".rs" for d in DOMAINS} | {SRC + p for p in TEST_SOURCES})
DEV_CRATES = {"rcgen", "rustls"}  # 已审的夹具直接依赖，不放行整个 dev-dependencies 表。
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
GOLD = "tools/cards/fixtures/main-window-ipc.txt"
GOLD_SHA256 = "823ad39694d28994187f5b9f0af846480d8dc275be699c720f128ee785389c2f"
EVENTS = {
    "SYNC_SCENARIOS_CHANGED_EVENT": '"sync-scenarios-changed"',
    "TASK_PROGRESS_EVENT": '"task-progress"',
    "AI_STREAM_EVENT": '"ai-stream"',
    "EMBEDDING_RUNTIME_EVENT": '"embedding-runtime-status"',
}
# 只归档读取器要打开的输入。其余受保护文件用 Git 比较，包括新增、删除、改名和文件模式。
INPUTS = [SRC.rstrip("/"), FOX, GOLD, MANIFEST, LOCK, *(APP + "/" + p for p in (
    "permissions", "capabilities", "tauri.conf.json", "gen/schemas/acl-manifests.json",
    "gen/schemas/capabilities.json"))]


class BaselineUnavailable(ValueError):
    pass


def git(*args):
    # 即使在 partial clone 也不隐式获取对象。不要调用外部 diff/textconv 或 fsmonitor。
    return subprocess.check_output([
        "git", "--no-optional-locks", "--no-replace-objects", "-c", "protocol.allow=never",
        "-c", "core.fsmonitor=false", "-C", str(ROOT), *args,
    ], env={**os.environ, "GIT_NO_LAZY_FETCH": "1", "GIT_TERMINAL_PROMPT": "0"})


def local_commit(rev):
    if not re.fullmatch(r"[0-9a-f]{40}", rev):
        raise BaselineUnavailable("需要完整的本地提交 ID，不接受 HEAD、分支、标签或短 SHA")
    try:
        if git("cat-file", "-t", rev).strip() == b"commit":
            return rev
    except (OSError, subprocess.CalledProcessError) as exc:
        raise BaselineUnavailable(f"本地缺少提交 {rev}；浅克隆的卡片复核需事先提供该对象") from exc
    raise BaselineUnavailable(f"{rev} 不是提交对象")


@contextmanager
def archive(rev, paths):
    local_commit(rev)
    data = git("archive", "--format=zip", rev, "--", *paths)
    with zipfile.ZipFile(BytesIO(data)) as z:
        yield zipfile.Path(z)


def domain_path(path):
    return next((d for d in DOMAINS if path == d + ".rs" or
                 (path.startswith(d + "/") and path.endswith(".rs"))), None)


def forbidden(paths):
    return sorted(set(paths) - ALLOWED)


def changed_paths(base, candidate):
    opts = ["diff", "--no-ext-diff", "--no-textconv", "--no-renames", "--ignore-submodules=none",
            "--name-only", "-z"]
    if candidate:
        outputs = [git(*opts, base, candidate, "--")]
    else:
        outputs = [git(*opts, base, "--"), git(*opts, "--cached", base, "--"),
                   git("ls-files", "--others", "--exclude-standard", "-z")]
    return {os.fsdecode(p) for output in outputs for p in output.split(b"\0") if p}


def fixture_mount(text, present):
    mounts = [(a, v, b) for a, v, h, b in rust.items(list(rust.tokens(text)))
              if h == ["mod", "http_fixture"]]
    if mounts != ([([["cfg", "(", "test", ")"]], "", None)] if present else []):
        raise ValueError("http_fixture.rs 必须与 crate 根唯一的私有 #[cfg(test)] mod http_fixture; 配对")


def check_lib(old, new, present):
    fixture_mount(new, present)
    # 同时核对原文：只移除那一条真实顶层声明；不忽略其它测试、注释或启动代码的改写。
    removed, n = re.subn(r"(?m)^#\[cfg\(test\)\](?:[ \t]+|\n)mod http_fixture;[ \t]*(?:\n|\Z)", "", new)
    if n != int(present) or removed != old:
        raise ValueError("lib.rs 除测试夹具声明外必须与基线相同")


def toml(text):
    for module in ("tomllib", "tomli", "pip._vendor.tomli"):  # 3.11+ 标准库；3.10 仅用已有离线解析器。
        try:
            parser = import_module(module)
        except ModuleNotFoundError:
            continue
        return parser.loads(text)
    raise BaselineUnavailable("读取 Cargo 对照需要 Python 3.11+ 或本机已有的 tomli")


def dev_additions(old, new):
    if old == new:
        return {}
    before, after = toml(old), toml(new)
    left, right = old.splitlines(True), new.splitlines(True)
    start = next(i + 1 for i, line in enumerate(left) if line.strip() == "[dev-dependencies]")
    stop = next((i for i in range(start, len(left)) if left[i].lstrip().startswith("[")), len(left))
    inserted = []
    for op, i, _, first, last in SequenceMatcher(None, left, right, autojunk=False).get_opcodes():
        if op != "equal":
            if op != "insert" or not start <= i <= stop:
                raise ValueError("Cargo.toml 只允许在原 dev-dependencies 内追加声明")
            inserted.extend(right[first:last])
    extra = toml("".join(inserted))
    dev = before["dev-dependencies"]
    if not extra or extra.keys() - DEV_CRATES or extra.keys() & dev.keys():
        raise ValueError("夹具只能新增已审的 rcgen/rustls 测试依赖")
    dev.update(extra)
    if before != after:
        raise ValueError("Cargo.toml 含测试依赖以外的改动")
    versions = {}
    for name, spec in extra.items():
        spec = {"version": spec} if isinstance(spec, str) else spec
        if (not isinstance(spec, dict) or spec.keys() - {"version", "features", "default-features"}
                or not isinstance(spec.get("version"), str)
                or not re.fullmatch(r"[=^]?[0-9]+(?:\.[0-9]+){0,2}", spec["version"])
                or not isinstance(spec.get("default-features", False), bool)
                or not isinstance(spec.get("features", []), list)
                or not all(isinstance(f, str) for f in spec.get("features", []))):
            raise ValueError(f"{name} 只接受 crates.io 数字版本和本依赖的 feature 选项")
        versions[name] = spec["version"]
    return versions


def lock_graph(lock):
    """把 Cargo 的短名 / 带版本 / 完整来源还原为包 ID；增加同名测试包可引起合法消歧。"""
    records, aliases, edges = {}, {}, {}
    for row in lock["package"]:
        key = (name, version, source) = row["name"], row["version"], row.get("source", "")
        if key in records:
            raise ValueError(f"Cargo.lock 包记录重复：{name} {version}")
        records[key] = {k: v for k, v in row.items() if k != "dependencies"}
        edges[key] = row.get("dependencies", [])
        for alias in (name, f"{name} {version}", f"{name} {version} ({source})"):
            aliases[alias] = None if alias in aliases else key
    for key, labels in edges.items():
        targets = {aliases.get(label) for label in labels}
        if None in targets or len(targets) != len(labels):
            raise ValueError(f"Cargo.lock 引用缺失、歧义或重复：{key[0]}")
        edges[key] = targets
    return records, edges


def check_lock(old, new, added):
    if {k: v for k, v in old.items() if k != "package"} != {k: v for k, v in new.items() if k != "package"}:
        raise ValueError("Cargo.lock 格式或顶层配置变化")
    before, old_edges = lock_graph(old)
    after, edges = lock_graph(new)
    root, = [k for k in before if k[0] == "gsat-desktop" and not k[2]]
    for key, record in before.items():
        if after.get(key) != record or (key != root and edges[key] != old_edges[key]):
            raise ValueError(f"改动了既有锁包的身份、元数据或依赖：{key[0]} {key[1]}")
    roots = edges[root] - old_edges[root]
    if (not old_edges[root] <= edges[root] or len(roots) != len(added)
            or {key[0] for key in roots} != set(added)):
        raise ValueError("Cargo.lock 根依赖增量必须与 Cargo.toml 新增测试声明逐项一致")
    for name, version, source in roots:
        # 此卡只接受数值版本；Cargo 的默认 ^ 保持首个非零分量，= 保持所有显式分量。
        req = added[name]
        parts = tuple(map(int, req.lstrip("=^").split(".")))
        keep = len(parts) if req.startswith("=") else next((i+1 for i, n in enumerate(parts) if n), len(parts))
        v = tuple(map(int, version.split("."))) if re.fullmatch(r"\d+\.\d+\.\d+", version) else ()
        if source != REGISTRY or v[:keep] != parts[:keep] or v < parts + (0,) * (3-len(parts)):
            raise ValueError(f"{name} 的测试锁包不匹配声明的版本或来源")
    pending, seen = list(roots), set()
    while pending:
        key = pending.pop()
        if key not in seen:
            seen.add(key)
            pending.extend(edges[key] - seen)
    for key in after.keys() - before.keys():
        row = after[key]
        if (key not in seen or key[2] != REGISTRY or row.keys() != {"name", "version", "source", "checksum"}
                or not re.fullmatch(r"[0-9a-f]{64}", row.get("checksum", ""))):
            raise ValueError(f"新增锁包不属于已审测试依赖闭包或不是普通 registry 包：{key[0]}")


def check_support(before, after):
    def read(root, name):
        return (root / name).read_text(encoding="utf-8")

    present = (after / FIXTURE).is_file()
    check_lib(read(before, LIB), read(after, LIB), present)
    added = dev_additions(read(before, MANIFEST), read(after, MANIFEST))
    if added and not present:
        raise ValueError("新增 TLS 测试依赖但没有 http_fixture.rs")
    check_lock(toml(read(before, LOCK)), toml(read(after, LOCK)), added)


def event_surface(tree):
    constants, sends = {}, []
    for path, ts in tree.items():
        for scope, _, _, h, _ in rust.module_items(ts):
            if h[:1] == ["const"] and "EVENT" in h[1] and "=" in h:
                key = (path, *scope, h[1])
                if key in constants:
                    raise ValueError(f"重复事件常量：{key}")
                constants[key] = tuple(h[h.index("=") + 1:])
        for i, token in enumerate(ts):
            if (token in {"emit", "emit_to", "emit_filter"} and i and ts[i-1] in {".", "::"}
                    and ts[i+1:i+2] == ["("]):
                sends.append((path, *ts[i:rust.end(ts, i+1)]))
    for name, value in EVENTS.items():
        if constants.get(("events.rs", name)) != (value,):
            raise ValueError(f"已发布事件丢失或改名：{name}")
    return constants, sorted(sends)


def contract(root, *, exact):
    """签名来自挂载图而非 lib.rs 文本；迁移检查原始字节，不经平台换行归一。"""
    app = root / APP
    fixture_mount((root / LIB).read_text(encoding="utf-8"), (root / FIXTURE).is_file())
    data = ipc.project_wiring(app)
    tree = data["rust"]
    if leaked := TEST_SOURCES.intersection(tree):
        raise ValueError(f"测试文件被挂入生产：{sorted(leaked)}")
    rows = ipc.checked_rows(data)
    gold = (root / GOLD).read_text(encoding="utf-8").splitlines()
    if len(gold) != 153 or sha256(("\n".join(gold) + "\n").encode()).hexdigest() != GOLD_SHA256:
        raise ValueError("固定基线的 153 行 IPC 金样发生漂移")
    extensions = [] if exact else ipc.EXTENSIONS.read_text(encoding="utf-8").splitlines()
    ipc.compare_rows(gold, rows, extensions=extensions)
    _, registered = ipc.mounted_paths(tree)
    storage.check_ipc({p[-1] for p in registered}, *rust.command_definitions(tree))

    files = dict(rust.files_under(root / FOX))
    if storage.migration_hash((n, p.read_bytes()) for n, p in files.items()) != storage.MIGRATION_HASH:
        raise ValueError("已发布迁移 001–043 的名称或原始字节变化")
    if exact and len(files) != 43:
        raise ValueError("4B 不得新增迁移")
    storage.check_registry(tree, files)
    return {
        "迁移与 Rust 登记": (sorted(files), storage.registry_rows(tree)),
        "IPC 注册路径、顺序与签名": (registered, rows),
        "ACL、权限与主窗口": {k: v for k, v in data.items() if k != "rust"},
        "Rust 事件常量与发送点": event_surface(tree),
    }


def compare_card(base, candidate=None):
    if base != BASE:
        raise BaselineUnavailable("4B 唯一对照提交为 " + BASE)
    if candidate == base:
        raise BaselineUnavailable("候选归档不能与对照提交自比")
    with archive(base, INPUTS) as before, (archive(candidate, INPUTS) if candidate else nullcontext(ROOT)) as after:
        changed = changed_paths(base, candidate)
        if bad := forbidden(changed):
            raise ValueError("\n".join("越出本卡范围：" + p for p in bad))
        # 允许编辑内容不等于允许删除文件、改为链接或可执行文件。
        if candidate:
            rows = git("ls-tree", "-rz", candidate, "--", *sorted(ALLOWED)).split(b"\0")
            regular = {os.fsdecode(r.split(b"\t", 1)[1]) for r in rows if r.startswith(b"100644 blob ")}
        else:
            regular = {p for p in changed if (ROOT / p).resolve() == ROOT / p and (ROOT / p).is_file()
                       and not (ROOT / p).stat().st_mode & 0o111}
        if invalid := changed - regular:
            raise ValueError(f"授权文件必须保留为普通文件：{sorted(invalid)}")
        check_support(before, after)
        expected, actual = contract(before, exact=True), contract(after, exact=True)
        if differences := [k for k in expected if expected[k] != actual[k]]:
            raise ValueError("\n".join(differences))
    print(f"4B 严格对照 {base} → {candidate or '工作树（含未跟踪）'}："
          "001–043 及登记、153 个 IPC、事件、ACL/权限、前端调用及其它非授权路径无漂移")


class DailyContracts(unittest.TestCase):
    def test_published_boundaries(self):
        contract(ROOT, exact=False)

    def test_historical_mode_does_not_accept_moving_references(self):
        for rev in ("HEAD", "origin/main", BASE[:8], ""):
            with self.subTest(rev=rev), self.assertRaises(BaselineUnavailable):
                local_commit(rev)
        with self.assertRaises(BaselineUnavailable):
            compare_card(BASE, BASE)

    def test_card_scope_is_not_a_directory_wide_exception(self):
        documents = ["docs/ARCHITECTURE.md", "docs/ROADMAP.md", "docs/TEST_PLAN.md",
                     "docs/backlog/engineering.md", "docs/plans/next-cycle.md"]
        support = [SRC + "lib.rs", SRC + "http_fixture.rs", APP + "/Cargo.toml", APP + "/Cargo.lock"]
        protected = [FOX + "/044_next.sql", SRC + "db/migrations.rs", SRC + "events.rs",
                     SRC + "commands/inbox.rs", APP + "/permissions/new.toml",
                     APP + "/capabilities/default.json", APP + "/gen/schemas/acl-manifests.json",
                     "apps/desktop/src/lib/host.ts", "packages/domain/src/index.ts",
                     "tools/cards/command_contract_test.py", ".github/workflows/ci.yml",
                     SRC + "web_fetch_extra.rs", SRC + "web_fetch/helper.sh",
                     SRC + "web_fetch/extra.rs", SRC + "http_fixture/key.rs",
                     "docs/WORKFLOW.md", "docs/quality/cases.md", "tools/cards/privacy_check.py",
                     "tools/cards/privacy_check_test.py", "tools/cards/run.sh"]
        self.assertEqual(forbidden([*documents, *support, *SCRIPTS, SRC + "inbox_fetch.rs",
                                    SRC + "web_fetch/transport_tests.rs", *protected]), sorted(protected))

    def test_crate_root_allows_only_the_test_mount(self):
        old = "mod app;\n#[cfg(test)]\nmod other_tests;\n"
        decl = "#[cfg(test)]\nmod http_fixture;\n"
        good = old.replace("#[cfg(test)]", decl + "#[cfg(test)]")
        check_lib(old, good, True)
        check_lib(old, old, False)
        for lib, exists in [(old, True), (good, False), (good + decl, True),
                            (old + "mod http_fixture;\n", True),
                            (old + decl.replace("test", "windows"), True),
                            (old + decl.replace("mod ", "pub mod "), True),
                            (good.replace("mod app;", "mod changed;"), True),
                            (good + "#[cfg(test)] mod extra;\n", True),
                            ("fn nested() {\n" + decl + "}\n" + old, True)]:
            with self.subTest(lib=lib, exists=exists), self.assertRaises(ValueError):
                check_lib(old, lib, exists)

    def test_manifest_accepts_new_registry_test_dependencies_only(self):
        old = '[dev-dependencies]\ntempfile = "3"\n\n[dependencies]\nreqwest = "0.13"\n'
        added = 'rcgen = "0.14"\nrustls = { version = "0.23", default-features = false, features = ["std"] }\n'
        good = old.replace("\n\n", "\n" + added + "\n")
        self.assertEqual(set(dev_additions(old, good)), {"rcgen", "rustls"})
        for bad in (old + added, good.replace("0.13", "0.14"), good.replace('"3"', '"4"'),
                    good.replace("rcgen =", "unrelated ="), good.replace('rcgen = "0.14"',
                    'rcgen = { package = "other", version = "1" }'),
                    good.replace('rcgen = "0.14"', 'rcgen = { path = "../other" }'),
                    good + '\n[features]\nextra = []\n', good + "\n# unrelated edit\n"):
            with self.subTest(manifest=bad), self.assertRaises(ValueError):
                dev_additions(old, bad)

    def test_lock_only_extends_the_dev_graph(self):
        def package(name, version, *edges):
            row = dict(name=name, version=version, dependencies=list(edges))
            if name != "gsat-desktop":
                row.update(source=REGISTRY, checksum="a" * 64)
            return row

        old = {"version": 4, "package": [package("gsat-desktop", "1.0.0", "reqwest"),
               package("reqwest", "0.13.4", "rustls", "shared"), package("rustls", "0.23.40"),
               package("shared", "1.0.0")]}
        good = deepcopy(old)
        rows = good["package"]
        rows[0]["dependencies"] += ["rcgen", "rustls"]
        rows[1]["dependencies"] = ["rustls", "shared 1.0.0"]  # Cargo 对同名包消歧，不是换版。
        rows.extend([package("rcgen", "0.14.1", "shared 2.0.0"), package("shared", "2.0.0")])
        added = {"rcgen": "0.14", "rustls": "0.23"}
        check_lock(old, good, added)
        for label, change in [
            ("生产升级", lambda r: r[1].update(version="0.14.0")),
            ("保留旧记录但改选新版本", lambda r: r[1].update(dependencies=["rustls", "shared 2.0.0"])),
            ("现有边丢失", lambda r: r[1].update(dependencies=["rustls"])),
            ("改校验和", lambda r: r[2].update(checksum="b" * 64)),
            ("无关包", lambda r: r.append(package("orphan", "1.0.0"))),
            ("重复记录", lambda r: r.append(r[-1])),
            ("未声明的根依赖", lambda r: r[0]["dependencies"].append("shared 2.0.0")),
            ("缺少测试根边", lambda r: r[0]["dependencies"].remove("rcgen")),
            ("新依赖来自其它源", lambda r: r[-1].pop("source")),
            ("未解析的边", lambda r: r[-2]["dependencies"].append("unknown")),
        ]:
            bad = deepcopy(good)
            change(bad["package"])
            with self.subTest(label=label), self.assertRaises(ValueError):
                check_lock(old, bad, added)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", metavar="FULL_SHA")
    parser.add_argument("--candidate", metavar="FULL_SHA", help="复核已提交候选；默认读工作树")
    args = parser.parse_args()
    if not args.baseline:
        if args.candidate:
            parser.error("--candidate 需要显式 --baseline")
        print(f"日常契约（不读历史）；本卡严格范围检查请加 --baseline {BASE}", flush=True)
        return int(not unittest.main(argv=[sys.argv[0]], exit=False, verbosity=2).result.wasSuccessful())
    try:
        compare_card(args.baseline, args.candidate)
    except (BaselineUnavailable, OSError, subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        print(f"契约对照阻塞：{error}", file=sys.stderr)
        return 2
    except ValueError as error:
        print(f"契约不符：{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
