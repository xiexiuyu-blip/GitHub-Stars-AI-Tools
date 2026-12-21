"""读取实际 Rust 模块图、公开类型和测试挂载；不依赖 Rust 工具链。"""
import re
from pathlib import Path, PurePosixPath


# 字符串（包括 r###"..."###）是一个 token，因此 SQL、注释中的括号不会改变 Rust 边界。
TOKEN = re.compile(r'''//[^\n]*|/\*|(?:br|r)(?P<h>\#*)".*?"(?P=h)|(?:b|c)?"(?:\\.|[^"\\])*"'''
                   r'''|b?'(?:\\(?:u\{[^}]*\}|x[0-9a-fA-F]{2}|.)|[^'\\\n])'|[a-zA-Z_]\w*|\d+'''
                   r'''|::|->|=>|\+=|\S''', re.S)
BLOCK_COMMENT = re.compile(r"/\*|\*/")
PAIRS = {"(": ")", "[": "]", "{": "}"}


def tokens(text):
    pos = 0
    while m := TOKEN.search(text, pos):
        s, pos = m[0], m.end()
        if s == "/*":
            depth = 1
            for mark in BLOCK_COMMENT.finditer(text, pos):
                depth += 1 if mark[0] == "/*" else -1
                if not depth:
                    pos = mark.end()
                    break
            else:
                raise ValueError("未闭合的 Rust 注释")
        elif not s.startswith("//"):
            yield s


def end(ts, start):
    """跳过一组平衡定界符；词法发生变化时失败，而非把后半个文件当测试。"""
    stack = [PAIRS[ts[start]]]
    for i in range(start + 1, len(ts)):
        token = ts[i]
        if token == stack[-1]:
            stack.pop()
            if not stack:
                return i + 1
        elif token in PAIRS:
            stack.append(PAIRS[token])
    raise ValueError(f"未闭合的 Rust 结构：{ts[start:start+12]}")


def attributes(ts, i):
    attrs = []
    while ts[i:i+2] == ["#", "["]:
        stop = end(ts, i + 1)
        attrs.append(ts[i+2:stop-1])
        i = stop
    return attrs, i


def header(ts, start):
    """读到本层 item 的正文或分号；use 树的花括号不是模块正文。"""
    i = start
    if ts[i:i+1] == ["pub"]:
        i += 1
        if ts[i:i+1] == ["("]:
            i = end(ts, i)
    vis, first = "".join(ts[start:i]), i
    use_tree = ts[i:i+1] == ["use"]
    while i < len(ts) and ts[i] != ";" and (ts[i] != "{" or use_tree):
        i = end(ts, i) if ts[i] in PAIRS else i + 1
    return vis, first, i


def profiled(ts, *, testing=False, strict=False):
    """整项处理相邻属性，不能把前一项的 serde/test 属性留给后一项。"""
    out, i = [], 0
    while i < len(ts):
        if ts[i:i+3] == ["#", "!", "["]:
            j = end(ts, i + 2)
            if strict and ts[i+3:i+4] in (["cfg"], ["cfg_attr"]):
                raise ValueError("storage 的文件级条件必须显式在父模块挂载处核对")
            i = j
            continue
        attrs, j = attributes(ts, i)
        if not attrs:
            if strict and ts[i:i+2] == ["include", "!"]:
                raise ValueError("storage 的源码必须通过 mod 显式加载，不能 include!")
            out.append(ts[i])
            i += 1
            continue
        only_test = ["cfg", "(", "test", ")"]
        no_test = ["cfg", "(", "not", "(", "test", ")", ")"]
        if strict and any(a[:1] in (["path"], ["cfg_attr"]) or
                          (a[:1] == ["cfg"] and a not in (only_test, no_test)) for a in attrs):
            raise ValueError("storage 遇到未核对的 cfg/path 属性：" + str(attrs))
        if (not testing and (only_test in attrs or ["test"] in attrs)) or (testing and no_test in attrs):
            _, _, stop = header(ts, j)
            i = end(ts, stop) if ts[stop:stop+1] == ["{"] else stop + 1
        else:
            out.extend(ts[i:j])
            i = j
    return out


