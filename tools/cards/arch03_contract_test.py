"""ARCH-03.1 的装配契约回归，比较当前分支和它的 Git 基线。"""
import re
import subprocess
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
LIB = ROOT / "apps/desktop/src-tauri/src/lib.rs"
ACL = ROOT / "apps/desktop/src-tauri/permissions/gsat-commands.toml"
MANIFEST = ROOT / "apps/desktop/src-tauri/gen/schemas/acl-manifests.json"


def read_baseline(path):
    return subprocess.check_output(
        ["git", "show", f"HEAD:{path.relative_to(ROOT).as_posix()}"],
        cwd=ROOT,
        text=True,
    )


def handler_names(source):
    block = re.search(r"generate_handler!\[(.*?)\]", source, re.S)
    if block is None:
        raise AssertionError("缺少 Tauri 命令注册")
    return [item.strip() for item in block.group(1).split(",") if item.strip()]


def acl_names(source):
    return re.findall(r'^s*"([^"]+)"', source, re.M)


class Arch03AssemblyTests(unittest.TestCase):
    def test_lib_is_small_and_registered_commands_keep_order(self):
        baseline = read_baseline(LIB)
        self.assertLessEqual(len(LIB.read_text().splitlines()), 800)
        self.assertEqual(handler_names(LIB.read_text()), handler_names(baseline))

    def test_acl_and_generated_manifest_are_unchanged(self):
        self.assertEqual(acl_names(ACL.read_text()), acl_names(read_baseline(ACL)))
        before = subprocess.check_output(
            ["git", "show", f"HEAD:{MANIFEST.relative_to(ROOT).as_posix()}"],
            cwd=ROOT,
        )
        self.assertEqual(MANIFEST.read_bytes(), before)

    def test_event_contract_names_are_unchanged(self):
        pattern = r'consts+([A-Z][A-Z0-9_]*EVENT):s*&strs*=s*"([^"]+)"'
        before = dict(re.findall(pattern, read_baseline(LIB)))
        after = dict(re.findall(pattern, LIB.read_text()))
        self.assertEqual(before, after)


if __name__ == "__main__":
    unittest.main()
