"""检查安装目录和嵌入前的网页资源；诊断只报规则名，不输出匹配内容。"""
import json
import mmap
import os
from pathlib import Path
import re
import sys

FORBIDDEN_SUFFIXES = {".db", ".sqlite", ".sqlite3", ".pdb", ".log", ".tmp", ".pem", ".map"}
CREDENTIAL = re.compile(rb"(?:gh[pousr]_[A-Za-z0-9]{35,}|github_pat_[A-Za-z0-9_]{65,}|sk-proj-[A-Za-z0-9_-]{40,})")


HOME_PATH = re.compile(rb"(?:[a-z]:[\\/]+users[\\/]+|/(?:users|home)/)[\w\x80-\xff][\w. \x80-\xff-]{0,63}[\\/]", re.I)
KEY_BLOCK = re.compile(rb"-----BEGIN [A-Z ]*PRIVATE KEY-----\r?\n[A-Za-z0-9+/=\r\n]{80,}-----END ")


def check(root, prefixes):
    files = 0
    markers = [value for value in prefixes if value and len(value) > 4]
    markers += ["twenty_sequential_captures_fetch_and_reopen_without_external_tools", "win01_039_to_043"]
    needles = {v.replace("\\", sep).encode(enc) for v in markers for sep in ("/", "\\") for enc in ("utf-8", "utf-16le")}
    for item in root.rglob("*"):
        if item.is_symlink() or item.name in {".git", "node_modules", "target"}:
            raise ValueError("不允许分发链接、源码元数据或开发目录")
        if not item.is_file():
            continue
        files += 1
        if item.name == ".env" or item.name.startswith(".env.") or item.suffix.lower() in FORBIDDEN_SUFFIXES:
            raise ValueError("安装目录或网页资源含调试、配置或数据库文件")
        if not item.stat().st_size:
            continue
        with item.open("rb") as src, mmap.mmap(src.fileno(), 0, access=mmap.ACCESS_READ) as data:
            if any(data.find(n) >= 0 for n in needles):
                raise ValueError("产物含构建机绝对路径或验收夹具标记")
            if item.name.lower() == "gsat-desktop.exe" or item.suffix.lower() in {".js", ".mjs", ".css", ".html", ".md"}:
                if HOME_PATH.search(data):
                    raise ValueError("第一方产物含绝对用户目录；匹配内容已隐藏")
            if CREDENTIAL.search(data) or KEY_BLOCK.search(data):
                raise ValueError("产物含疑似业务凭据；匹配值已隐藏")
    if not files:
        raise ValueError("缺少待检查的产物")
    return files


if __name__ == "__main__":
    prefixes = [os.environ.get(v) for v in ("GITHUB_WORKSPACE", "USERPROFILE", "RUNNER_TEMP")]
    print(json.dumps({"scannedFiles": [check(Path(p), prefixes) for p in sys.argv[1:]], "hits": 0}))
