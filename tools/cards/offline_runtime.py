"""离线验收只选 Cargo.lock 对应的本机 CPU 静态库，不尝试安装或下载。"""
from pathlib import Path
import platform
import re
import sys


def darwin_ort_env(env: dict[str, str], lock: Path, cargo_home: Path, cache: Path,
                   target: str) -> dict[str, str]:
    selected = env.get("ORT_LIB_PATH") or env.get("ORT_LIB_LOCATION")
    if selected:
        paths = {Path(selected)}
    else:
        versions = re.findall(r'^name = "ort-sys"\nversion = "([^"\n/]+)"$', lock.read_text(), re.M)
        paths = set()
        if len(versions) == 1:
            for dist in (cargo_home / "registry/src").glob(
                    f"*/ort-sys-{versions[0]}/build/download/dist.txt"):
                for line in dist.read_text().splitlines():
                    fields = line.split()
                    if (len(fields) == 4 and fields[:2] == ["none", target]
                            and re.fullmatch("[0-9a-f]{64}", fields[3])):
                        paths.add(cache / target / fields[3])
    if len(paths) != 1 or not (next(iter(paths)) / "libonnxruntime.a").is_file():
        raise ValueError("离线验收缺少唯一匹配的 ONNX Runtime 静态库，请设置 ORT_LIB_PATH。")
    return dict(env, ORT_LIB_PATH=str(paths.pop()), ORT_PREFER_DYNAMIC_LINK="0")


def offline_cargo_env(env: dict[str, str], manifest: Path) -> dict[str, str]:
    env = dict(env, CARGO_NET_OFFLINE="true", ORT_SKIP_DOWNLOAD="1")
    if sys.platform != "darwin":
        return env
    arch = platform.machine()
    target = ("aarch64" if arch == "arm64" else arch) + "-apple-darwin"
    runtime = manifest.parent / "runtime"
    if not (runtime / "libzvec_c_api.dylib").is_file():
        raise ValueError("离线验收缺少本包的向量运行库，不尝试下载。")
    env.update(ZVEC_LIB_DIR=str(runtime.resolve()), ZVEC_AUTO_BUILD="0")
    # Cargo 从被测包根目录运行。由 runner 交给 dyld，避免经历史 shell 入口时丢失环境。
    runner = "CARGO_TARGET_" + target.upper().replace("-", "_") + "_RUNNER"
    env.setdefault(runner, "/usr/bin/env DYLD_LIBRARY_PATH=runtime")
    return darwin_ort_env(env, manifest.with_name("Cargo.lock"),
                          Path(env.get("CARGO_HOME") or Path.home()/".cargo"),
                          Path.home()/"Library/Caches/ort.pyke.io/dfbin", target)
