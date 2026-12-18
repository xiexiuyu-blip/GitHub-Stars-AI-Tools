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
        # 这些用例替换了构建子进程，同步隔离真实 dist。
        artifact = patch("verify.web_artifact", return_value={"sha256": "mock"})
        artifact.start()
        self.addCleanup(artifact.stop)

    def test_profiles_do_not_overlap_or_omit_commands(self):
        baseline = list(verify.commands("baseline"))
        upgrade = list(verify.commands("upgrade"))
        self.assertEqual(9, len(baseline))
        self.assertEqual(["web-build", "ui-upgrade"], [k for k, _ in upgrade])
        self.assertEqual([verify.RUN, "ui-test", "--upgrade"], upgrade[-1][1])
        self.assertEqual(baseline, list(verify.commands("all")))
        self.assertEqual(1, sum(key == verify.UI for key, _ in verify.commands("all")))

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

    def test_daily_keeps_all_five_upgrade_ids(self):
        daily = [{"name": f"{i:02}-journey", "passed": True} for i in range(1, 160)]

        daily.extend({"name": key + "-inbox", "passed": True} for key in ("160", "161"))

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
        with self.assertRaises(ValueError):
            check(daily)
        daily.append({"name": "UI-04", "passed": True})
        self.assertFalse(check(daily)["UI-01"])
        for key in ("01", "99", "100", "113", "120", "127", "128", "129", "130", "131", "132", "133", "134", "135", "136", "137", "138", "139", "140", "141", "142", *[str(i) for i in range(143, 160)], "160", "161", *verify.UPGRADE_IDS):
            with self.subTest(key=key), self.assertRaises(ValueError):
                check([r for r in daily if r["name"] != key and not r["name"].startswith(key + "-")])
        for malformed in ({"passed": 1}, {"pageErrors": ["异常"]}, {"error": "异常"}):
            with self.subTest(malformed=malformed), self.assertRaises(ValueError):
                check(daily[:-1] + [dict(daily[-1], **malformed)])
        with self.assertRaises(ValueError):
            check(daily + [{"name": "100-other", "passed": True}])
        self.assertIn("UI-01", verify.EXPECTED[verify.UPGRADE])
        with self.assertRaises(ValueError):
            check(daily + [{"name": "UI-03", "passed": True}])

    def test_all_extracts_original_results_including_errors_and_evidence(self):
        for failed in (None, "UI-04", "100"):
            out = self.folder / str(failed)
            (out / verify.UI).mkdir(parents=True)
            rows = [{"name": key, "passed": key != failed, "evidence": {"id": key}}
                    for key in sorted(verify.EXPECTED[verify.UI])]
            for row in rows:
                if not row["passed"]:
                    row.update(error="断言失败", pageErrors=["异常"])
            report = {"fixtureOnly": True, "results": rows, "build": "dist"}
            (out / verify.UI / "results.json").write_text(json.dumps(report))
            with patch("verify.subprocess.check_output", return_value="mock"), \
                    patch("verify.subprocess.run") as run, contextlib.redirect_stdout(io.StringIO()):
                run.return_value.returncode = 0
                self.assertEqual(int(failed is not None), verify.verify("all", out))
                self.assertEqual(9, run.call_count)
            derived = json.loads((out / verify.UPGRADE / "results.json").read_text())
            self.assertEqual("ui-test/results.json", derived["derivedFrom"])
            self.assertEqual([r for r in rows if r["name"].startswith("UI-")], derived["results"])
            step = json.loads((out / "summary.json").read_text())["steps"][-1]
            self.assertNotIn("exitCode", step)
            self.assertEqual("FAIL" if failed == "UI-04" else "PASS", step["status"])

    def test_partial_daily_blocks_extraction_even_when_upgrade_ids_exist(self):
        out = self.folder / verify.UI
        out.mkdir()
        rows = [{"name": key, "passed": True} for key in verify.UPGRADE_IDS]
        (out / "results.json").write_text(json.dumps({"fixtureOnly": True, "results": rows}))
        with patch("verify.subprocess.check_output", return_value="mock"), \
                patch("verify.subprocess.run") as run, contextlib.redirect_stdout(io.StringIO()):
            run.return_value.returncode = 0
            self.assertEqual(2, verify.verify("all", self.folder))
        steps = json.loads((self.folder / "summary.json").read_text())["steps"]
        self.assertEqual(["BLOCKED", "BLOCKED"], [s["status"] for s in steps[-2:]])
        self.assertFalse((self.folder / verify.UPGRADE).exists())

    def test_missing_browser_is_not_a_successful_upgrade(self):
        with patch("verify.subprocess.check_output", return_value="mock"), \
                patch("verify.subprocess.run") as run, contextlib.redirect_stdout(io.StringIO()):
            run.return_value.returncode = 0
            self.assertEqual(2, verify.verify("upgrade", self.folder))
        data = json.loads((self.folder / "summary.json").read_text())
        self.assertEqual("BLOCKED", data["status"])
