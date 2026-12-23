"""为托管 Windows 的 aws-lc-sys 原生编译器生成路径映射；不修改源码或产物。"""
from pathlib import Path
import os
import sys


def write_response(target: Path, profile: Path) -> None:
    if not profile.is_absolute() or profile == Path(profile.anchor):
        raise ValueError("需要独立的构建账号目录")
    roots = {str(profile), profile.as_posix()}
    if os.name == "nt":
        roots.update({r"\\\\?" + "\\" + str(profile), "//?/" + profile.as_posix()})
    if any(c in value for value in roots for c in '"\r\n='):
        raise ValueError("构建账号目录无法无损映射")
    flags = "".join(f'"/clang:-ffile-prefix-map={root}=/build-user"\n' for root in sorted(roots))
    data = flags.encode("utf-8")
    try:
        with target.open("xb") as stream:
            _ = stream.write(data)
    except FileExistsError:
        if target.is_symlink() or target.read_bytes() != data:
            raise ValueError("原生编译参数文件与本轮配置不一致") from None


if __name__ == "__main__":
    try:
        write_response(Path(os.environ["RUNNER_TEMP"]) / "win01-aws-lc.rsp", Path(os.environ["USERPROFILE"]))
    except (OSError, ValueError, KeyError):
        sys.exit("无法为当前构建账号生成原生路径映射")