def production(text):
    return profiled(list(tokens(text)))


def items(ts):
    """只枚举本层 Rust item；注释、宏参数、函数正文里的同名声明不是模块挂载。"""
    i = 0
    while i < len(ts):
        attrs, start = attributes(ts, i)
        vis, first, stop = header(ts, start)
        if ts[stop:stop+1] == ["{"]:
            i = end(ts, stop)
            body = ts[stop+1:i-1]
        else:
            i, body = stop + 1, None
        if stop > first:
            yield attrs, vis, ts[first:stop], body


def module_scope(path):
    parts = PurePosixPath(path).with_suffix("").parts
    if parts in {("lib",), ("main",)}:
        return ()
    return parts[:-1] if parts[-1] == "mod" else parts


def module_items(ts, prefix=()):
    for attrs, vis, h, body in items(ts):
        yield prefix, attrs, vis, h, body
        if h[0] == "mod" and body is not None:
            yield from module_items(body, (*prefix, h[1]))


def load_modules(src, entries, *, testing=False):
    found = {}

    def visit(name, directory):
        key = str(name)
        if key in found:
            return
        strict = key == "storage.rs" or key.startswith("storage/")
        ts = profiled(list(tokens((src / key).read_text(encoding="utf-8"))), testing=testing, strict=strict)
        found[key] = ts
        for prefix, attrs, _, h, body in module_items(ts):
            if h[0] != "mod" or body is not None:
                continue
            module = directory.joinpath(*prefix, h[1])
            if module == PurePosixPath("storage") and any(a[:1] in (["cfg"], ["cfg_attr"]) for a in attrs):
                raise ValueError("crate::storage facade 必须在两个 profile 都实际挂载")
            if any(a[:1] == ["path"] for a in attrs):
                raise ValueError(f"未核对的模块路径：{name}::{h[1]}")
            files = [p for p in (module.with_suffix(".rs"), module / "mod.rs")
                     if (src / str(p)).is_file()]
            if len(files) != 1:
                raise ValueError(f"无法唯一定位模块 {name}: {module}")
            visit(files[0], module)

    for name, directory in entries:
        visit(PurePosixPath(name), PurePosixPath(directory))
    return found


def production_sources(src):
    return load_modules(src, [("lib.rs", "."), ("main.rs", ".")])


def files_under(directory, prefix=""):
    # pathlib.Path 和 git archive 的 zipfile.Path 均可用；不依赖 Git 跟踪状态。
    if directory.is_dir():
        for p in sorted(directory.iterdir(), key=lambda p: p.name):
            if isinstance(p, Path) and p.is_symlink():
                raise ValueError(f"不能经符号链接扫描：{prefix}{p.name}")
            name = prefix + p.name
            if p.is_dir():
                yield from files_under(p, name + "/")
            else:
                yield name, p


def check_mounts(src, prod):
    # 两个 profile 都从 crate 入口走；直接从磁盘的 storage.rs 起步会把死的挂载当成测试。
    roots = {"storage.rs", "storage/mod.rs"}
    tests = storage_files(load_modules(src, [("lib.rs", ".")], testing=True))
    live = set(storage_files(load_modules(src, [("lib.rs", ".")])))
    if live != storage_files(prod).keys() or len(roots & live & tests.keys()) != 1:
        raise ValueError("crate::storage facade 未在生产和测试图中同时挂载")
    disk = {p for p, _ in files_under(src / "storage", "storage/") if p.endswith(".rs")}
    test_files = {p for p in disk if "tests" in PurePosixPath(p).parts or p.endswith("/tests.rs")}
    # 不要求业务用例放在固定目录；普通文件也可以由 cfg(test) 加载真实测试。
    test_files.update(p for p in tests.keys() - live if discovered_tests({p: tests[p]}))
    missing, leaked = disk - test_files - live, live & test_files
    absent = test_files - tests.keys()
    if missing or leaked or absent:
        raise ValueError(f"生产域未挂载={sorted(missing)}；测试泄入生产={sorted(leaked)}；测试未挂载={sorted(absent)}")
    for path, ts in tests.items():
        if any(["test"] in attrs and any(a[:1] == ["ignore"] for a in attrs)
               for _, attrs, _, _, _ in module_items(ts)):
            raise ValueError(f"存储测试不能静默忽略：{path}")
    return tests


