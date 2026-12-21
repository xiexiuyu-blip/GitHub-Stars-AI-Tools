"""仅审计 storage 的 SQL 来源；参数值、只读投影与预编译语句不属于 SQL 结构。"""
import re
from string import Formatter

if __package__:
    from .storage_contract_rust import (
        PAIRS, end, exported_paths, items, literal, module_items, module_scope, normalized,
        split_args, storage_files, typed_parts,
    )
else:
    from storage_contract_rust import (
        PAIRS, end, exported_paths, items, literal, module_items, module_scope, normalized,
        split_args, storage_files, typed_parts,
    )


SQL = re.compile(r"(?i)\b(?:SELECT|FROM|WHERE|ORDER\s+BY|GROUP\s+BY|(?:LEFT\s+)?JOIN|VALUES|"
                 r"INSERT(?:\s+OR\s+\w+)?\s+INTO|UPDATE\s+\w+\s+SET|DELETE\s+FROM|PRAGMA|"
                 r"LIMIT|OFFSET|HAVING|AND|OR|IN\s*\()\b")
BUILDER = re.compile(r"(?:sql|query|where_clause|clauses?|predicates?|conditions?|placeholders?)(?:_|$)")


def rhs(ts, i):
    start = i
    while i < len(ts) and ts[i] not in (";", "}"):
        i = end(ts, i) if ts[i] in PAIRS else i + 1
    return ts[start:i]


def fixed(expr, known):
    """只认可可证实的固定片段或占位符列表。不凭 where_clause 等变量名豁免插值。"""
    e = expr
    while e and e[0] == "&":
        e = e[1:]
    while len(e) >= 4 and e[-4] == "." and e[-3] in {
            "to_owned", "to_string", "as_str", "clone", "into"} and e[-2:] == ["(", ")"]:
        e = e[:-4]
    if len(e) == 1:
        return literal(e[0]) is not None or e[0] in known or e[0] in {"' '", "','", "'?'"}
    if not e:
        return False
    if len(e) == 3 and e[1] == "." and normalized(e) in known:
        return True  # 已核查构造和后续写入的 PageFilter.sql，不把其他同名字段算进去。
    if "call:" + e[0] in known and e[1:2] == ["("] and end(e, 1) == len(e):
        if e[0] not in SQL_SLOT:
            return True  # 返回表达式不依赖任何未检查的输入。
        args = list(split_args(e[2:-1]))
        slot = SQL_SLOT[e[0]]
        return len(args) > slot and fixed(args[slot], known)
    if "+" in e:
        i = 0
        while i < len(e):
            if e[i] == "+":
                return fixed(e[:i], known) and fixed(e[i+1:], known)
            i = end(e, i) if e[i] in PAIRS else i + 1
    if e[0] in ("(", "{") and end(e, 0) == len(e):
        return fixed(e[1:-1], known)
    if e[:3] == ["String", "::", "from"] and e[3:4] == ["("]:
        return end(e, 3) == len(e) and fixed(e[4:-1], known)
    if normalized(e) in {"String::new()", "Vec::new()", "vec![]"}:
        return True
    if e[:2] == ["format", "!"] and end(e, 2) == len(e):
        return fixed_format(list(split_args(e[3:-1])), known)
    if len(e) > 5 and e[-5:-2] == [".", "join", "("] and literal(e[-2]) is not None and e[-1] == ")":
        return fixed(e[:-5], known)
    if e[:3] == ["vec", "!", "["] and end(e, 2) == len(e):
        if e[4:5] == [";"]:
            return literal(e[3]) == "?"  # 元素个数可以变，每一项仍只是绑定占位符。
        return all(fixed(a, known) for a in split_args(e[3:-1]))
    if e[0] == "match" and "{" in e:
        start = e.index("{")
        if end(e, start) == len(e):
            arms = list(split_args(e[start+1:-1]))
            return bool(arms) and all("=>" in a and fixed(a[a.index("=>")+1:], known) for a in arms)
    if e[0] == "if" and "{" in e:
        start = e.index("{")
        after = end(e, start)
        return (e[after:after+1] == ["else"] and fixed(e[start+1:after-1], known)
                and fixed(e[after+1:], known))
    if ("ranking:fixed" in known and e[:6] == ["crate", "::", "ranking_query", "::",
                                                "personal_ranking_order_clause", "("]):
        return end(e, 5) == len(e) - 1 and e[-1] == "?"
    return False


