"""编排已有校验，保留真实退出码和本轮浏览器证据。仅运行固定命令。"""
from __future__ import annotations

import argparse
import hashlib
from datetime import datetime, timezone
import json
import os
import platform
from pathlib import Path
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
RUN = "tools/cards/run.sh"
UI = "ui-test"
UPGRADE = "ui-upgrade"
UPGRADE_IDS = {f"UI-{i:02}" for i in range(1, 6)}
INBOX_NAV_IDS = {"160", "161"}
EXPECTED = {UI: {f"{i:02}" for i in range(1, 160)} | INBOX_NAV_IDS | UPGRADE_IDS, UPGRADE: UPGRADE_IDS}
NODE_SUITES = {
    "updater": "apps/desktop/scripts/normalize-updater-manifest.test.mjs",
    "mcp": "tools/mcp/fox-stars-lab-mcp-server.test.mjs",
}


def commands(profile):
    yield "web-build", [RUN, "web-build"]
    if profile in ("baseline", "all"):
        for name in ("web-test", "rust-fmt", "rust-check", "rust-test", "script-test"):
            yield name, [RUN, name]
        for name, script in NODE_SUITES.items():
            yield name, ["node", "--test", script]
        yield UI, [RUN, UI]
    if profile == "upgrade":
        yield UPGRADE, [RUN, UI, "--upgrade"]


def browser_report(name, folder):
    """拒绝零项、部分执行、重复 ID、混用两套报告或只看进程退出码的假通过。"""
    data = json.loads((folder / "results.json").read_text(encoding="utf-8"))
    if data["fixtureOnly"] is not True or not isinstance(data["results"], list):
        raise ValueError("不是隔离浏览器报告")
    cases = {}
    for row in data["results"]:
        key = row["name"]
        if name == UI and isinstance(key, str) and not key.startswith("UI-"):
            key = key.split("-", 1)[0]
        if not isinstance(key, str) or key in cases or type(row["passed"]) is not bool:
            raise ValueError("用例 ID 重复或结果无效")
        if row["passed"] and (row.get("pageErrors") or row.get("error")):
            raise ValueError("通过的用例仍有报错")
        cases[key] = row["passed"]
    if cases.keys() != EXPECTED[name]:
        raise ValueError("用例 ID 与预期集合不一致")
    return data, cases


def browser_evidence(name, folder):
    return browser_report(name, folder)[1]


def extract_upgrade(folder, daily):
    """只从同轮有效日常报告中提取原始五项，日志和截图留在日常目录。"""
    source = f"{UI}/results.json"
    step = {"name": UPGRADE, "derivedFrom": source, "status": "BLOCKED"}
    if daily["status"] == "BLOCKED":
        return dict(step, reason="本轮缺少完整日常报告")
    try:
        data, cases = browser_report(UI, folder / UI)
        if cases != daily["cases"]:
            raise ValueError("日常结果不一致")
        rows = [row for row in data["results"] if row["name"] in UPGRADE_IDS]
        out = folder / UPGRADE
        out.mkdir()
        report = dict(data, results=rows, derivedFrom=source)
        (out / "results.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        step["cases"] = browser_evidence(UPGRADE, out)
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        return dict(step, reason="本轮升级证据缺失或无效")
    return dict(step, status="PASS" if all(step["cases"].values()) else "FAIL")


def file_stamp(path):
    digest = hashlib.sha256()
    size = 0
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
            size += len(chunk)
    return {"bytes": size, "sha256": digest.hexdigest()}


def web_artifact(folder):
    """以相对文件名、长度和内容摘要绑定本轮构建，拒绝混入外部文件。"""
    if folder.is_symlink() or not (folder / "index.html").is_file():
        raise ValueError("缺少独立页面")
    manifest = {}
    for item in sorted(folder.rglob("*")):
        if item.is_symlink() or not (item.is_dir() or item.is_file()):
            raise ValueError("构建中存在链接或特殊文件")
        if item.is_file():
            manifest[item.relative_to(folder).as_posix()] = file_stamp(item)
    if not manifest["index.html"]["bytes"]:
        raise ValueError("入口为空")
    data = json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode()
    return {"files": len(manifest), "bytes": sum(f["bytes"] for f in manifest.values()),
            "sha256": hashlib.sha256(data).hexdigest()}


def run_step(name, argv, folder, built):
    result = {"name": name, "command": argv, "status": "BLOCKED"}
    env = os.environ.copy()
    if name in EXPECTED:
        if not built:
            return dict(result, reason="本轮前端构建失败，禁止使用旧页面")
        env["FSL_ACCEPTANCE_OUT"] = str(folder / name)
        env.pop("FSL_BUILD_DIR", None)
    start = time.monotonic()
    result["log"] = f"{name}.log"
    with (folder / result["log"]).open("w", encoding="utf-8") as log:
        try:
            code = subprocess.run(argv, cwd=ROOT, env=env, stdout=log,
                                  stderr=subprocess.STDOUT).returncode
        except OSError as e:
            log.write(str(e))
            return dict(result, reason="无法启动命令")
    result.update(exitCode=code, seconds=round(time.monotonic() - start, 2))
    if name == "web-build" and code == 0:
        try:
            result["artifact"] = web_artifact(ROOT / "apps/desktop/dist")
        except (ValueError, OSError):
            return dict(result, reason="本轮页面产物不完整或无法核对")
    if name in EXPECTED:
        try:
            result["cases"] = browser_evidence(name, folder / name)
        except (OSError, ValueError, KeyError, TypeError, AttributeError):
            return dict(result, reason="浏览器未执行完或证据无效，检查日志和 Playwright 配置")
        if not all(result["cases"].values()):
            return dict(result, status="FAIL")
    return dict(result, status="PASS" if code == 0 else "FAIL")


def verify(profile, folder):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()

    report = {
        "profile": profile, "commit": git("rev-parse", "HEAD"),
        "host": [platform.system(), platform.release(), platform.machine()],
        "dirty": bool(git("status", "--porcelain")),
        "startedUtc": datetime.now(timezone.utc).isoformat(),
        "status": "INCOMPLETE", "steps": [],
    }
    path = folder / "summary.json"

    def save():
        temp = folder / ".partial"
        temp.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        temp.replace(path)

    print(f"报告 {path}", flush=True)
    save()
    built = False
    for name, argv in commands(profile):
        print(f"运行 {name}", flush=True)
        step = run_step(name, argv, folder, built)
        if name == "web-build":
            built = step["status"] == "PASS"
        report["steps"].append(step)
        save()
        failures = [k for k, ok in step.get("cases", {}).items() if not ok]
        print(step["status"], name, step.get("reason", ""), *failures, flush=True)
    if profile == "all":
        upgrade = extract_upgrade(folder, report["steps"][-1])
        report["steps"].append(upgrade)
        print(upgrade["status"], UPGRADE, "取自本轮", upgrade["derivedFrom"], flush=True)
    states = {step["status"] for step in report["steps"]}
    report["status"] = "FAIL" if "FAIL" in states else "BLOCKED" if "BLOCKED" in states else "PASS"
    save()
    print(report["status"], profile, path, flush=True)
    return {"PASS": 0, "FAIL": 1, "BLOCKED": 2}[report["status"]]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", choices=["all", "baseline", "upgrade"], nargs="?", default="all")
    options = parser.parse_args()
    parent = ROOT / "target" / "verification"
    parent.mkdir(parents=True, exist_ok=True)
    output = Path(tempfile.mkdtemp(dir=parent, prefix=options.profile + "-"))
    raise SystemExit(verify(options.profile, output))
