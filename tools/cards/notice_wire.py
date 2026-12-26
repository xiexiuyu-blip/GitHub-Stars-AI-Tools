"""用当前锁文件匹配的离线运行库启动更新提示的匿名回环测试。"""
import os
from pathlib import Path

from offline_runtime import offline_cargo_env


if __name__ == "__main__":
    env = offline_cargo_env(dict(os.environ), Path("apps/desktop/src-tauri/Cargo.toml"))
    env["RUST_TEST_NOCAPTURE"] = "1"
    command = ["tools/cards/run.sh", "rust-test", "loopback_records_one_anonymous_get_and_only_display_fields"]
    os.execve(command[0], command, env)
