"""只在隔离的原生测试宿主中执行专用 IPC 重启和稍后手动再开，不触碰安装版。"""
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile

if __package__:
    from .sync_contract_test import APP
    from .sync_native import SANDBOX, build
else:
    from sync_contract_test import APP
    from sync_native import SANDBOX, build


def check(executable: str, mode: str) -> None:
    with tempfile.TemporaryDirectory(prefix="fsl-native-restore-") as directory:
        home = Path(directory).resolve()
        (home / ".sync-test").touch()
        (home / "tmp").mkdir()
        env = dict(HOME=str(home), CFFIXED_USER_HOME=str(home), FSL_SYNC_TEST_HOME=str(home),
                   TMPDIR=str(home / "tmp") + "/", FSL_RESTORE_PROBE=mode, LANG="en_US.UTF-8", PATH="/usr/bin:/bin")
        sandbox = SANDBOX
        if mode == "resident":
            sandbox = [*SANDBOX[:-1], SANDBOX[-1] + '(allow network-bind (local ip "localhost:*"))(allow network-inbound (local ip "localhost:*"))']
        cmd = sandbox + ["/usr/bin/env", f"DYLD_LIBRARY_PATH={APP / 'runtime'}", executable]

        def launch() -> None:
            process = subprocess.run(cmd, env=env, cwd=home, timeout=45, stdout=subprocess.PIPE,
                                     stderr=subprocess.STDOUT, text=True)
            print(process.stdout, flush=True)
            process.check_returncode()

        launch()
        if mode == "resident":
            receipt = json.loads((home / "resident.json").read_text())
            with socket.socket() as probe:
                probe.bind(("127.0.0.1", receipt["port"]))
            print("RESIDENT_SERVICE|" + json.dumps(dict(**receipt, released=True)), flush=True)
            return
        if mode == "later":
            assert not (home / "checked.json").exists()
            launch()
        # 专用命令必须已经启动第二个 PID；不替它兜底拉起。
        first, second = [json.loads((home / name).read_text()) for name in ("armed.json", "checked.json")]
        assert not (home / "third.json").exists()
        launch()
        third = json.loads((home / "third.json").read_text())
        assert len({r["pid"] for r in (first, second, third)}) == 3
        assert [second["startupState"], third["startupState"]] == ["completed", "none"]
        print("RESTORE_PROCESS|" + json.dumps(dict(mode=mode, first=first, second=second, third=third)), flush=True)


if __name__ == "__main__":
    if sys.platform != "darwin":
        raise SystemExit("原生恢复专项需要隔离的 macOS 开发会话")
    binary = build()
    for route in ("button", "later", "resident"):
        check(binary, route)
