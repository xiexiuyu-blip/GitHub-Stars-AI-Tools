"""为 Windows NSIS 准备应用同目录的 VC DLL，以实际 PE 导入和 Cargo 链接记录为准。"""
import hashlib
import json
import mmap
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

TAURI = Path(__file__).resolve().parents[1] / "src-tauri"
TARGET = "x86_64-pc-windows-msvc"
# ort-sys 2.0.0-rc.12/build/download/dist.txt 的 CPU / x64 分发项。
ORT_DIST = "b685bfc8d336e0ba95c066a7a982c03aa6dedd528a492eb99ca4ccb7f3af9e7a"
EXE = "gsat-desktop.exe"
ZVEC = "zvec_c_api.dll"
MANIFEST = "win-01-dependencies.json"
VC = re.compile(r"(?:vcruntime|msvcp|msvcr|concrt|vcomp|vcamp|vccorlib)\d[\w.]*\.dll\Z", re.I)


def digest(path: Path) -> str:
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def nsis_file_hashes(name: str, path: Path) -> dict[str, str]:
    if name != EXE:
        return {"sha256": digest(path)}
    # Tauri 在 beforeBundleCommand 之后只替换打包类型标记，打完包会还原 Cargo 原件。
    marker = b"__TAURI_BUNDLE_TYPE_VAR_UNK"
    with path.open("rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as data:
        pos = data.find(marker)
        if pos < 0 or data.find(marker, pos + 1) >= 0:
            raise ValueError("主程序缺少唯一的 Tauri 打包类型标记")
        with memoryview(data) as view:
            shipped = hashlib.sha256(view[:pos])
            shipped.update(b"__TAURI_BUNDLE_TYPE_VAR_NSS")
            shipped.update(view[pos + len(marker):])
            return {"cargoSha256": hashlib.sha256(view).hexdigest(), "sha256": shipped.hexdigest()}


def parse_dependents(output):
    active = False
    found = set()
    for line in output.splitlines():
        item = line.strip().lower()
        if item.endswith("dependencies:"):
            active = True  # 普通及延迟加载段都要检查。
        elif item == "summary":
            break
        elif active and item:
            if not re.fullmatch(r"[a-z0-9_+-][a-z0-9_.+-]*\.(?:dll|drv)", item):
                raise ValueError("dumpbin 返回无法辨认的导入项")
            found.add(item)
    if not active:
        raise ValueError("dumpbin 未返回依赖段，拒绝把空结果视为无依赖")
    return sorted(found)


def import_closure(inspect, redist_names):
    pending, graph, vc, system = [EXE], {}, set(), set()
    while pending:
        name = pending.pop()
        if name in graph:
            continue
        graph[name] = inspect(name)
        for dep in graph[name]:
            if dep == ZVEC:
                pending.append(dep)
            elif dep in redist_names:
                vc.add(dep)
                pending.append(dep)
            elif VC.fullmatch(dep) or dep == "ucrtbased.dll" or dep.startswith("onnxruntime"):
                raise ValueError(f"不允许从 Runner 的系统目录借用 {dep}；请复核 x64 运行库或 ONNX 链接方式")
            else:
                system.add(dep)
    if ZVEC not in graph:
        raise ValueError("桌面主程序未导入已锁定的 zvec DLL")
    return graph, vc, system


def static_ort(build):
    outputs = list(build.glob("ort-sys-*/output"))
    if len(outputs) != 1:
        raise ValueError("未找到唯一的 ort-sys 构建记录，请使用独立的 Cargo 目标目录")
    lines = outputs[0].read_text("utf-8").splitlines()
    lib, search = "cargo:rustc-link-lib=", "cargo:rustc-link-search="
    return ort_linkage([line[len(lib):] for line in lines if line.startswith(lib)],
                       [line[len(search):] for line in lines if line.startswith(search)])


def ort_linkage(linked_libs: list[str], linked_paths: list[str]):
    if "static=onnxruntime" not in linked_libs:
        raise ValueError("缺少 ONNX 静态链接的正向证据")
    roots = {Path(p.removeprefix("native=")) for p in linked_paths if p.startswith("native=")}
    libs = [d / "onnxruntime.lib" for d in roots if d.name == ORT_DIST and d.parent.name == TARGET]
    if len(libs) != 1 or not libs[0].is_file():
        raise ValueError("ONNX 链接输入与锁定的 Windows x64 CPU 分发不一致")
    with libs[0].open("rb") as f:
        if f.read(8) != b"!<arch>\n":
            raise ValueError("ONNX 链接输入不是 COFF 库")
    return {"name": "ONNX Runtime", "version": "1.24.2", "ortSys": "2.0.0-rc.12",
            "linkage": "static", "archiveSha256": ORT_DIST, "library": libs[0].name,
            "librarySha256": digest(libs[0]), "libraryBytes": libs[0].stat().st_size}


ORT_PACKAGE = "registry+https://github.com/rust-lang/crates.io-index#ort-sys@2.0.0-rc.12"


def cargo_ort(receipt: Path, exe: Path):
    links, binaries, builds, seals = [], [], [], []
    with receipt.open(encoding="utf-8") as stream:
        for line in stream:
            if not line.startswith("{"):
                continue  # beforeBuildCommand 的普通前端构建输出不是 Cargo 消息。
            msg = json.loads(line)
            reason = msg.get("reason")
            if reason == "build-script-executed" and msg["package_id"] == ORT_PACKAGE:
                links.append((msg["linked_libs"], msg["linked_paths"]))
            elif reason == "compiler-artifact" and msg["target"]["kind"] == ["bin"] and msg["target"]["name"] == exe.stem:
                binaries.append(Path(msg["executable"]))
            elif reason == "build-finished":
                builds.append(msg["success"])
            elif reason == "win01-executable":
                seals.append(msg["sha256"])
    if len(links) != 1:
        raise ValueError(f"本次 Cargo 构建报告了 {len(links)} 条锁定版本的 ort-sys 链接记录，预期 1 条")
    if builds != [True] or binaries != [exe] or seals != [digest(exe)]:
        raise ValueError("Cargo 成功回执、release 程序路径或文件摘要不一致")
    return ort_linkage(*links[0])


def require_x64(path, gui=False):
    with path.open("rb") as f:
        if f.read(2) != b"MZ":
            raise ValueError(f"{path.name} 不是 PE 文件")
        f.seek(0x3c)
        f.seek(struct.unpack("<I", f.read(4))[0])
        if f.read(6) != b"PE\x00\x00\x64\x86":
            raise ValueError(f"{path.name} 不是 AMD64 二进制")
        f.seek(18, 1)  # COFF header 剩余部分，之后是 PE32+ optional header。
        if f.read(2) != b"\x0b\x02":
            raise ValueError(f"{path.name} 不是 PE32+")
        f.seek(66, 1)
        if gui and f.read(2) != b"\x02\x00":
            raise ValueError("桌面主程序不是 Windows GUI 子系统")


def command(args, stdin=None):
    proc = subprocess.run(args, input=stdin, encoding="utf-8", errors="replace",
                          stdout=subprocess.PIPE, timeout=120, env={**os.environ, "VSLANG": "1033"})
    if proc.returncode:
        raise RuntimeError(f"{Path(args[0]).name} 失败，退出码 {proc.returncode}")
    return proc.stdout


def vs_tools():
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    vs = command([vswhere, "-latest", "-products", "*", "-requires",
                  "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property",
                  "installationPath", "-utf8"]).strip()
    if not vs or not Path(vs).is_absolute():
        raise ValueError("找不到带 x64 C++ 工具的 Visual Studio")
    vc = Path(vs) / "VC"
    def default(component):
        v = (vc / "Auxiliary/Build" / f"Microsoft.{component}Version.default.txt").read_text("utf-8-sig").strip()
        if not re.fullmatch(r"\d+(?:\.\d+)+", v):
            raise ValueError("Visual Studio 默认工具版本无效")
        return v
    dumpbin = vc / "Tools/MSVC" / default("VCTools") / "bin/Hostx64/x64/dumpbin.exe"
    redist_version = default("VCRedist")
    redist = vc / "Redist/MSVC" / redist_version / "x64"
    sources = {}
    for group in ("CRT", "OpenMP"):
        for dll in redist.glob(f"Microsoft.VC*.{group}/*.dll"):
            name = dll.name.lower()
            if name in sources:
                raise ValueError(f"多个 VC 再分发目录提供 {name}，拒绝猜测")
            sources[name] = dll
    if not sources or not dumpbin.is_file():
        raise ValueError("未安装 x64 VC Redist 或 dumpbin")
    return dumpbin, sources, redist_version


def validate_sources(system, vc_files):
    # System32 里也可能有开发机单独安装的运行库；不能只用 Test-Path 判作系统库。
    script = r'''
$ErrorActionPreference = 'Stop'
Import-Module ([IO.Path]::Combine($PSHOME, 'Modules', 'Microsoft.PowerShell.Security', 'Microsoft.PowerShell.Security.psd1')) -ErrorAction Stop
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$inputSet = [Console]::In.ReadToEnd() | ConvertFrom-Json
foreach ($name in $inputSet.system) {
    if ($name -match '^(api|ext)-ms-win-') { continue }
    $item = Get-Item -LiteralPath (Join-Path ([Environment]::SystemDirectory) $name)
    if ($item.VersionInfo.ProductName -notmatch 'Windows.*Operating System') {
        throw "Unclassified Windows dependency: $name"
    }
}
foreach ($path in $inputSet.vc) {
    $sig = Get-AuthenticodeSignature -LiteralPath $path
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation(,|$)') {
        throw "Invalid Microsoft redistributable signature: $([IO.Path]::GetFileName($path))"
    }
}
'''
    shell = os.environ.get("FSL_WIN01_PWSH") or str(Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe")
    command([shell, "-NoProfile", "-NonInteractive", "-Command", script],
            json.dumps({"system": sorted(system), "vc": list(map(str, vc_files))}))


def bundle(stage):
    target = Path(os.environ.get("CARGO_TARGET_DIR", TAURI / "target")).resolve()
    releases = [d for d in (target / TARGET / "release", target / "release") if (d / EXE).is_file()]
    if len(releases) != 1:
        raise ValueError("缺少唯一的 x64 release 主程序，请使用独立的 Cargo 目标目录")
    release = releases[0]
    receipt = os.environ.get("FSL_WIN01_CARGO_RECEIPT")
    ort = cargo_ort(Path(receipt), release / EXE) if receipt else static_ort(release / "build")
    dumpbin, redist, vc_version = vs_tools()
    files = {EXE: release / EXE, ZVEC: stage.parent / ZVEC, **redist}
    def inspect(name):
        require_x64(files[name], gui=name == EXE)
        return parse_dependents(command([dumpbin, "/nologo", "/dependents", files[name]]))
    graph, needed, system = import_closure(inspect, set(redist))
    validate_sources(system, [redist[n] for n in sorted(needed)])
    info = {
        "schemaVersion": 1, "target": TARGET, "onnxRuntime": ort, "vcRedistVersion": vc_version,
        "vcDeployment": "app-local", "webView2": "offlineInstaller", "systemImports": sorted(system),
        "files": [{"name": n, "bytes": files[n].stat().st_size, **nsis_file_hashes(n, files[n]),
                   "imports": graph[n]} for n in sorted(graph)],
    }
    # 只替换本脚本管理的再分发项；拒绝把残留文件或链接带进安装包。
    for old in stage.iterdir():
        if old.is_symlink() or not old.is_file() or (old.name != MANIFEST and not VC.fullmatch(old.name)):
            raise ValueError("Windows 暂存目录含非本脚本所有的文件，请另用干净构建目录")
    with tempfile.TemporaryDirectory(dir=stage.parent, prefix="win01-staging-") as temp:
        prepared = Path(temp)
        for n in needed:
            shutil.copyfile(redist[n], prepared / n)
            if digest(prepared / n) != digest(redist[n]):
                raise ValueError(f"复制 {n} 后哈希不一致")
        (prepared / MANIFEST).write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")
        for old in stage.iterdir():
            if old.name.lower() not in needed and old.name != MANIFEST:
                old.unlink()
        for f in prepared.iterdir():
            os.replace(f, stage / f.name)
    print(f"Windows x64: {len(needed)} VC DLL(s), {len(system)} system imports; ONNX static.")


def main(mode):
    if sys.platform != "win32" or mode not in {"init", "bundle"}:
        raise ValueError("用法：在 Windows x64 上运行 windows_runtime.py init 或 bundle")
    stage = TAURI / "runtime/win-x64"
    if stage.is_symlink() or stage.parent.is_symlink():
        raise ValueError("拒绝使用链接作为 Windows 运行库暂存目录")
    stage.mkdir(parents=True, exist_ok=True)
    if mode == "bundle":
        bundle(stage)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) == 2 else "")
