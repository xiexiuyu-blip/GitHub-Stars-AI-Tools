"""只用临时构建、内存报告与仓内源文件，禁止执行发布步骤。"""
import copy
import hashlib
from pathlib import Path
import tempfile
import unittest

import release_readiness as rel
import verify


class ReadinessTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.index = self.root / "index.html"
        self.index.write_text("fixture")
        self.js = self.root / "app.js"
        self.js.write_bytes(b"app")

    def test_changed_missing_and_linked_artifacts(self):
        stamp = verify.web_artifact(self.root)
        self.assertEqual(2, stamp["files"])
        self.js.write_bytes(b"APP")
        self.assertNotEqual(stamp, verify.web_artifact(self.root))
        self.index.unlink()
        with self.assertRaises(ValueError):
            verify.web_artifact(self.root)
        self.index.symlink_to(self.js)
        with self.assertRaises(ValueError):
            verify.web_artifact(self.root)

    def test_only_complete_clean_matching_all(self):
        stamp = verify.web_artifact(self.root)
        steps = [dict(name=n, status="PASS", exitCode=0) for n, _ in verify.commands("all")]
        steps[0]["artifact"] = stamp
        steps.append(dict(name=verify.UPGRADE, status="PASS"))
        for step in steps[-2:]:
            step["cases"] = dict.fromkeys(verify.EXPECTED[step["name"]], True)
        good = dict(profile="all", status="PASS", commit="a"*40, dirty=False, steps=steps)
        rel.validate_report(good, good["commit"], stamp)
        for change in (dict(dirty=True), dict(commit="b"*40), dict(profile="upgrade"),
                       dict(status="FAIL"), dict(steps=steps[:-1])):
            with self.assertRaises(ValueError):
                rel.validate_report({**good, **change}, good["commit"], stamp)
        for index, key, value in [(0, "artifact", {}), (4, "exitCode", 1), (-1, "cases", {})]:
            bad = copy.deepcopy(good)
            bad["steps"][index][key] = value
            with self.assertRaises(ValueError):
                rel.validate_report(bad, good["commit"], stamp)

    def test_package_requires_matching_digest(self):
        package = self.root / "sample.dmg"
        package.write_bytes(b"fixture")
        digest = hashlib.sha256(b"fixture").hexdigest()
        self.assertEqual(rel.package_stamp(package, digest)["bytes"], 7)
        for invalid in (None, "0"*64):
            with self.assertRaises(ValueError):
                rel.package_stamp(package, invalid)
        with self.assertRaises(ValueError):
            rel.package_stamp(self.js, digest)

    def test_version_migration_and_update_switches(self):
        self.assertEqual(rel.versions(), {"2.1.1-fox.1"})
        self.assertEqual(rel.migration(rel.REGISTRY.read_text()), ("041", "capture_reconcile_v2"))
        rel.check_updates([], "export const IN_APP_UPDATES_ENABLED: boolean = false;")
        for urls, source in [(["enabled"], "export const IN_APP_UPDATES_ENABLED: boolean = false;"),
                             ([], "export const IN_APP_UPDATES_ENABLED: boolean = true;"), ([], "")]:
            with self.assertRaises(ValueError):
                rel.check_updates(urls, source)
