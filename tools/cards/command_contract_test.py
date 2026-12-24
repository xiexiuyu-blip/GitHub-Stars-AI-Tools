"""主窗口 IPC 的逐行金样来自 8dc5e000。日常检查只读夹具和当前生产源码，不调用 Git。"""
from copy import deepcopy
from io import BytesIO
from pathlib import Path
import unittest
import zipfile

if __package__:
    from . import storage_contract_rust as rust, sync_contract_test as wiring
else:
    import storage_contract_rust as rust
    import sync_contract_test as wiring


FIXTURE = Path(__file__).with_name("fixtures") / "main-window-ipc.txt"
MARKER = ["tauri", "::", "command"]
MOUNT = [".", "invoke_handler", "(", "tauri", "::", "generate_handler", "!", "["]


def library_tree(src):
    # main.rs 是另一个 crate；它独自挂载的文件不能给库的处理器补声明。
    return rust.load_modules(src, [("lib.rs", ".")])


def project_wiring(app=wiring.APP):
    return wiring.source(app, tree=library_tree(app / "src"))


def mounted_paths(tree):
    """现有注册检查只保留末段名字。取同一条启动链的完整路径，不在全仓按名字猜。"""
    tables = []
    for body in wiring.startup_bodies(tree):
        i = 0
        while i < len(body):
            if body[i:i+len(MOUNT)] == MOUNT:
                left = i + len(MOUNT) - 1
                stop = rust.end(body, left)
                if body[stop:stop+1] != [")"]:
                    raise ValueError("不能识别 invoke_handler 的实参")
                paths = []
                for arg in rust.split_args(body[left+1:stop-1]):
                    if (len(arg) % 2 != 1 or not all(n.isidentifier() for n in arg[::2])
                            or any(t != "::" for t in arg[1::2])):
                        raise ValueError(f"不能识别注册路径：{arg}")
                    paths.append(tuple(arg[::2]))
                tables.append((body, paths))
            # 只读 builder 本层；闭包、宏参数、内嵌的死函数不是这条装配语句。
            i = rust.end(body, i) if body[i] in rust.PAIRS else i + 1
    if len(tables) != 1:
        raise ValueError("启动链上没有唯一的主窗口命令表")
    return tables[0]


def compact(ts):
    # 不能把不同 token（如 dyn Trait 和 dynTrait）拼成相同签名。
    text = "".join((" " if i and ts[i-1].isidentifier() and t.isidentifier() else "") + t
                   for i, t in enumerate(ts))
    return text if list(rust.tokens(text)) == ts else " ".join(ts)


def signature(attr, h):
    left = h.index("(")
    after = rust.end(h, left)
    params = []
    for p in rust.typed_parts(h[left+1:after-1]):
        if len(p) < 3 or p[1] != ":" or not p[0].isidentifier():
            raise ValueError(f"不能识别 {h[:left]} 的形参：{p}")
        params.append(f"{p[0]}: {compact(p[2:])}")
    if h[after:] and h[after] != "->":
        raise ValueError(f"不能识别命令返回类型：{h[after:]}")
    result = compact(h[after+1:]) if h[after:] else "()"
    return f"#[{compact(attr)}] {' '.join(h[:left])}({', '.join(params)}) -> {result}"


def conditional(attrs):
    return any(a[:1] in (["cfg"], ["cfg_attr"]) and a != ["cfg", "(", "not", "(", "test", ")", ")"]
               for a in attrs)


def check_lexical_mount(body, paths):
    # 本卡用显式模块路径。局部名称可能遮蔽模块级同名声明，不能回退到后者。
    roots = {p[0] for p in paths} - {"crate", "super", "self"}
    for attrs, _, h, _ in rust.items(body):
        if conditional(attrs) and "invoke_handler" in h:
            raise ValueError("不能以条件化装配语句确认生产注册")
        if h[0] == "use":
            bindings = {name for _, name in rust.exported_paths(h[1:])}
        elif h[0] in {"mod", "fn", "struct", "enum", "type"} or h[:2] == ["async", "fn"]:
            bindings = {h[2] if h[0] == "async" else h[1]}
        else:
            continue
        if roots & bindings or (roots and "*" in bindings):
            raise ValueError("注册路径可能被函数内的局部名称遮蔽，请使用显式 crate 路径")


