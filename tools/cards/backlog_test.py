"""需求池与路线图必须能双向追溯，离线验证坏输入。"""
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from backlog import read_pool


ENTRY = """<a id="b001"></a>

## B001　暂存一段文字

本轮计划 · 改进 · P2 · 小 · CAP-02 · 试用反馈

- **场景**　断网时暂存
- **方案**　本机保存
- **前置**　明确资料归属
- **验收**　重开仍可找回，失败可重试
"""
PLAN = "| CAP-02 | [B001](backlog/capture.md#b001) |"


class BacklogTests(unittest.TestCase):
    def read(self, entry=ENTRY, plan=PLAN):
        with TemporaryDirectory() as tmp:
            docs = Path(tmp)
            pool = docs / "backlog"
            pool.mkdir()
            (pool / "README.md").write_text("[收集](capture.md)")
            (pool / "capture.md").write_text(entry)
            (docs / "ROADMAP.md").write_text(plan)
            return read_pool(docs)

    def test_live_pool_and_links(self):
        self.assertTrue(read_pool(Path(__file__).resolve().parents[2] / "docs"))

    def test_feedback_can_wait_for_a_decision(self):
        entry = ENTRY.replace("本轮计划", "待评估").replace("CAP-02", "未排期")
        self.assertEqual(self.read(entry, "")[0].key, "B001")
        self.assertEqual(self.read()[0].task, "CAP-02")

    def test_released_entries_can_fold_out_of_active_roadmap(self):
        released = (
            ENTRY.replace("本轮计划", "已发布")
            + "- **交付**　PR #99，隔离验收通过\n"
            + "- **发布**　v2.2.0 匿名下载核验一致\n"
        )
        self.assertEqual(self.read(released, "| CAP-02 | 已发布 v2.2.0 |")[0].status, "已发布")

    def test_reject_duplicate_or_incomplete_entries(self):
        for broken in (
            ENTRY + "\n" + ENTRY,
            ENTRY.replace("b001", "b111"),
            ENTRY.replace("B001", "B01"),
            ENTRY.replace("本轮计划", "差不多"),
            ENTRY.replace("**验收**", "**参考**"),
            ENTRY.replace("试用反馈", ""),
            ENTRY.replace("CAP-02", "未排期"),
            ENTRY.replace("小 ·", "待定 ·"),
            ENTRY.replace("本轮计划", "已发布"),
        ):
            with self.subTest(entry=broken), self.assertRaises(ValueError):
                self.read(broken)

    def test_reject_wrong_task_or_missing_reverse_link(self):
        for plan in (
            "", PLAN + "\n" + PLAN, PLAN.replace("CAP-02", "UX-02"),
            PLAN + "\n| NEW-02 | 本轮 | 新工作没有需求 |",
            PLAN.replace("capture", "library"), PLAN.replace("b001", "b123"),
            PLAN + "\n| UX-02 | [B012](backlog/other.md#b012) |",
        ):
            with self.subTest(plan=plan), self.assertRaises(ValueError):
                self.read(plan=plan)
