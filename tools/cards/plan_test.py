"""在既有 script-test 中检查任务、专项用例和浏览器验收的对应关系。"""
from pathlib import Path
import re
import unittest
from urllib.parse import unquote, urlsplit

from verify import EXPECTED, ROOT, UPGRADE

TASK = r"[A-Z][A-Z0-9]*-[0-9]{2,}"


def guide_lines(path: Path):
    """跳过围栏代码，保留行号以便直接定位坏链接。"""
    fence = None
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        start = line.lstrip()[:3]
        if start in ("```", "~~~"):
            if fence is None:
                fence = start
            elif start == fence:
                fence = None
        elif fence is None:
            yield number, line


def section_ids(path: Path):
    """指南使用显式锚点和普通中文、英文标题。"""
    for _, line in guide_lines(path):
        yield from re.findall(r'<a id="([^"]+)">', line)
        if title := re.match(r"^#{1,6} +(.+)$", line):
            yield re.sub(r"[^\w -]", "", title[1].strip().lower()).replace(" ", "-")


class PlanTests(unittest.TestCase):
    @staticmethod
    def rows(path, pattern):
        return re.findall(r"^\| (" + pattern + r") \|", (ROOT / path).read_text(encoding="utf-8"), re.M)

    def test_project_guides_link_to_local_files_and_sections(self):
        # 只核对现行指南里的相对链接。跳过代码示例，不访问网络。
        docs = ROOT / "docs"
        guides = [
            ROOT / name
            for name in ("README.md", "AGENTS.md", "CLAUDE.md", "CONTRIBUTING.md", "SECURITY.md")
        ]
        guides.extend(docs.glob("*.md"))
        guides.extend(docs.glob("release/*.md"))
        guides.extend(docs.glob("backlog/*.md"))
        guides.extend(docs.glob("specs/**/*.md"))
        guides.append(docs / "quality/cases.md")
        guides.extend([docs / "plans/next-cycle.md", ROOT / "tools/dev-ui/README.md"])
        sections = {}
        for guide in guides:
            for number, line in guide_lines(guide):
                for ref in re.findall(r"\]\(([^\s)]+)\)", re.sub(r"`[^`]*`", "", line)):
                    link = urlsplit(ref)
                    if link.scheme or link.netloc:
                        continue
                    where = f"{guide.relative_to(ROOT)}:{number} → {ref}"
                    path = guide.parent / unquote(link.path) if link.path else guide
                    path = path.resolve()
                    self.assertTrue(path.is_relative_to(ROOT) and path.exists(), where)
                    if path.suffix == ".md" and link.fragment:
                        if path not in sections:
                            sections[path] = set(section_ids(path))
                        self.assertIn(unquote(link.fragment), sections[path], where)

    def test_mac_download_matches_install_guide(self):
        home = (ROOT / "README.md").read_text(encoding="utf-8")
        guide = (ROOT / "docs/release/mac-trial-checklist.md").read_text(encoding="utf-8")
        version = re.search(r"\[.*?Mac.*?(v[0-9]+\.[0-9]+\.[0-9]+).*?\]\(", guide)
        self.assertIsNotNone(version, "安装指南缺少 Mac 正式版入口")
        tag = version[1]
        repo = "https://github.com/xiexiuyu-blip/GitHub-Stars-AI-Tools/releases"
        asset = f"Fox-Stars-Lab_{tag[1:]}_aarch64.dmg"
        self.assertIn(f"]({repo}/tag/{tag})", guide)
        self.assertIn(f"]({repo}/download/{tag}/{asset})", home)
        self.assertRegex(home, rf"\[[^\]]*Mac[^\]]*{re.escape(tag)}[^\]]*\]\(")
        self.assertIn(asset, guide)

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
