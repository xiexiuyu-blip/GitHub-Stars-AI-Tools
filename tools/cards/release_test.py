"""在临时目录用替身命令验证发布门禁，不读真实额度、不执行真实 Git 或构建。"""
from __future__ import annotations

import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest.mock import call, patch


CARDS_DIR = Path(__file__).resolve().parent
ROOT = CARDS_DIR.parents[1]


def _can_execute_in(directory: Path) -> bool:
    """检测目录所在挂载点是否允许直接执行带 shebang 的脚本（规避 Linux /tmp noexec 挂载）。"""
    try:
        directory.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(
            mode="w", dir=directory, prefix="fsl-exec-probe-", delete=False
        ) as handle:
            probe = Path(handle.name)
            handle.write("#!/bin/sh\nexit 0\n")
        try:
            probe.chmod(0o755)
            env = {k: v for k, v in os.environ.items() if k not in ("BASH_ENV", "ENV")}
            result = subprocess.run([str(probe)], env=env, capture_output=True, timeout=5)
            return result.returncode == 0
        finally:
            probe.unlink(missing_ok=True)
    except OSError:
        return False


def _executable_temp_parent() -> Path | None:
    default_tmp = Path(tempfile.gettempdir())
    if _can_execute_in(default_tmp):
        return None
    checkout_tmp = ROOT / "target" / "test-tmp"
    if _can_execute_in(checkout_tmp):
        return checkout_tmp
    raise RuntimeError("系统临时目录和仓库临时目录都无法执行脚本，发布门禁无法验证")