def fixed_format(args, known):
    if not args or len(args[0]) != 1 or literal(args[0][0]) is None:
        return False
    named, positional = {}, []
    for arg in args[1:]:
        if arg[1:2] == ["="]:
            named[arg[0]] = arg[2:]
        else:
            positional.append(arg)
    auto = 0
    try:
        holes = list(Formatter().parse(literal(args[0][0])))
    except ValueError:
        return False
    for _, hole, spec, conversion in holes:
        if spec or conversion:
            return False
        if hole is None:
            continue
        if not hole or hole.isdecimal():
            index = int(hole) if hole else auto
            auto += not hole
            if index >= len(positional) or not fixed(positional[index], known):
                return False
        elif not fixed(named.get(hole, [hole]), known):
            return False
    return True


# 这些仅是 SQL 参数的位置，不是函数名豁免：定义只信任此形参，调用端逐个检查实参。
# 转交整条 SQL，或转交排序/谓词/聚合片段。后者还必须保留静态字符串形参。
SQL_SLOT = {"query_rows": 1, "tagging_sources": 1, "read_counts": 1, "read_hash": 1, "aggregate": 1,
            "language_items": 1, "active_from": 1, "document_totals": 2,
            "read_page": 4, "read_items": 4, "and": 0, "bind": 0}
STATIC_SLOT = {"read_hash", "and", "bind", "read_page", "read_items", "active_from", "document_totals"}
DB_METHODS = {"prepare": 1, "prepare_cached": 1, "prepare_with_flags": 2, "execute_batch": 1,
              "execute": 2, "query_row": 3, "query_row_and_then": 3}


def forwarded(sig):
    if len(sig) < 3 or sig[0] != "fn" or sig[1] not in SQL_SLOT:
        return set()
    name = sig[1]
    pos = sig.index("(")
    params = list(typed_parts(sig[pos+1:end(sig, pos)-1]))
    index = SQL_SLOT[name] + (name in {"and", "bind"})
    if index >= len(params):
        return set()
    p = params[index]
    types = {"&'staticstr"} if name in STATIC_SLOT else {"&str", "&'staticstr"}
    return {p[0]} if p[1:2] == [":"] and normalized(p[2:]) in types else set()


def call_paren(ts, i):
    j = i + 1
    if ts[j:j+2] == ["::", "<"]:
        j, depth = j + 2, 1
        while j < len(ts) and depth:
            depth += int(ts[j] == "<") - int(ts[j] == ">")
            j += 1
    return j if ts[j:j+1] == ["("] else None


def fixed_ranking_order(ts):
    # 跨模块唯一的排序构造器。不能只看名字或 &'static str（动态值也可能被 leak）。
    for _, _, h, body in items(ts):
        if h[:2] != ["fn", "personal_ranking_order_clause"] or not body or body[:3] != ["match", "kind", "{"]:
            continue
        if end(body, 2) != len(body):
            continue
        arms = list(split_args(body[3:-1]))
        def literal_arm(a):
            if a[1:3] != ["=>", "Ok"] and a[1:3] != ["=>", "Err"]:
                return False
            if not (literal(a[0]) is not None or a[0] == "_") or a[3:4] != ["("] or end(a, 3) != len(a):
                return False
            args = list(split_args(a[4:-1]))
            return len(args) == 1 and fixed(args[0], set())
        return bool(arms) and all(literal_arm(a) for a in arms)
    return False


def origins(fn, signature, constants):
    known, parameters, invalidated = set(constants), set(), set()
    if "(" in signature and signature[:1] == ["fn"]:
        p = signature.index("(")
        for param in typed_parts(signature[p+1:end(signature, p)-1]):
            if ":" not in param:
                continue
            j = param.index(":")
            var = param[j-1]
            parameters.add(var)
            if normalized(param[j+1:]) in {"&PageFilter", "PageFilter"}:
                known.add(var + ".sql")
    assignments, appends = {}, {}
    for i, t in enumerate(fn):
        j = i + 1 + (fn[i+1:i+2] == ["mut"])
        if t == "let" and j < len(fn) and fn[j].isidentifier():
            k = j + 1
            if fn[k:k+1] == [":"]:
                while k < len(fn) and fn[k] not in {"=", ";"}:
                    k += 1
            if fn[k:k+1] == ["="]:
                value = rhs(fn, k+1)
                assignments.setdefault(fn[j], []).append(value)
                if value[:2] == ["PageFilter", "::"]:
                    known.add(fn[j] + ".sql")
        if i and fn[i-1] in (";", "{", "}") and fn[i+1:i+2] == ["="] and t.isidentifier():
            assignments.setdefault(t, []).append(rhs(fn, i+2))
        if fn[i+1:i+2] == ["+="]:
            appends.setdefault(t, []).append(rhs(fn, i+2))
        if fn[i-2:i] == ["&", "mut"] or (fn[i-1:i] == ["for"] and fn[i+1:i+2] == ["in"]):
            invalidated.add(t)
        if fn[i+1:i+2] == ["."] and fn[i+3:i+4] == ["("]:
            op = fn[i+2]
            if op in {"push_str", "push"}:
                appends.setdefault(t, []).append(fn[i+4:end(fn, i+3)-1])
            elif op not in {"as_str", "clone", "to_owned", "to_string", "into", "join", "len", "trim", "is_empty"}:
                invalidated.add(t)
        if t in {"write", "writeln"} and fn[i+1:i+2] == ["!"]:
            args = list(split_args(fn[i+3:end(fn, i+2)-1]))
            if args and len(args[0]) == 1:
                appends.setdefault(args[0][0], []).append(
                    ["format", "!", "("] + fn[i+5:end(fn, i+2)-1] + [")"])
    # 任何重赋值、同名遮蔽、非固定追加或不透明的可变引用均不能沿用原先的证明。
    invalidated.update(parameters & assignments.keys())
    known.difference_update(parameters - forwarded(signature), assignments, appends, invalidated)
    known.difference_update("call:" + k for k in parameters | assignments.keys())
    while True:
        new = {k for k, values in assignments.items() if k not in known and k not in invalidated and
               all(fixed(v, known) for v in values + appends.get(k, []))}
        if not new:
            return known, assignments, appends
        known.update(new)


