"""REL-01 只读核对本地候选和恢复基线。通过仅表示离线资料相符。"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

import verify

ROOT = verify.ROOT
APP = ROOT / "apps/desktop"
TAURI = APP / "src-tauri"
REGISTRY = TAURI / "src/db/migrations.rs"
EVIDENCE = ROOT / "target/verification"


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def git(*args):
    return subprocess.check_output(["git", "--no-optional-locks", *args], cwd=ROOT,
                                   text=True, stderr=subprocess.DEVNULL).strip()


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def versions():
    # 兼容没有 tomllib 的 Python 3.10，只认本项目的直接版本声明。
    values = {read(path)["version"] for path in
              (ROOT / "package.json", APP / "package.json", TAURI / "tauri.conf.json")}
    for name, header in (("Cargo.toml", "[package]"), ("Cargo.lock", "[[package]]")):
        sections = (TAURI / name).read_text().split(header)[1:]
        packages = [s.split("\n[", 1)[0] for s in sections if '\nname = "gsat-desktop"\n' in s]
        require(len(packages) == 1, "缺少唯一桌面包")
        found = re.findall(r'^version\s*=\s*"([^"]+)"\s*$', packages[0], re.M)
        require(len(found) == 1, "桌面包版本不明确")
        values.add(found[0])
    return values


def check_version(candidate):
    require(versions() == {candidate}, "候选版本与仓库声明不一致")


def migration(source):
    rows = re.findall(r'\bversion: "(\d{3})",\s+name: "(\w+)",', source)
    require(rows and [v for v, _ in rows] == [f"{i+1:03}" for i in range(len(rows))],
            "迁移登记不连续")
    return rows[-1]


def migration_record(sql):
    # 只核对末尾完整的迁移登记语句，兼容现有两种逗号间距。
    record = re.search(
        r"(?m)^[ \t]*INSERT\s+INTO\s+schema_migrations\s*\(\s*version\s*,\s*name\s*\)"
        r"\s*VALUES\s*\(\s*'(\d{3})'\s*,\s*'(\w+)'\s*\)\s*;\s*\Z", sql)
    return record.groups() if record else None


def check_updates(endpoints, source):
    switches = re.findall(r"^export const IN_APP_UPDATES_ENABLED: boolean = (\w+);", source, re.M)
    require(endpoints == [] and switches == ["false"], "更新源或应用更新开关不符合本轮计划")


def validate_report(report, commit, stamp):
    require(report["profile"] == "all" and report["dirty"] is False and
            report["status"] == "PASS" and report["commit"] == commit, "全量报告与干净候选不匹配")
    steps = report["steps"]
    names = [name for name, _ in verify.commands("all")] + [verify.UPGRADE]
    require([s["name"] for s in steps] == names, "报告缺步骤或顺序错误")
    for step in steps:
        name = step["name"]
        require(step["status"] == "PASS" and (name == verify.UPGRADE or step["exitCode"] == 0),
                "存在未通过步骤")
        if name in verify.EXPECTED:
            cases = step["cases"]
            require(set(cases) == verify.EXPECTED[name] and all(x is True for x in cases.values()),
                    "浏览器证据不全")
    require(steps[0]["artifact"] == stamp, "当前页面与受测构建不同")


def isolated(path):
    path = path.absolute()
    require(path.is_relative_to(EVIDENCE) and ".." not in path.parts and
            path.resolve(strict=True) == path and path.is_file(), "仅接受验证目录中的隔离文件")
    return path


def package_stamp(path, expected):
    require(path.name.lower().endswith((".dmg", ".pkg", ".app.tar.gz", ".zip", ".msi",
                                       ".exe", ".deb", ".rpm", ".appimage")), "未知包格式")
    result = verify.file_stamp(path)
    require(result["bytes"] and result["sha256"] == expected, "安装包为空或摘要不匹配")
    return dict(name=path.name, **result)


def inspect(args):
    require(args.commit == git("rev-parse", "HEAD") and not git("status", "--porcelain"),
            "候选提交不一致或有未提交改动")
    check_version(args.version)
    check_updates(read(TAURI / "tauri.conf.json")["plugins"]["updater"]["endpoints"],
                  (APP / "src/lib/api.ts").read_text())
    registry = REGISTRY.read_text()
    number, name = migration(registry)
    sql = sorted((ROOT / "packages/storage/migrations/fox").glob("[0-9][0-9][0-9]_*.sql"))
    require(sql and number == args.schema and sql[-1].name.startswith(number + "_") and
            sql[-1].name in registry and migration_record(sql[-1].read_text()) == (number, name),
            "迁移号、登记名称与 SQL 不相符")
    recovery = args.recovery_commit
    require(re.fullmatch("[0-9a-f]{40}", recovery) and recovery != args.commit, "须指定旧版完整提交")
    git("merge-base", "--is-ancestor", recovery, args.commit)
    old_number, old_name = migration(git("show", f"{recovery}:{REGISTRY.relative_to(ROOT).as_posix()}"))
    require(old_number < number, "本轮恢复基线须早于候选迁移")
    old_version = json.loads(git("show", f"{recovery}:apps/desktop/src-tauri/tauri.conf.json"))["version"]
    stamp = verify.web_artifact(APP / "dist")
    report = read(isolated(args.summary))
    validate_report(report, args.commit, stamp)
    require(len(report["host"]) == 3 and all(report["host"]), "缺少受测平台")
    require(bool(args.package) == bool(args.package_sha256), "安装包与预期摘要须同时指定")
    package = package_stamp(isolated(args.package), args.package_sha256) if args.package else None
    return dict(offline="PASS", releaseReady=False, version=args.version, commit=args.commit,
                schema=number, migration=name, web=stamp, package=package, updaterEnabled=False,
                host=report["host"],
                recovery=dict(commit=recovery, version=old_version, schema=old_number,
                              migration=old_name, pairedBackupVerified=False),
                pending=["目标平台安装与签名", "真机双启动", "升级前配套快照与回退", "新增资料与账本核对"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("version", "commit", "schema", "recovery-commit"):
        parser.add_argument("--" + field, required=True)
    parser.add_argument("--summary", type=Path, required=True)
    parser.add_argument("--package", type=Path)
    parser.add_argument("--package-sha256")
    try:
        result = inspect(parser.parse_args())
    except (ValueError, OSError, KeyError, TypeError, IndexError, subprocess.CalledProcessError) as exc:
        reason = str(exc) if type(exc) is ValueError else "本地资料缺失、格式错误或恢复提交不在本分支历史"
        result = dict(offline="FAIL", releaseReady=False, reason=reason)
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return int(result["offline"] != "PASS")


if __name__ == "__main__":
    sys.exit(main())