class ReleaseGateTests(unittest.TestCase):
    def run_gate(
        self,
        script: str,
        fail: str = "",
        budget: str = '{"dailyBudgetTokens":0}',
        quiet: bool = False,
        queue_kind: str = "file",
    ):
        temp_parent = _executable_temp_parent()
        with tempfile.TemporaryDirectory(
            prefix="fsl-release-gate-", dir=temp_parent
        ) as directory:
            base = Path(directory)
            repo, integration, card = [
                base / name for name in ("repo", "wt/_integration", "wt/sample")
            ]
            trace = base / "trace"
            tmp_logs = base / "logs"
            tmp_logs.mkdir(parents=True, exist_ok=True)
            queue = base / "queue.json"
            if queue_kind == "directory":
                queue.mkdir()
            elif queue_kind == "broken-link":
                queue.symlink_to(base / "missing.json")
            elif queue_kind != "missing":
                queue.write_text(budget, encoding="utf-8")

            bin_dir = base / "bin"
            bin_dir.mkdir()
            git = bin_dir / "git"
            git.write_text(
                """#!/usr/bin/env bash
printf 'git %s\n' "$*" >> "$FSL_TEST_TRACE"
if [ "$1" = rev-list ]; then echo 1; fi
exit 0
""",
                encoding="utf-8",
            )
            git.chmod(0o755)

            for folder in (repo, integration, card):
                (folder / "tools/cards").mkdir(parents=True)
                runner = folder / "tools/cards/run.sh"
                runner.write_text(
                    """#!/usr/bin/env bash
printf 'run %s\n' "$*" >> "$FSL_TEST_TRACE"
if [ "$1" = "$FSL_TEST_FAIL" ]; then echo 'deliberate failure' >&2; exit 37; fi
if [ "$1" = rust-test ]; then echo 'test result: ok'; fi
if [ "$FSL_TEST_QUIET" != 1 ]; then
  if [ "$1" = web-build ]; then echo 'built in 1ms'; fi
  if [ "$1" = web-test ]; then echo 'Tests 1 passed'; fi
fi
""",
                    encoding="utf-8",
                )
                runner.chmod(0o755)

            env = os.environ.copy()
            for polluted in ("BASH_ENV", "ENV", "CDPATH", "RESET_DEV_BUDGET", "KEEP_DEV_BUDGET"):
                env.pop(polluted, None)
            env.update(
                PATH=str(bin_dir) + os.pathsep + env["PATH"],
                CDPATH=str(ROOT),
                FSL_REPO_DIR=str(repo),
                FSL_WT_ROOT=str(base / "wt"),
                FSL_INTEGRATION_DIR=str(integration),
                FSL_DEV_QUEUE=str(queue),
                FSL_TMP_DIR=str(tmp_logs),
                FSL_TEST_TRACE=str(trace),
                FSL_TEST_FAIL=fail,
                FSL_TEST_QUIET="1" if quiet else "0",
            )

            args = ["bash", str((CARDS_DIR / script).relative_to(ROOT))]
            if script == "merge-card.sh":
                args += ["sample", "test only"]
            result = subprocess.run(
                args,
                cwd=ROOT,
                env=env,
                capture_output=True,
                text=True,
                errors="backslashreplace",
                timeout=15,
            )
            return result, trace.read_text(encoding="utf-8") if trace.exists() else ""

    def test_failed_build_blocks_release_before_other_checks_or_merge(self):
        result, trace = self.run_gate("release.sh", "web-build")
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn("run web-test", trace)
        self.assertNotIn("git merge", trace)

    def test_each_failed_check_blocks_integration_merge(self):
        for stage in ("rust-fmt", "rust-check", "rust-test", "web-build", "web-test"):
            with self.subTest(stage=stage):
                result, trace = self.run_gate("merge-card.sh", stage)
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn("git merge --no-ff", trace)

    def test_each_release_check_failure_stops_publish(self):
        for stage in ("rust-fmt", "rust-test", "web-test"):
            with self.subTest(stage=stage):
                result, trace = self.run_gate("release.sh", stage)
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn("git merge", trace)

    def test_success_does_not_require_grep_matching_build_or_web_test_output(self):
        for script, merge in (
            ("release.sh", "git merge --ff-only"),
            ("merge-card.sh", "git merge --no-ff"),
        ):
            with self.subTest(script=script):
                result, trace = self.run_gate(script, quiet=True)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn(merge, trace)

    def test_corrupt_or_invalid_budget_is_never_treated_as_zero(self):
        for budget in (
            "{broken",
            "{}",
            "[]",
            '{"dailyBudgetTokens":null}',
            '{"dailyBudgetTokens":-1}',
            '{"dailyBudgetTokens":true}',
            '{"dailyBudgetTokens":"0"}',
        ):
            with self.subTest(budget=budget):
                result, trace = self.run_gate("release.sh", budget=budget)
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn("git merge", trace)
                self.assertIn("无法确认开发版 AI 额度", result.stderr)

    def test_positive_budget_without_existing_explicit_override_blocks_release(self):
        for amount in (10000, 2**100):
            with self.subTest(amount=amount):
                result, trace = self.run_gate(
                    "release.sh", budget=f'{{"dailyBudgetTokens":{amount}}}'
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn("git merge", trace)

    def test_unavailable_queue_is_never_treated_as_zero(self):
        for kind in ("missing", "directory", "broken-link"):
            with self.subTest(kind=kind):
                result, trace = self.run_gate("release.sh", queue_kind=kind)
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn("git merge", trace)
                self.assertIn("无法确认开发版 AI 额度", result.stderr)

    def test_noexec_temp_falls_back_to_checkout(self):
        with patch(f"{__name__}._can_execute_in", side_effect=[False, True]) as probe:
            checkout_tmp = ROOT / "target" / "test-tmp"
            self.assertEqual(_executable_temp_parent(), checkout_tmp)
            self.assertEqual(
                probe.call_args_list,
                [call(Path(tempfile.gettempdir())), call(checkout_tmp)],
            )

    def test_old_card_launcher_does_not_create_an_implicit_sibling(self):
        # 模拟存在的历史分支和任务卡。禁止碰真实工作树，也不启动预热和安装。
        with tempfile.TemporaryDirectory(dir=_executable_temp_parent()) as directory:
            base = Path(directory)
            repo = base / "sample"
            repo.mkdir()
            git = base / "git"
            git.write_text(
                "#!/bin/sh\n"
                "if [ \"$1\" = worktree ]; then touch \"$FSL_REPO_DIR/attempted\"; exit 97; fi\n"
                "exit 0\n",
                encoding="utf-8",
            )
            git.chmod(0o755)
            env = {k: v for k, v in os.environ.items()
                   if not k.startswith("FSL_") and k not in ("BASH_ENV", "ENV", "CDPATH")}
            env.update(FSL_REPO_DIR=str(repo), PATH=str(base) + os.pathsep + env["PATH"])
            result = subprocess.run(
                ["bash", str(CARDS_DIR / "new-card.sh"), "historical-card"],
                cwd=repo, env=env, capture_output=True, text=True, timeout=5,
            )
            self.assertFalse((base / "sample-wt").exists(), "旧入口重建了同级项目目录")
            self.assertFalse((repo / "attempted").exists())
            self.assertEqual(result.returncode, 2)
            self.assertIn("docs/WORKFLOW.md", result.stderr)

            # 显式隔离目录仍能走到替身 Git，且只在指定位置创建日志。
            chosen = base / "explicit"
            explicit = subprocess.run(
                result.args, cwd=repo, env={**env, "FSL_WT_ROOT": str(chosen)},
                capture_output=True, text=True, timeout=5,
            )
            self.assertEqual(explicit.returncode, 97, explicit.stderr)
            self.assertTrue((chosen / "_logs").is_dir())
            self.assertTrue((repo / "attempted").exists())
            self.assertFalse((base / "sample-wt").exists())

    def test_default_paths_match_sibling_worktree_convention(self):
        clean_env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith("FSL_") and k not in ("BASH_ENV", "ENV", "CDPATH")
        }
        result = subprocess.run(
            [
                "bash",
                "-c",
                'source "$1" && printf "%s\n%s\n%s\n" "$FSL_REPO_DIR" "$FSL_WT_ROOT" "$FSL_INTEGRATION_DIR"',
                "_",
                str(CARDS_DIR / "_paths.sh"),
            ],
            capture_output=True,
            text=True,
            check=True,
            env=clean_env,
        )
        repo_dir, wt_root, int_dir = result.stdout.strip().splitlines()
        self.assertEqual(Path(repo_dir).resolve(), ROOT.resolve())
        self.assertEqual(
            Path(wt_root),
            Path(repo_dir).parent / f"{Path(repo_dir).name}-wt",
        )
        self.assertEqual(Path(int_dir), Path(wt_root) / "_integration")

    def test_no_hardcoded_personal_home_paths_remain_in_cards_tooling(self):
        pattern = re.compile(r"/(?:Users|home)/[A-Za-z0-9._-]+")
        offenders = []
        for path in sorted(CARDS_DIR.iterdir()):
            if path.is_dir() or path.suffix == ".pyc":
                continue
            text = path.read_text(encoding="utf-8")
            for lineno, line in enumerate(text.splitlines(), 1):
                if pattern.search(line):
                    offenders.append(f"user-home-path {path.name}:{lineno}")
        self.assertEqual(offenders, [], "发现硬编码个人路径：\n" + "\n".join(offenders))


if __name__ == "__main__":
    unittest.main()
