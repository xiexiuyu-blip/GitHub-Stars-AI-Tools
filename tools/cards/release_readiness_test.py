"""只用临时构建、内存报告与仓内源文件，禁止执行发布步骤。"""
import copy
import hashlib
import json
import subprocess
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
        package = self.root / "Fox-Stars-Lab_2.3.1_aarch64.dmg"
        package.write_bytes(b"fixture")
        digest = hashlib.sha256(b"fixture").hexdigest()
        self.assertEqual(rel.package_stamp(package, digest)["bytes"], 7)
        for name in ["sample.dmg", "Fox-Stars-Lab_2.3.0_aarch64.dmg",
                     "Fox-Stars-Lab-VERIFY_2.3.1_x64-setup.exe",
                     "Fox-Stars-Lab_2.3.1_x64-setup.exe-copy.exe"]:
            unexpected = self.root / name
            unexpected.write_bytes(package.read_bytes())
            with self.subTest(name=name), self.assertRaises(ValueError):
                rel.package_stamp(unexpected, digest)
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
        self.assertEqual(rel.migration(rel.REGISTRY.read_text()), ("046", "discover_saved_channels"))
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

    def test_same_migration_requires_ancestry_matching_release_and_unchanged_blobs(self):
        previous, candidate = rel.release_target.PREVIOUS_COMMIT, "b" * 40
        folder = rel.ROOT / "packages/storage/migrations/fox"
        files = [f"100644 blob {'c'*40}\t{p.relative_to(rel.ROOT).as_posix()}"
                 for p in sorted(folder.glob("*.sql"))]
        registry = rel.REGISTRY.read_text(encoding="utf8")
        schema = rel.REGISTRY.relative_to(rel.ROOT).as_posix()
        original = "\n".join(files)

        def validate(old=previous, new=candidate, version="2.3.0", target="2.3.1",
                     tree=original, source=registry, ancestor=True):
            def git(*args):
                if args == ("merge-base", "--is-ancestor", old, new):
                    if not ancestor:
                        raise subprocess.CalledProcessError(1, "git merge-base")
                    return ""
                for sha, package, entries, code in [(old, version, original, registry), (new, target, tree, source)]:
                    if args == ("show", f"{sha}:apps/desktop/src-tauri/tauri.conf.json"):
                        return json.dumps(dict(version=package))
                    if args == ("show", f"{sha}:{schema}"):
                        return code
                    if args == ("ls-tree", "-r", sha, "--", "packages/storage/migrations/fox"):
                        return entries
                raise AssertionError(args)

            with patch.object(rel, "git", side_effect=git):
                return rel.validate_pair(old, new)

        result = validate()
        self.assertTrue(result["sameSchema"])
        self.assertEqual((result["before"], result["after"], result["migrationBlobs"]), ("046", "046", 46))
        with self.assertRaises(subprocess.CalledProcessError):
            validate(ancestor=False)
        for wrong in (dict(old=candidate), dict(old="a"*40), dict(new="b"*39),
                      dict(version="2.3.1"), dict(version="2.3.2"), dict(version="2.2.2"),
                      dict(target="2.3.1-extra"), dict(version="2.03.0"),
                      dict(tree=original.replace("c"*40, "d"*40, 1)),
                      dict(tree=original.replace("046_discover_saved_channels", "046_renamed")),
                      dict(tree="\n".join(files[:-1])),
                      dict(source=registry.replace('name: "initial_schema"', 'name: "changed"'))):
            with self.subTest(changed=tuple(wrong)), self.assertRaises(ValueError):
                validate(**wrong)

    def test_candidate_requires_the_official_repository_version_and_branch(self):
        branch = rel.release_target.BRANCH
        rel.release_target.candidate(rel.ROOT, branch)
        for bad in ("main", "release/v2.3.0-dual-platform", branch+"-fork"):
            with self.subTest(branch=bad), self.assertRaises(ValueError):
                rel.release_target.candidate(rel.ROOT, bad)
        config = self.root / "apps/desktop/src-tauri/tauri.conf.json"
        config.parent.mkdir(parents=True)
        config.write_text((rel.TAURI / config.name).read_text(encoding="utf8"), encoding="utf8")
        manifest = rel.read(rel.ROOT / "package.json")
        for change in (dict(version="2.3.0"), dict(repository=dict(url="https://example.invalid/fork.git"))):
            (self.root / "package.json").write_text(json.dumps({**manifest, **change}), encoding="utf8")
            with self.subTest(field=tuple(change)), self.assertRaises(ValueError):
                rel.release_target.candidate(self.root, branch)

    def test_formal_readiness_needs_the_full_046_release_even_for_a_valid_045_ancestor(self):
        from argparse import Namespace
        import upgrade_rehearsal as rehearsal

        current = "b" * 40
        heads = {("rev-parse", "HEAD"): current, ("status", "--porcelain"): "",
                 ("branch", "--show-current"): rel.release_target.BRANCH}
        valid = dict(sourceVersion="2.3.0", targetVersion="2.3.1", before="046", after="046",
                     sourceMigration="discover_saved_channels", migrationBlobs=46, sameSchema=True)
        historical = dict(valid, sourceVersion="2.2.2", before="045", migrationBlobs=45,
                          sameSchema=False, sourceMigration="reading_translation_cache")
        old = rel.release_target.PREVIOUS_COMMIT
        for sha, pair in ((rehearsal.OLD["045"], historical), ("a"*40, valid),
                          (old, dict(valid, sameSchema=False)), (old, dict(valid, migrationBlobs=45))):
            args = Namespace(commit=current, version="2.3.1", schema="046", recovery_commit=sha)
            with self.subTest(previous=sha, pair=pair), patch.object(rel, "git", side_effect=lambda *args: heads[args]), \
                    patch.object(rel, "validate_pair", return_value=pair), \
                    patch.object(verify, "web_artifact", side_effect=AssertionError("未核准的基线进入报告核验")), \
                    self.assertRaisesRegex(ValueError, "已发版"):
                rel.inspect(args)