def discovered_tests(tree):
    return {h[1] for ts in tree.values() for _, attrs, _, h, body in module_items(ts)
            if h[0] == "fn" and body is not None and ["test"] in attrs
            and not any(a[:1] == ["ignore"] for a in attrs)}


def literal(token):
    if token.startswith('"'):
        return token[1:-1]
    if m := re.fullmatch(r'(?:br|r)(\#*)"(.*)"\1', token, re.S):
        return m[2]
    return None


def legacy(ts):
    for token in ts:
        if token in {"execute_sqlite", "split_sqlite_mode", "SqliteOutputMode"}:
            yield token
        s = literal(token)
        if s is not None:
            if mode := re.search(r"\.mode\s+(json|list)\b", s):
                yield mode[0]
            # 也查出赋给常量再交给 Command、env 或 sh -c 的程序名；不误判库文件 .sqlite3。
            if re.search(r"(?:^|[\s/\\;&|])sqlite3(?:\.exe)?(?=$|[\s;&|])", s, re.I):
                yield "sqlite3 子进程：" + s[:70]


def split_args(ts):
    start = i = 0
    while i < len(ts):
        if ts[i] == ",":
            yield ts[start:i]
            start = i + 1
        i = end(ts, i) if ts[i] in PAIRS else i + 1
    if start < len(ts):
        yield ts[start:]


def normalized(ts):
    return re.sub(r",(?=[)>\]])", "", "".join(ts))


def command_definitions(tree):
    returns, signatures = {}, {}
    for ts in tree.values():
        for _, attrs, _, h, body in module_items(ts):
            markers = [a for a in attrs if a[:3] == ["tauri", "::", "command"]]
            if not markers or "fn" not in h or body is None:
                continue
            fn = h.index("fn")
            name = h[fn+1]
            if name in returns:
                raise ValueError(f"重复的生产 IPC 定义：{name}")
            after = end(h, h.index("(", fn+2))
            returns[name] = normalized(h[after+1:]) if h[after:after+1] == ["->"] else "()"
            signatures[name] = normalized(markers[0]) + ":" + normalized(h[fn:])
    return returns, signatures


def dto_shapes(ts):
    attrs = []
    for i, t in enumerate(ts):
        # 属性与 struct 之间允许 pub 或 pub(crate)，忽略注释、可见性和 derive 顺序。
        if t == "#" and ts[i+1:i+2] == ["["]:
            attrs.append(ts[i+2:end(ts, i+1)-1])
        if t == "struct":
            if any(a[:1] == ["derive"] and "Serialize" in a for a in attrs):
                name = ts[i+1]
                if ts[i+2:i+3] == ["{"]:
                    fields = ts[i+3:end(ts, i+2)-1]
                    signature = [normalized(a) for a in attrs if a[:1] == ["serde"]]
                    # 内部泛型（HashMap<K,V>）或 serde 属性中的逗号不是字段边界。
                    shape, field, depth = [], [], 0
                    for part in fields + [","]:
                        if part == "," and not depth:
                            if field:
                                shape.append(normalized(field))
                            field = []
                        elif part != "pub":
                            depth += int(part in ("<", "[", "(", "{")) - int(part in (">", "]", ")", "}"))
                            field.append(part)
                    yield name, "|".join(signature) + ":" + ";".join(sorted(shape))
        if t in ("struct", "enum", "fn", "impl", "mod", "use", ";", "}"):
            attrs = []


