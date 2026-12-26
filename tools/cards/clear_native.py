"""Mac 隔离 WebView，真实清库、退出中断、新进程免登录收集和再次启动。先运行 web-build。"""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from sync_native import APP, SANDBOX, build


def check(executable, modes):
    with tempfile.TemporaryDirectory(prefix="fsl-clear-test-") as directory:
        home = Path(directory).resolve()
        (home / ".sync-test").touch()
        (home / "tmp").mkdir()
        results = {}
        for mode in modes:
            env = dict(HOME=str(home), CFFIXED_USER_HOME=str(home), FSL_SYNC_TEST_HOME=str(home),
                       TMPDIR=str(home / "tmp") + "/", FSL_CLEAR_PROBE=mode,
                       LANG="en_US.UTF-8", PATH="/usr/bin:/bin")
            command = SANDBOX + ["/usr/bin/env", f"DYLD_LIBRARY_PATH={APP / 'runtime'}", executable]
            print("RUN", mode, flush=True)
            try:
                result = subprocess.run(command, cwd=home, env=env, timeout=55, stdout=subprocess.PIPE,
                                        stderr=subprocess.STDOUT, text=True)
            except subprocess.TimeoutExpired as error:
                print((error.stdout or b"").decode(errors="replace"), flush=True)
                raise
            print(result.stdout, flush=True)
            result.check_returncode()
            row = json.loads((home / f"{mode}.json").read_text())
            assert row["mode"] == mode and row["ui"]["passed"] is True
            if mode in ("clear", "resume", "review"):
                assert row["ui"]["cycle"] and row["ui"]["reload"] and len(row["ui"]["blocked"]) == 7
            if mode == "guest":
                assert "EMPTY|" in result.stdout and row["ui"]["welcome"]
            results[mode] = row
        assert len({entry["pid"] for entry in results.values()}) == len(modes)
        if "again" in modes:
            assert results["guest"]["ui"]["capture"] == results["again"]["ui"]["capture"]
        print("PASS", " -> ".join(modes), flush=True)


if __name__ == "__main__":
    if sys.platform != "darwin" or not (APP.parent / "dist/index.html").is_file():
        raise SystemExit("请在 Mac 上先执行 tools/cards/run.sh web-build")
    binary = build("clear_flow")
    for journey in (("restore",), ("unknown",), ("disconnect",), ("review", "guest", "again"), ("clear", "guest", "again"), ("interrupt", "resume", "guest", "again")):
        check(binary, journey)
