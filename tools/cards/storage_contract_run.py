"""把存储模块的测试挂载图与同一工作树的 Rust 实跑结果逐名对账。"""
import re
import subprocess
from collections import Counter
from pathlib import PurePosixPath

if __package__:
    from .storage_contract_rust import module_items
else:
    from storage_contract_rust import module_items


def mounted_cases(tree):
    names = set()
    for path, ts in tree.items():
        parts = PurePosixPath(path).with_suffix("").parts
        if parts[-1] == "mod":
            parts = parts[:-1]
        for nested, attrs, _, header, body in module_items(ts):
            if ["test"] in attrs and header[0] == "fn" and body is not None:
                names.add("::".join((*parts, *nested, header[1])))
    return names


def check_run(expected, lines, code):
    if code:
        raise RuntimeError(f"Rust 存储专项退出 {code}")
    passed = Counter(m[1] for line in lines if (m := re.fullmatch(r"test (storage::\S+) \.\.\. ok", line.strip())))
    if not expected or passed != Counter(expected):
        raise RuntimeError(f"存储测试挂载与实跑不符：缺少 {sorted(expected - passed.keys())}，"
                           f"多出或重复 {sorted((passed - Counter(expected)).keys())}")


def run_mounted_tests(root, test_tree):
    expected = mounted_cases(test_tree)
    print("核对 Rust 存储专项实跑结果", flush=True)
    with subprocess.Popen([root / "tools/cards/run.sh", "rust-test", "storage::"],
                          cwd=root, stdout=subprocess.PIPE, text=True) as child:
        results = []
        for line in child.stdout:
            print(line, end="", flush=True)
            if line.startswith("test storage::"):
                results.append(line)
        check_run(expected, results, child.wait())
    print(f"挂载与通过的 Rust 存储测试一致：{len(expected)} 项", flush=True)