def storage_files(tree):
    return {p: ts for p, ts in tree.items() if p == "storage.rs" or p.startswith("storage/")}


def typed_parts(ts):
    """Rust 字段/形参列表；泛型的逗号不是字段边界。"""
    start = depth = i = 0
    while i < len(ts):
        t = ts[i]
        if t == "," and not depth:
            yield ts[start:i]
            start = i + 1
        depth += int(t == "<") - int(t == ">")
        i = end(ts, i) if t in PAIRS else i + 1
    if start < len(ts):
        yield ts[start:]


def fn_type(h):
    left = h.index("(")
    after = end(h, left)
    params = [normalized(p[p.index(":")+1:] if ":" in p else p) for p in typed_parts(h[left+1:after-1])]
    return normalized(h[:left]) + "(" + ",".join(params) + ")" + normalized(h[after:])


def exported_paths(ts):
    if "{" in ts:
        j = ts.index("{")
        for child in split_args(ts[j+1:end(ts, j)-1]):
            yield from exported_paths(ts[:j] + child)
    else:
        j = ts.index("as") if "as" in ts else len(ts)
        parts = tuple(t for t in ts[:j] if t != "::")
        yield parts, ts[j+1] if j < len(ts) else parts[-1]


def public_contracts(tree):
    """按 crate::storage 名字查询；仅在 models.rs 里定义而没有公开重导出不算。"""
    visible, methods, imports = {}, {}, []
    for path, ts in storage_files(tree).items():
        scope = module_scope(path)[1:]
        for inner, attrs, vis, h, body in module_items(ts, scope):
            if h in (["impl", "AppStorage"], ["impl", "super", "::", "AppStorage"]):
                for _, v, m, block in items(body):
                    if m[0] == "fn" and block is not None and v in {"pub", "pub(crate)"}:
                        key = "AppStorage::" + m[1]
                        if key in methods:
                            raise ValueError(f"重复的生产方法 {key}")
                        methods[key] = v + fn_type(m)
            if vis not in {"pub", "pub(crate)"}:
                continue
            if h[0] == "use":
                for parts, alias in exported_paths(h[1:]):
                    source = inner
                    if parts[:2] == ("crate", "storage"):
                        source, parts = (), parts[2:]
                    if parts[:1] == ("self",):
                        parts = parts[1:]
                    while parts[:1] == ("super",) and source:
                        source, parts = source[:-1], parts[1:]
                    imports.append((inner, source + parts[:-1], parts[-1], alias))
            elif h[0] in ("fn", "const", "struct"):
                key = (*inner, h[1])
                if key in visible:
                    raise ValueError("重复的公开声明：" + "::".join(key))
                shape = fn_type(h) if h[0] == "fn" else normalized(h)
                if h[0] == "struct":
                    serde = sorted({t for a in attrs if a[:1] == ["derive"]
                                    for t in a if t in {"Serialize", "Deserialize"}})
                    fields = []  # 句柄的私有实现可以改变；公开字段含类型、可见性和字段属性。
                    for f in typed_parts(body or []):
                        _, i = attributes(f, 0)
                        if f[i:i+1] == ["pub"]:
                            fields.append(normalized(f))
                    shape += ":" + "|".join(sorted(normalized(a) for a in attrs if a[:1] == ["serde"]))
                    shape += ":" + ",".join(serde) + ":" + ";".join(sorted(fields))
                visible[key] = vis + shape
    while True:
        before = len(visible)
        for dest, source, name, alias in imports:
            for key, value in list(visible.items()):
                if key[:-1] == source and name in ("*", key[-1]):
                    into = (*dest, key[-1] if name == "*" else alias)
                    if into in visible and visible[into] != value:
                        raise ValueError("公开重导出的名字冲突：" + "::".join(into))
                    visible[into] = value
        if before == len(visible):
            return methods | {key[0]: v for key, v in visible.items() if len(key) == 1}
