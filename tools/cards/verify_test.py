"""验证报告语义和安全失败行为，不在脚本测试里嵌套运行真实套件。"""
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import verify


class VerificationTests(unittest.TestCase):
    def setUp(self):
        output = tempfile.TemporaryDirectory()
        self.addCleanup(output.cleanup)
        self.folder = Path(output.name)

    def test_profiles_do_not_overlap_or_omit_commands(self):
        baseline = list(verify.commands("baseline"))
        upgrade = list(verify.commands("upgrade"))
        self.assertEqual(9, len(baseline))
        self.assertEqual(["web-build", "ui-upgrade"], [k for k, _ in upgrade])
        self.assertEqual([verify.RUN, "ui-test", "--upgrade"], upgrade[-1][1])
        self.assertEqual(baseline + upgrade[1:], list(verify.commands("all")))

    def test_failed_build_blocks_stale_ui_and_still_runs_independent_steps(self):
        with patch("verify.subprocess.check_output", return_value="mock"), \
                patch("verify.subprocess.run") as run, contextlib.redirect_stdout(io.StringIO()):
            run.return_value.returncode = 1
            self.assertEqual(1, verify.verify("all", self.folder))
        self.assertEqual(8, run.call_count)
        data = json.loads((self.folder / "summary.json").read_text())
        self.assertEqual("FAIL", data["status"])
        self.assertEqual(["BLOCKED", "BLOCKED"], [s["status"] for s in data["steps"][-2:]])

    def test_process_success_cannot_override_missing_or_failed_cases(self):
        with patch("verify.subprocess.run") as run:
            run.return_value.returncode = 0
            name = verify.UPGRADE
            step = lambda: verify.run_step(name, ["mock"], self.folder, True)
            self.assertEqual("BLOCKED", step()["status"])
            out = self.folder / name
            out.mkdir()
            rows = [{"name": key, "passed": True} for key in verify.EXPECTED[name]]

            def status(items):
                (out / "results.json").write_text(json.dumps({"fixtureOnly": True, "results": items}))
                return step()["status"]

            self.assertEqual("BLOCKED", status([]))
            self.assertEqual("BLOCKED", status(rows[:-1]))
            self.assertEqual("BLOCKED", status(rows + rows[:1]))
            self.assertEqual("PASS", status(rows))
            run.return_value.returncode = 1
            self.assertEqual("FAIL", status(rows))
            run.return_value.returncode = 0
            rows[0]["passed"] = False
            self.assertEqual("FAIL", status(rows))

    def test_daily_sync_and_flow_keep_the_full_upgrade_ids(self):
        daily = [{"name": f"{i:02}-journey", "passed": True} for i in range(1, 93)]

        def check(rows):
            (self.folder / "results.json").write_text(json.dumps({"fixtureOnly": True, "results": rows}))
            return verify.browser_evidence(verify.UI, self.folder)

        with self.assertRaises(ValueError):
            check(daily)
        daily.append({"name": "UI-01", "passed": False})
        with self.assertRaises(ValueError):
            check(daily[:33] + daily[-1:])
        with self.assertRaises(ValueError):
            check(daily)
        daily.append({"name": "UI-02", "passed": True})
        with self.assertRaises(ValueError):
            check(daily)
        daily.append({"name": "UI-05", "passed": True})
        with self.assertRaises(ValueError):
            check(daily[:-2] + daily[-1:])
        with self.assertRaises(ValueError):
            check(daily + daily[-1:])
        with self.assertRaises(ValueError):
            check(daily)
        daily.append({"name": "UI-03", "passed": True})
        self.assertFalse(check(daily)["UI-01"])
        self.assertIn("UI-01", verify.EXPECTED[verify.UPGRADE])
        with self.assertRaises(ValueError):
            check(daily + [{"name": "UI-03", "passed": True}])

    def test_missing_browser_is_not_a_successful_upgrade(self):
        with patch("verify.subprocess.check_output", return_value="mock"), \
                patch("verify.subprocess.run") as run, contextlib.redirect_stdout(io.StringIO()):
            run.return_value.returncode = 0
            self.assertEqual(2, verify.verify("upgrade", self.folder))
        data = json.loads((self.folder / "summary.json").read_text())
        self.assertEqual("BLOCKED", data["status"])