# SQLite 的引号、标识符与注释中的问号并不需要绑定。
SQL_TOKEN = re.compile(r'''--[^\n]*|/\*.*?(?:\*/|$)|'(?:''|[^'])*'|"(?:""|[^"])*"|`(?:``|[^`])*`|\[[^]]*\]'''
                       r'''|(?P<slot>\?\d*|[:@$]\w+)''', re.S)


def literal_needs_binding(expr, assignments):
    """追踪传给执行器的字面量及局部别名；运行时绑定由实跑的 Rust 用例核验。"""
    pending, seen = [expr], set()
    while pending:
        value = pending.pop()
        while value[:1] == ["&"]:
            value = value[1:]
        if len(value) != 1:
            continue
        token = value[0]
        if (sql := literal(token)) is not None:
            if any(m.lastgroup == "slot" for m in SQL_TOKEN.finditer(sql)):
                return True
        elif token not in seen:
            seen.add(token)
            pending.extend(assignments.get(token, ()))
    return False


def sql_problems(fn, known, assignments, appends, adapters):
    for name, values in appends.items():
        builds_sql = BUILDER.match(name) or any(
            SQL.search(literal(t) or "") for expr in assignments.get(name, []) for t in expr)
        if builds_sql and any(not fixed(v, known) for v in values):
            yield name + " 追加了非固定 SQL 片段"
    for i, t in enumerate(fn):
        if t in ("sql_text", "sql_optional_text"):
            yield "旧值转义 " + t
        if t in ("format", "format_args", "write", "writeln") and fn[i+1:i+2] == ["!"]:
            args = list(split_args(fn[i+3:end(fn, i+2)-1]))
            if t.startswith("write"):
                dest, args = args[0], args[1:]
            else:
                dest = []
            if args and len(args[0]) == 1 and (template := literal(args[0][0])) is not None:
                if SQL.search(template) or any(BUILDER.match(x) for x in dest):
                    if not fixed_format(args, known):
                        yield "SQL 插值：" + " ".join(template.split())[:90]
        # filter.sql 可以放进模板，前提是初值和每次修改仍是固定片段。bindings 不属于 SQL。
        if t in ("PageFilter", "Self") and fn[i+1:i+2] == ["{"]:
            for field in split_args(fn[i+2:end(fn, i+1)-1]):
                if field[:1] == ["sql"] and not fixed(field[2:] or field, known):
                    yield "SQL 字段含动态初值"
        if t == "sql" and fn[i-1:i] == ["."]:
            if fn[i+1:i+2] == ["="] and not fixed(rhs(fn, i+2), known):
                yield "SQL 字段含动态赋值"
            if (fn[i+1:i+2] == ["."] and fn[i+2] not in
                    {"push_str", "push", "as_str", "clone", "trim", "len", "is_empty"}):
                yield f"未核对的 SQL 字段操作：{fn[i+2]}"
            if fn[max(0,i-4):i-2] == ["&", "mut"]:
                yield "SQL 字段不能交给不透明的可变引用"
        if (s := literal(t)) is not None and SQL.search(s) and fn[i+1:i+3] == [".", "replace"]:
            args = list(split_args(fn[i+4:end(fn, i+3)-1]))
            if not all(fixed(a, known) for a in args):
                yield "SQL 字面量动态替换：" + s[:70]
        if t in DB_METHODS or t in adapters:
            method = fn[i-1:i] == ["."]
            associated = fn[i-1:i] == ["::"]
            if t in DB_METHODS and not (method or associated):
                continue
            j = call_paren(fn, i)
            if j is None:
                yield f"{t} 必须直接调用以核对 SQL 实参"
                continue
            args = list(split_args(fn[j+1:end(fn, j)-1]))
            if t in DB_METHODS:
                # Statement::execute(params) 和 query_row(params, map) 的首参不是 SQL。
                slot = int(associated)
                if len(args) - slot < DB_METHODS[t]:
                    continue
            else:
                slot = SQL_SLOT[t] + int(t in {"and", "bind"} and not method)
            if slot >= len(args) or not fixed(args[slot], known):
                yield f"{t} 的 SQL 参数不是可证实的固定片段或占位符"
                continue
            if t == "execute_batch":
                empty = True
            elif t in {"execute", "query_row", "query_row_and_then", "query_rows"} and slot + 1 < len(args):
                empty = normalized(args[slot + 1]).removeprefix("rusqlite::") in {"[]", "()", "params![]", "named_params![]"}
            else:
                empty = False
            if empty and literal_needs_binding(args[slot], assignments):
                yield f"{t} 的 SQL 有占位符但未传绑定值"
        if t in assignments and fn[i+1:i+2] == ["="] and t not in known:
            for expr in assignments[t]:
                if (("+" in expr or "replace" in expr) and
                        (BUILDER.match(t) or any(SQL.search(literal(x) or "") for x in expr))):
                    yield t + " 通过拼接/替换构造 SQL"


