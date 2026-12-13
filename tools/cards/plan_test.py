"""在既有 script-test 中检查任务、专项用例和浏览器验收的对应关系。"""
from pathlib import Path
import re
import unittest

from verify import EXPECTED, ROOT, UPGRADE

TASK = r"[A-Z][A-Z0-9]*-[0-9]{2,}"


class PlanTests(unittest.TestCase):
    @staticmethod
    def rows(path, pattern):
        return re.findall(r"^\| (" + pattern + r") \|", (ROOT / path).read_text(encoding="utf-8"), re.M)

    def test_each_planned_change_has_an_acceptance_row(self):
        tasks = self.rows("docs/ROADMAP.md", TASK)
        matrix = self.rows("docs/TEST_PLAN.md", TASK)
        self.assertTrue(tasks)
        self.assertEqual(len(tasks), len(set(tasks)), "路线图任务 ID 重复")
        self.assertCountEqual(tasks, [item for item in matrix if not item.startswith("UI-")])

    def test_special_cases_belong_to_tasks(self):
        tasks = self.rows("docs/ROADMAP.md", TASK)
        cases = self.rows("docs/quality/cases.md", TASK + r"\.\d+")
        self.assertTrue(cases)
        self.assertEqual(len(cases), len(set(cases)), "专项用例 ID 重复")
        for case in cases:
            self.assertIn(case.split(".")[0], tasks)

    def test_ui_acceptance_matches_runner(self):
        self.assertCountEqual(self.rows("docs/TEST_PLAN.md", r"UI-\d+"), EXPECTED[UPGRADE])
