"""托管 Windows 构建与安装演练共用的身份选择。验收附件永远不能匹配正式更新。"""
import json
import os
import re
import sys
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/cards"))
import release_target as target

PROD_ID = "com.foxwork.fox-stars-lab"
VERIFY_ID = PROD_ID + ".verify"
RELEASE_VERSION = target.VERSION
RELEASE_REF = target.REF
VERIFY_REF = "refs/heads/feat/win-01-windows-x64"
PROD_NAME = "Fox Stars Lab"
VERIFY_NAME = "Fox Stars Lab WIN-01"


def identity(env, config):
    required = dict(GITHUB_ACTIONS="true", RUNNER_ENVIRONMENT="github-hosted", RUNNER_ARCH="X64",
                    RUNNER_OS="Windows", GITHUB_REPOSITORY=target.REPO)
    if any(env.get(key) != expected for key, expected in required.items()):
        raise ValueError("只允许本仓库托管的 Windows x64 Runner")
    version = config["version"]
    if (config["identifier"] != PROD_ID or config["productName"] != PROD_NAME
            or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version)):
        raise ValueError("请检查正式版身份、产品名和版本")
    ref, event = env["GITHUB_REF"], env["GITHUB_EVENT_NAME"]
    candidate = ref == RELEASE_REF
    if event not in ("push", "workflow_dispatch") or not (
            (candidate and version == RELEASE_VERSION) or ref == VERIFY_REF
            or (ref == "refs/heads/main" and event == "workflow_dispatch")):
        raise ValueError("不允许在此来源或版本生成安装包")
    stem = "Fox-Stars-Lab" if candidate else "Fox-Stars-Lab-VERIFY"
    return dict(identifier=PROD_ID if candidate else VERIFY_ID,
                product=PROD_NAME if candidate else VERIFY_NAME,
                mode="candidate" if candidate else "verify", version=version,
                asset=f"{stem}_{version}_x64-setup.exe")


def runner_identity():
    if sys.platform != "win32":
        raise ValueError("仅允许在 Windows 上执行")
    config = ROOT / "apps/desktop/src-tauri/tauri.conf.json"
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    target.workflow(os.environ, head)
    result = identity(os.environ, json.loads(config.read_text(encoding="utf-8")))
    if result["mode"] == "candidate":
        target.candidate(ROOT, os.environ["GITHUB_REF"].removeprefix("refs/heads/"))
    return result


if __name__ == "__main__":
    print(json.dumps(runner_identity()))
