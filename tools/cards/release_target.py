"""正式候选与跨平台合成回执共用的版本和来源。手动主线构建只能生成验证包。"""
import json
from pathlib import Path
import re


VERSION = "2.3.1"
PREVIOUS = "2.3.0"
PREVIOUS_COMMIT = "f2c966d981ec69a34097a84dfeeb717a5f472661"
REPO = "xiexiuyu-blip/GitHub-Stars-AI-Tools"
BRANCH = f"release/v{VERSION}-dual-platform"
REF = f"refs/heads/{BRANCH}"
ASSETS = {f"Fox-Stars-Lab_{VERSION}_{suffix}" for suffix in ("x64-setup.exe", "aarch64.dmg")}


def candidate(root: Path, branch: str):
    manifest = json.loads((root / "package.json").read_text(encoding="utf8"))
    config = json.loads((root / "apps/desktop/src-tauri/tauri.conf.json").read_text(encoding="utf8"))
    if (branch != BRANCH or config["version"] != VERSION or manifest["version"] != VERSION
            or manifest["repository"]["url"] != f"https://github.com/{REPO}.git"
            or config["identifier"] != "com.foxwork.fox-stars-lab"
            or config["productName"] != "Fox Stars Lab"):
        raise ValueError("仓库、应用身份、分支或版本与正式候选不符")


def workflow(env, commit):
    ref = env.get("GITHUB_REF")
    if (not re.fullmatch("[0-9a-f]{40}", commit) or env.get("GITHUB_SHA") != commit
            or env.get("GITHUB_REPOSITORY") != REPO
            or env.get("GITHUB_WORKFLOW_REF") != f"{REPO}/.github/workflows/win-01.yml@{ref}"):
        raise ValueError("托管工作流、源码提交或来源不符")


def check_versions(old, new, *, same_schema):
    def core(value):
        match = re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-fox\.[1-9][0-9]*)?", value)
        if not match:
            raise ValueError("应用版本格式不正确")
        return tuple(map(int, match.groups()))

    if (new != VERSION or core(old) >= core(new) or (same_schema and old != PREVIOUS)):
        raise ValueError("恢复基线与目标版本不匹配，须严格升版")