def command_rows(tree):
    mounted, paths = mounted_paths(tree)
    check_lexical_mount(mounted, paths)
    names = {p[-1] for p in paths}
    if len(paths) != len(names):
        raise ValueError("主窗口重复注册命令名")
    items = list(wiring.declarations(tree))
    homes = {scope for scope, _, _, h, body in items if body == mounted and "fn" in h}
    if len(homes) != 1:
        raise ValueError("不能唯一定位注册语句的模块")
    home, = homes
    imports, gated, declared, marked = {}, set(), {}, {}
    roots = {p[0] for p in paths if len(p) > 1}
    for scope, attrs, _, h, body in items:
        if body == mounted:
            # Tauri 的移动端入口标记不会改变函数是否存在。
            mobile = ["cfg_attr", "(", "mobile", ",", "tauri", "::", "mobile_entry_point", ")"]
            if conditional([a for a in attrs if a != mobile]):
                raise ValueError("不能以条件化处理器确认生产注册")
        if h[0] == "mod" and conditional(attrs):
            gated.add((*scope, h[1]))
        if scope == home and h[0] == "use":
            for target, alias in rust.exported_paths(h[1:]):
                if alias in roots:
                    if alias in imports or conditional(attrs):
                        raise ValueError(f"注册模块的导入不唯一或受条件控制：{alias}")
                    base = scope if target[0] in ("self", "super") else ()
                    imports[alias] = wiring.relative(base, target)
        if body is None or not (h[:1] == ["fn"] or h[:2] == ["async", "fn"]):
            continue
        name = h[h.index("fn") + 1]
        key = (*scope, name)
        attrs_command = [a for a in attrs if a == MARKER or
                         (a[:4] == MARKER + ["("] and rust.end(a, 3) == len(a))]
        if name not in names:
            if attrs_command:
                raise ValueError(f"生产命令声明未注册：{'::'.join(key)}")
            continue
        row = None
        if attrs_command:
            if len(attrs_command) != 1 or name in marked:
                raise ValueError(f"重复的生产命令声明或属性：{'::'.join(key)}")
            if conditional(attrs):
                raise ValueError(f"不能以条件化命令确认生产签名：{'::'.join(key)}")
            marked[name] = key
            row = signature(attrs_command[0], h)
        declared.setdefault(key, []).append(row)

    if any(home[:n] in gated for n in range(1, len(home) + 1)):
        raise ValueError("不能以条件化模块确认生产注册")
    rows = []
    for path in paths:
        key = (imports[path[0]] + path[1:] if len(path) > 1 and path[0] in imports
               else wiring.relative(home, path))
        if (any(key[:n] in gated for n in range(1, len(key))) or marked.get(path[-1]) != key
                or len(declared.get(key, ())) != 1):
            raise ValueError(f"注册路径没有唯一可达的 #[tauri::command] 声明：{'::'.join(key)}")
        rows.append(declared[key][0])
    return rows


def checked_rows(data):
    wiring.check(**data)  # 注册、TOML、生成 ACL、主窗口 capability 和启用范围须同时成立。
    return command_rows(data["rust"])


EXTENSIONS = FIXTURE.with_name("main-window-ipc-extensions.txt")


def compare_rows(expected, actual, *, extensions=()):
    expected = [*expected, *extensions]
    if len(actual) != len(expected):
        raise ValueError(f"主窗口 IPC 数量：预期 {len(expected)}，实际 {len(actual)}")
    for i, (want, got) in enumerate(zip(expected, actual), 1):
        if want != got:
            raise ValueError(f"第 {i} 项 IPC 不符\n预期 {want}\n实际 {got}")


class MainWindowIPC(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.data = project_wiring()

    def test_assembly_size_and_no_command_bodies(self):
        entry = wiring.APP / "src/lib.rs"
        self.assertLessEqual(len(entry.read_text(encoding="utf-8").splitlines()), 800)
        for _, attrs, _, _, _ in rust.module_items(self.data["rust"]["lib.rs"]):
            self.assertFalse(any(a[:3] == MARKER for a in attrs), "命令正文应归业务域")

    def test_frozen_main_window_ipc(self):
        actual = checked_rows(self.data)
        self.assertTrue(FIXTURE.is_file(), f"缺少 8dc5e000 的固定夹具：{FIXTURE}")
        expected = FIXTURE.read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(expected), 153, "金样每行一条注册命令")
        compare_rows(expected, actual, extensions=EXTENSIONS.read_text(encoding="utf-8").splitlines())

    def test_missing_or_repeated_permission_is_rejected(self):
        for layer, label in (("permission", "TOML"), ("acl", "生成 ACL")):
            for repeat in (False, True):
                with self.subTest(layer=layer, repeat=repeat):
                    grant = deepcopy(self.data[layer])
                    allow = grant["commands"]["allow"]
                    if repeat:
                        allow.append(allow[0])
                    else:
                        allow.pop()
                    with self.assertRaisesRegex(ValueError, label):
                        checked_rows({**self.data, layer: grant})


CLASSIC = "#[tauri::command] pub(crate) fn quota() -> u64 { 1 }"
SYNC = """#[tauri::command(rename_all = "snake_case")]
pub(crate) async fn sync_github_stars(request_id: Option<u32>, pair: (String, u32),)
    -> Result<Vec<Row>, &'static str> { todo!() }"""
