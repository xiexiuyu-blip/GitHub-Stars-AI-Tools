"""只用临时构建、内存报告与仓内源文件，禁止执行发布步骤。"""
import copy
import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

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

    def test_migration_record_matches_actual_sql_and_rejects_unrelated_text(self):
        folder = rel.ROOT / "packages/storage/migrations/fox"
        latest = sorted(folder.glob("[0-9][0-9][0-9]_*.sql"))[-1]
        self.assertEqual(rel.migration(rel.REGISTRY.read_text()), rel.migration_record(latest.read_text()))
        statement = "INSERT INTO schema_migrations(version, name) VALUES ('043', 'local_project_identity');"
        expected = ("043", "local_project_identity")
        self.assertEqual(rel.migration_record(statement), expected)
        self.assertEqual(rel.migration_record(statement.replace(", ", ",")), expected)
        for invalid in (statement.replace("043", "042"), statement.replace("identity", "other"),
                        statement.replace("schema_migrations", "other"), "-- " + statement,
                        "/*\n" + statement + "\n*/", statement.replace("version, name", "name, version")):
            self.assertNotEqual(rel.migration_record(invalid), expected)

    def test_version_migration_and_update_switches(self):
        candidate = rel.read(rel.ROOT / "package.json")["version"]
        self.assertTrue(candidate)
        rel.check_version(candidate)
        self.assertEqual(rel.migration(rel.REGISTRY.read_text()), ("045", "reading_translation_cache"))
        rel.check_updates([], "export const IN_APP_UPDATES_ENABLED: boolean = false;")
        for urls, source in [(["enabled"], "export const IN_APP_UPDATES_ENABLED: boolean = false;"),
                             ([], "export const IN_APP_UPDATES_ENABLED: boolean = true;"), ([], "")]:
            with self.assertRaises(ValueError):
                rel.check_updates(urls, source)

    def test_upgrade_all_five_versions_and_reject_each_mismatch(self):
        # 只写临时目录，使用真实声明格式，包含 Cargo.lock 中的其他依赖版本。
        app = self.root / "apps/desktop"
        tauri = app / "src-tauri"
        tauri.mkdir(parents=True)
        files = (self.root / "package.json", app / "package.json", tauri / "tauri.conf.json",
                 tauri / "Cargo.toml", tauri / "Cargo.lock")
        current = rel.read(rel.ROOT / "package.json")["version"]
        candidate = f"{int(current.split('.')[0]) + 1}.0.0-fox.1"
        for path in files:
            source = (rel.ROOT / path.relative_to(self.root)).read_text(encoding="utf-8")
            self.assertIn(current, source)
            path.write_text(source.replace(current, candidate), encoding="utf-8")

        with patch.multiple(rel, ROOT=self.root, APP=app, TAURI=tauri):
            rel.check_version(candidate)
            with self.assertRaisesRegex(ValueError, "候选版本"):
                rel.check_version(current)
            for path in files:
                with self.subTest(declaration=path.relative_to(self.root)):
                    upgraded = path.read_text(encoding="utf-8")
                    path.write_text(upgraded.replace(candidate, current), encoding="utf-8")
                    try:
                        with self.assertRaisesRegex(ValueError, "候选版本"):
                            rel.check_version(candidate)
                    finally:
                        path.write_text(upgraded, encoding="utf-8")
