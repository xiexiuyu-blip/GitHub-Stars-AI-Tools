"""检查安装目录和嵌入前的网页资源；诊断只报规则名，不输出匹配内容。"""
from collections.abc import Iterable
import json
import mmap
import os
from pathlib import Path
import re
import sys

FORBIDDEN_SUFFIXES = {".db", ".sqlite", ".sqlite3", ".pdb", ".log", ".tmp", ".pem", ".map"}
CREDENTIAL = re.compile(rb"(?:gh[pousr]_[A-Za-z0-9]{35,}|github_pat_[A-Za-z0-9_]{65,}|sk-proj-[A-Za-z0-9_-]{40,})")


HOME_PATH = re.compile(rb"(?:[a-z]:[\\/]+users[\\/]+|/(?:users|home)/)[\w\x80-\xff][\w. \x80-\xff-]{0,63}[\\/]", re.I)
WIDE_SEP = rb"(?:[\\/]\x00)"
WIDE_HOME_PATH = re.compile(
    rb"(?:[a-z]\x00:\x00" + WIDE_SEP + rb"+u\x00s\x00e\x00r\x00s\x00" + WIDE_SEP +
    rb"+|/\x00(?:u\x00s\x00e\x00r\x00s\x00|h\x00o\x00m\x00e\x00)/\x00)" +
    rb"(?:[\w\x80-\xff]\x00|[\s\S][^\x00])(?:[\w. \x80-\xff-]\x00|[\s\S][^\x00]){0,63}" + WIDE_SEP, re.I)
API_ORIGIN = "https://api.github.com"
API_USER = re.compile(r"/users/[A-Za-z0-9](?:[A-Za-z0-9-]{0,37}[A-Za-z0-9])?/")

KEY_BLOCK = re.compile(rb"-----BEGIN [A-Z ]*PRIVATE KEY-----\r?\n[A-Za-z0-9+/=\r\n]{80,}-----END ")


BUILD_ROOTS = ("工作区", "构建账号目录", "临时目录")
CASES = ("twenty_sequential_captures_fetch_and_reopen_without_external_tools",
         "win01_039_to_043", "win01_039_to_044", "win01_046_reopen")
COMPONENTS = {"gsat-desktop.exe": "主程序", "zvec_c_api.dll": "zvec",
              "microsoftedgewebview2runtimeinstaller.exe": "WebView2"}
SOURCE_HINTS = ("libsqlite3-sys", "aws-lc-sys", "onig_sys", "onnxruntime", "zvec", "ring-",
                ".cargo/registry", ".rustup/", "src-tauri", "win01-cargo", "win01-package", ".pdb")


def marker_hits(data: mmap.mmap, needles: set[tuple[bytes, str, str]]) -> list[str]:
    hits: set[str] = set()
    for needle, encoding, rule in needles:
        pos = data.find(needle)
        # 单个命中就拒绝产物；只用有限样本归类，不将路径、二进制片段或任意文件名写入公共日志。
        for _ in range(64):
            if pos < 0:
                break
            start = pos + len(needle)
            tail = data[start:start + 512].decode(encoding, errors="ignore").partition("\0")[0].replace("\\", "/").lower()
            hints = [tag for tag in SOURCE_HINTS if tag in tail]
            hits.add("/".join([rule, *hints]))
            pos = data.find(needle, start)
    return sorted(hits)


def is_public_repos_url(data: mmap.mmap, hit: re.Match[bytes], encoding: str) -> bool:
    try:
        user = hit[0].decode(encoding)
    except UnicodeDecodeError:
        return False
    if not API_USER.fullmatch(user):
        return False
    origin, route = (s.encode(encoding) for s in (API_ORIGIN, "repos"))
    start, end = hit.start() - len(origin), hit.end() + len(route)
    if start < 0 or data[start:hit.start()] != origin or data[hit.end():end] != route:
        return False
    # 只认边界完整的单个 API 地址；不把相邻二进制、查询参数或后续路径当作网址放行。
    unit = len("/".encode(encoding))
    boundaries = {s.encode(encoding) for s in "\0\"' \r\n\t"}
    return ((start == 0 or data[max(0, start-unit):start] in boundaries)
            and (end == len(data) or data[end:end+unit] in boundaries))


