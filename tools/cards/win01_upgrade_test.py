"""在当前主机运行 WIN-01 原生 SQLite/路径专项。只用合成夹具，不启动桌面应用。"""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from offline_runtime import offline_cargo_env


ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "apps/desktop/src-tauri/Cargo.toml"


def main():
    # Windows 不依赖 bash，也不把在其他系统上拼出的字符串当 Windows 文件系统实测。
    required = {f"win01_{n:03}_to_044" for n in range(39, 44)}
    required.update(("win01_044_to_045", "win01_045_reopen"))
    required.update(("win01_044_to_046","win01_045_to_046", "win01_046_reopen"))
    required.update((
        "win01_busy_wal_restore_keeps_old_writes_and_retries",
        "win01_concurrent_backup_names_are_exclusive",
        "win01_failed_result_publication_keeps_pending_marker",
        "win01_missing_source_is_not_created_by_backup",
        "win01_refuses_windows_device_and_stream_names_before_io",
        "win01_only_production_release_may_use_the_production_tree",
        "win01_refresh_uses_native_identity_components_before_io",
    ))
    if os.name == "nt":
        required.update(("win01_windows_drive_unc_and_extended_paths",
                         "win01_windows_deny_delete_preserves_original_until_unlock"))
    elif os.name == "posix":
        required.add("win01_sidecar_names_preserve_native_filename_bytes")

    with tempfile.TemporaryDirectory(prefix="fsl-win01-") as temp:
        env = offline_cargo_env(dict(os.environ, TMPDIR=temp, TMP=temp, TEMP=temp), MANIFEST)
        command = ["cargo", "test", "--offline", "--locked", "--manifest-path", str(MANIFEST),
                   "--lib", "--", "--test-threads=4", "backup::tests::win01_",
                   "dev_guard::tests::win01_", "rankings_live::tests::win01_",
                   "storage::tests::win01_upgrade::win01_"]
        passed: set[str] = set()
        with subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT, text=True, errors="replace") as child:
            assert child.stdout is not None  # stdout=PIPE
            for line in child.stdout:
                print(line, end="", flush=True)
                found = re.fullmatch(r"test [^ ]*::(win01_\w+) \.\.\. ok", line.rstrip())
                if found:
                    passed.add(found.group(1))
            status = child.wait()
        if status:
            return status
        if missing := required - passed:
            print("未执行专项：" + ", ".join(sorted(missing)), file=sys.stderr)
            return 1
        print(f"{sys.platform}: {len(passed)} 个原生专项通过；覆盖安装不在本命令内。")
        return 0


if __name__ == "__main__":
    sys.exit(main())