PATHS = "commands::library::sync_github_stars, commands::jobs::quota"
FILES = {
    "lib.rs": ("mod entry; pub use entry::run; mod commands { pub mod library; pub mod jobs; } "
               "mod decoys { pub use crate::commands::jobs as library; pub use crate::commands::jobs; }"),
    "entry.rs": f"""use crate::commands;
        pub fn run() {{ install(); }}
        fn install() {{ builder.invoke_handler(tauri::generate_handler![{PATHS}]); }}
        fn unused() {{ builder.invoke_handler(tauri::generate_handler![decoy]); }}
    """,
    "commands/library.rs": SYNC,
    "commands/jobs.rs": CLASSIC + """
        // #[tauri::command]
        pub(crate) fn sync_github_stars() {}
        const TEXT: &str = r#"#[tauri::command] fn sync_github_stars() {}"#;
        #[cfg(test)] mod tests { #[tauri::command] fn quota() {} }
    """,
    "main.rs": "mod orphan; fn main() {}",
    "orphan.rs": SYNC,
}
WANT = [
    '#[tauri::command(rename_all="snake_case")] async fn sync_github_stars(request_id: Option<u32>, '
    "pair: (String,u32)) -> Result<Vec<Row>,&'static str>",
    "#[tauri::command] fn quota() -> u64",
]


class CommandCounterexamples(unittest.TestCase):
    def sample(self, file=None, old=None, new=None):
        files = FILES.copy()
        if file is not None:
            self.assertEqual(files[file].count(old), 1)
            files[file] = files[file].replace(old, new)
        with zipfile.ZipFile(BytesIO(), "w") as archive:
            for path, code in files.items():
                archive.writestr(path, code)
            tree = library_tree(zipfile.Path(archive))
        return command_rows(tree)

    def test_reviewed_append_only(self):
        extra = ["#[tauri::command] fn next() -> bool"]
        actual = self.sample() + extra
        compare_rows(WANT, actual, extensions=extra)
        for broken in (actual[:-1], actual[1:], actual[::-1], actual + extra,
                       [WANT[0].replace("u32", "i32"), *actual[1:]]):
            with self.subTest(broken=broken), self.assertRaises(ValueError):
                compare_rows(WANT, broken, extensions=extra)
        with self.assertRaises(ValueError):
            compare_rows(WANT, actual)
        with self.assertRaisesRegex(ValueError, "未注册"):
            self.sample("commands/jobs.rs", CLASSIC, CLASSIC + " #[tauri::command] fn extra() {}")

    def test_explicit_mounted_path_with_unrelated_namesakes(self):
        compare_rows(WANT, self.sample())

    def test_changed_signature_or_table_order_is_rejected(self):
        for old, new in (("request_id:", "request:"), ("Option<u32>", "Option<i32>"),
                         ("request_id: Option<u32>, pair: (String, u32)",
                          "pair: (String, u32), request_id: Option<u32>"),
                         ("Vec<Row>", "Option<Row>"), ("&'static str>", "String>"),
                         ("async fn", "fn"), ('"snake_case"', '"camelCase"')):
            with self.subTest(old=old), self.assertRaisesRegex(ValueError, "第 1 项"):
                compare_rows(WANT, self.sample("commands/library.rs", old, new))
        with self.assertRaisesRegex(ValueError, "第 1 项"):
            compare_rows(WANT, self.sample("entry.rs", PATHS, ", ".join(reversed(PATHS.split(", ")))))

    def test_decoys_duplicates_and_dead_registrations_are_rejected(self):
        for file, old, new, error in (
                ("entry.rs", PATHS, PATHS.replace("::library::", "::jobs::"), "注册路径"),
                ("commands/library.rs", SYNC, f"/* {SYNC} */", "注册路径"),
                ("commands/library.rs", SYNC, "#[cfg(test)]\n" + SYNC, "注册路径"),
                ("commands/library.rs", SYNC, "#[cfg(any())]\n" + SYNC, "条件化"),
                ("lib.rs", "pub mod library;", "", "注册路径"),
                ("lib.rs", "mod entry;", "#[cfg(any())] mod entry;", "条件化模块"),
                ("entry.rs", "fn install()", "#[cfg(any())] fn install()", "条件化处理器"),
                ("entry.rs", "fn install() { builder.", "fn install() { #[cfg(any())] builder.", "条件化装配"),
                ("entry.rs", "fn install() { builder.", "fn install() { use crate::decoys as commands; builder.",
                 "局部名称遮蔽"),
                ("entry.rs", PATHS, PATHS + ", commands::library::sync_github_stars", "重复注册"),
                ("commands/jobs.rs", "// #[tauri::command]", "#[tauri::command]", "重复的生产命令"),
                ("entry.rs", "install();", 'log("install()"); /* install(); */', "唯一的主窗口命令表")):
            with self.subTest(file=file, new=new), self.assertRaisesRegex(ValueError, error):
                self.sample(file, old, new)


if __name__ == "__main__":
    unittest.main()