def check_home_paths(data: mmap.mmap) -> int:
    urls = 0
    for pattern, encoding in ((HOME_PATH, "utf-8"), (WIDE_HOME_PATH, "utf-16le")):
        for hit in pattern.finditer(data):
            if is_public_repos_url(data, hit, encoding):
                urls += 1
                continue
            unit = len("/".encode(encoding))
            left = data[max(0, hit.start()-128*unit):hit.start()].decode(encoding, errors="replace").split("\0")[-1]
            tail = data[hit.end():hit.end()+512*unit].decode(encoding, errors="replace").split("\0", 1)[0]
            tail = tail.replace("\\", "/").lower()
            shape = "POSIX" if hit[0].startswith(b"/") else "Windows"
            leading = hit[0][:4*unit].decode(encoding, errors="replace")
            context = "网址上下文未证实" if "://" in left + leading else "未归类"
            hints = [tag for tag in SOURCE_HINTS if tag in tail]
            raise ValueError("第一方产物含绝对用户目录：" + "/".join([shape, encoding, context, *hints]))
    return urls


def check(root: Path, prefixes: Iterable[str | None], *, cargo_exe: bool = False,
          verified_urls: list[int] | None = None) -> int:
    files = 0
    if root.is_symlink() or (cargo_exe and (root.name != "gsat-desktop.exe" or not root.is_file())):
        raise ValueError("预检目标不是本次主程序或扫描目录是链接")
    markers = [(v, BUILD_ROOTS[i] if i < len(BUILD_ROOTS) else "构建目录")
               for i, v in enumerate(prefixes) if v and len(v) > 4]
    markers.extend((case, "验收夹具") for case in CASES)
    needles = {(v.replace("\\", sep).encode(enc), enc, label) for v, label in markers
               for sep in ("/", "\\") for enc in ("utf-8", "utf-16le")}
    for item in ((root,) if cargo_exe else root.rglob("*")):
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
            hits = marker_hits(data, needles)
            if hits:
                component = COMPONENTS.get(item.name.lower(), "其他依赖或资源")
                raise ValueError(f"{component}含构建机绝对路径或验收夹具标记：{', '.join(hits)}")
            if item.name.lower() == "gsat-desktop.exe" or item.suffix.lower() in {".js", ".mjs", ".css", ".html", ".md"}:
                urls = check_home_paths(data)
                if verified_urls is not None and urls:
                    verified_urls.append(urls)
            if CREDENTIAL.search(data) or KEY_BLOCK.search(data):
                raise ValueError("产物含疑似业务凭据；匹配值已隐藏")
    if not files:
        raise ValueError("缺少待检查的产物")
    return files


if __name__ == "__main__":
    prefixes = [os.environ.get(v) for v in ("GITHUB_WORKSPACE", "USERPROFILE", "RUNNER_TEMP")]
    paths = sys.argv[1:]
    cargo_exe = paths[:1] == ["--cargo-exe"]
    if cargo_exe:
        paths = paths[1:]
    if not paths or (cargo_exe and len(paths) != 1):
        raise SystemExit("需要待扫描的目录，或 --cargo-exe 和唯一主程序")
    counts: list[int] = []
    verified: list[int] = []
    for i, path in enumerate(paths, 1):
        try:
            counts.append(check(Path(path), prefixes, cargo_exe=cargo_exe, verified_urls=verified))
        except ValueError as exc:
            raise SystemExit(f"输入 {i}：{exc}") from None
        except OSError:
            raise SystemExit(f"输入 {i}：无法完整读取待检产物") from None
    print(json.dumps({"scannedFiles": counts, "hits": 0, **({"verifiedApiUrls": sum(verified)} if verified else {})}))
