"""只对拒绝的 Cargo 原件做归因；输出限定为锁定包名、受控类别与源码位置指纹。"""
import hashlib
import json
import mmap
import os
from pathlib import Path
import subprocess
import sys
import tomllib

from package_privacy import HOME_PATH, WIDE_HOME_PATH, is_public_repos_url

ROOT = Path(__file__).resolve().parents[2]
TAURI = ROOT / "apps/desktop/src-tauri"
TARGET = "x86_64-pc-windows-msvc"


def first_rejected(data):
    for pattern, encoding in ((HOME_PATH, "utf-8"), (WIDE_HOME_PATH, "utf-16le")):
        for hit in pattern.finditer(data):
            if not is_public_repos_url(data, hit, encoding):
                return hit[0], encoding
    return None


def contains(path, needle):
    if path.is_symlink() or not path.is_file() or not path.stat().st_size:
        return False
    with path.open("rb") as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as data:
        return data.find(needle) >= 0


def source_locations(directory, needle):
    locations = []
    for source in sorted(directory.rglob("*")):
        if (source.suffix not in {".rs", ".c", ".cpp", ".h", ".cc", ".S", ".in", ".json"}
                or source.is_symlink() or not source.is_file() or source.stat().st_size > 8*1024**2):
            continue
        body = source.read_bytes()
        pos = body.find(needle)
        if pos >= 0:
            # 仅对公开源码的相对文件名求指纹；不对匹配内容求指纹。
            key = source.relative_to(directory).as_posix().encode()
            locations.append([hashlib.sha256(key).hexdigest()[:16], body.count(b"\n", 0, pos) + 1])
            if len(locations) == 8:
                break
    return locations


def trace(exe):
    target = Path(os.environ["CARGO_TARGET_DIR"]).resolve()
    if exe.resolve() != target / TARGET / "release/gsat-desktop.exe":
        raise ValueError
    with exe.open("rb") as stream, mmap.mmap(stream.fileno(), 0, access=mmap.ACCESS_READ) as data:
        match = first_rejected(data)
    if match is None:
        return {"genericHomeMatch": False}
    needle, encoding = match
    registry = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo") / "registry/src"
    lock = tomllib.loads((TAURI / "Cargo.lock").read_text("utf-8"))
    names = {p["name"] + "-" + p["version"]: p["name"] for p in lock["package"]}
    archives = set()
    sources = {}
    with Path(os.environ["FSL_WIN01_CARGO_RECEIPT"]).open(encoding="utf-8-sig") as stream:
        for line in stream:
            if not line.lstrip().startswith("{"):
                continue
            event = json.loads(line)
            if event.get("reason") != "compiler-artifact":
                continue
            parent = Path(event["manifest_path"]).resolve().parent
            if parent == TAURI:
                label, directory = "本项目", TAURI / "src"
            elif parent.is_relative_to(registry.resolve()) and parent.name in names:
                label, directory = names[parent.name], parent
            else:
                continue
            for filename in event["filenames"]:
                lib = Path(filename).resolve()
                if lib.suffix == ".rlib" and lib.is_relative_to(target) and contains(lib, needle):
                    archives.add(label)
                    if label not in sources:
                        sources[label] = source_locations(directory, needle)
    sysroot = subprocess.check_output(["rustc", "--target", TARGET, "--print", "target-libdir"], text=True).strip()
    standard = any(contains(p, needle) for p in Path(sysroot).glob("*.rlib"))
    normalized = needle.decode(encoding, errors="replace").replace("\\", "/").rstrip("/").casefold()
    profile = Path(os.environ["USERPROFILE"]).as_posix().casefold()
    return {"genericHomeMatch": True, "encoding": encoding, "matchesBuildProfileIgnoringCase": normalized == profile,
            "sameBytesInCrates": sorted(archives), "sourceLocations": sources, "sameBytesInRustSysroot": standard}


if __name__ == "__main__":
    try:
        print(json.dumps(trace(Path(sys.argv[1])), ensure_ascii=False))
    except (OSError, ValueError, KeyError, subprocess.SubprocessError):
        sys.exit("未能补充构建输入归因；原件继续拒绝")