def code_units(ts):
    for _, _, vis, h, body in module_items(ts):
        if body is None or h[0] in {"struct", "enum", "mod"}:
            continue
        if h[0] in {"impl", "trait"}:
            for _, member_vis, member, block in items(body):
                if block is not None:
                    yield member_vis, member, block
        else:
            yield vis, h, body  # 包括本域的宏正文，不能把执行入口藏进宏来跳过检查。


def sql_report(tree):
    report = []
    ranking = any(fixed_ranking_order(ts) for p, ts in tree.items() if module_scope(p) == ("ranking_query",))
    for path, ts in storage_files(tree).items():
        # 只认本模块以字符串字面量初始化的常量，不因别处恰好有同名 const 而信任输入。
        constants = {h[1] for _, _, _, h, _ in module_items(ts) if h[:1] == ["const"] and
                     "=" in h and len(h[h.index("=")+1:]) == 1 and literal(h[-1]) is not None}
        if ranking:
            constants.add("ranking:fixed")
        for _, _, _, h, _ in module_items(ts):
            if h[0] == "use" and "as" in h:
                for parts, alias in exported_paths(h[1:]):
                    if parts[-1] in SQL_SLOT and parts[-1] != alias:
                        report.append(f"{path} · SQL 适配器 {parts[-1]} 不能以别名跳过实参检查")
        functions = list(code_units(ts))
        # 同名函数若已改为接收 Statement、枚举或行集合，不能把其中的业务参数误认作 SQL。
        # 其函数体内的 prepare/query_rows 仍逐项检查，其他模块转交 SQL 的调用也不豁免。
        adapters = set(SQL_SLOT)
        declared = {sig[1] for _, sig, _ in functions if sig[:1] == ["fn"]}
        forwards_sql = {sig[1] for _, sig, _ in functions if forwarded(sig)}
        adapters -= declared - forwards_sql
        helpers = set()
        for _, sig, body in functions:
            if sig[0] == "fn" and sig[-2:] == ["->", "String"] and not {"return", "?"} & set(body):
                tail = i = 0
                while i < len(body):
                    if body[i] == ";":
                        tail = i + 1
                    i = end(body, i) if body[i] in PAIRS else i + 1
                known, _, _ = origins(body, sig, constants | forwarded(sig))
                if fixed(body[tail:], known):
                    helpers.add("call:" + sig[1])
        for vis, sig, body in functions:
            name = sig[1] if len(sig) >= 2 else sig[0]
            incoming = forwarded(sig)
            if incoming and (vis in {"pub", "pub(crate)"} or (vis == "pub(super)" and module_scope(path) == ("storage",))):
                report.append(f"{path}::{name} · 接受 SQL 的适配器不能对 storage 外公开")
            env = origins(body, sig, constants | helpers | incoming)
            problems = set(sql_problems(body, *env, adapters))
            if name in {"sql_text", "sql_optional_text"}:
                problems.add("遗留值转义函数")
            report.extend(f"{path}::{name} · {p}" for p in sorted(problems))
    return report
