"""macOS 专项。Cargo 负责解析当前构建产物，隔离主目录只交给窗口进程。"""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from sync_contract_test import APP, check, source

SANDBOX = ["/usr/bin/sandbox-exec", "-p", "(version 1)(allow default)(deny network*)"]


def build(example="sync_acl"):
    # 调用 cargo 前先核对提交中的生成清单，防止 build.rs 刷新文件掩盖缺项。
    print("主窗口命令", len(check(**source())), flush=True)
    command = ["cargo", "test", "--locked", "--offline", "--manifest-path", str(APP / "Cargo.toml"),
               "--example", example, "--no-run", "--message-format=json"]
    result = subprocess.run(SANDBOX + command, capture_output=True, text=True)
    messages = [json.loads(line) for line in result.stdout.splitlines()]
    if result.returncode:
        for msg in messages:
            if msg.get("message", {}).get("level") == "error":
                print(msg["message"]["rendered"], file=sys.stderr)
        raise SystemExit(result.stderr)
    executable, = [m["executable"] for m in messages if m.get("reason") == "compiler-artifact"
                   and m["target"]["name"] == example and m["executable"] and m["profile"]["test"]]
    return executable


def run(executable):
    with tempfile.TemporaryDirectory(prefix="fsl-sync-acl-") as folder:
        home = Path(folder).resolve()
        (home / ".sync-test").touch()
        temp = home / "tmp"
        temp.mkdir()
        env = dict(HOME=str(home), CFFIXED_USER_HOME=str(home), FSL_SYNC_TEST_HOME=str(home),
                   TMPDIR=str(temp) + "/", LANG="en_US.UTF-8", PATH="/usr/bin:/bin")
        command = ["/usr/bin/env", f"DYLD_LIBRARY_PATH={APP / 'runtime'}", executable]
        result = subprocess.run(SANDBOX + command, cwd=home, env=env, timeout=45,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        print(result.stdout, flush=True)
        if (result.returncode or "ACL|result=" not in result.stdout or
                "LIFECYCLE|cycles=2|windows=1|new_requests=0|hidden_exit=true|" not in result.stdout):
            raise SystemExit(f"未通过原生权限验证，退出码 {result.returncode}")


if __name__ == "__main__":
    if sys.platform != "darwin":
        raise SystemExit("原生权限专项需要有桌面会话的 macOS")
    run(build())
