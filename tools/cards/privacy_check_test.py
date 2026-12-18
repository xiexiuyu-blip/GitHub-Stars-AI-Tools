"""核验真实暂存区和提交差异。泄露反例全部由合成文本构造。"""
import contextlib
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import privacy_check as scan


TOOL = Path(scan.__file__).resolve()
HOME_PATH_PREFIX = "/" + "Users/"


class RulesTests(unittest.TestCase):
    def test_detects_new_paths_emails_credentials_and_host_identifiers(self):
        windows = "D:" + r"\\Users\\synthetic-reviewee\\Desktop"
        personal = "made-up.member+private" + "@" + "audit-mail.invalidated.net"
        key = "gh" + "p_" + "9k" * 18
        sample_value = "C3GeneratedOnly"
        inputs = (
            ("user-home-path", HOME_PATH_PREFIX + "synthetic-reviewee/project"),
            ("user-home-path", "file:///" + "home/synthetic-reviewee/work"),
            ("user-home-path", windows),
            ("non-example-email", personal),
            ("credential-literal", key),
            ("credential-literal", f'CLIENT_SECRET="{sample_value}"'),
            ("credential-literal", "-----BEGIN " + "PRIVATE KEY-----"),
            ("credential-literal", "https://synthetic:" + sample_value + "@audit-mail.invalidated.net"),
            ("local-network-identifier", "100." + "100.41.158"),
            ("local-network-identifier", "Example" + "M7MAX"),
        )
        for want, line in inputs:
            with self.subTest(rule=want):
                self.assertIn(want, list(scan.rules("settings.yml", line)))

    def test_keeps_example_paths_sentinels_variable_references_and_attribution(self):
        author = "public-author" + "@" + "project.example.org"
        examples = (
            HOME_PATH_PREFIX + "fixture-user/Library/Application Support/Example",
            "/" + "home/runner/work/Example",
            "$HOME/.cache",
            "user=demo@example.com",
            "co-author=1000+tester@users.noreply.github.com",
            'TOKEN="fixture-inbox-token"',
            "token: ${{ secrets.EXAMPLE_API_TOKEN }}",
            'Authorization: "Bearer $ACCESS_TOKEN"',
            "https://sample:fake@example.invalid/fixture",
            # URL 中的单段用户名不属于邮箱，另有规则判断凭据特征。
            "https://u" + "@" + "github.com/demo/lantern",
            "https://user" + "@" + "fixture-notice.example.org/manifest",
            f"Copyright 2026 Example Author <{author}>",
            f"// SPDX-FileCopyrightText: Example Person <{author}>",
        )
        for line in examples:
            self.assertEqual(list(scan.rules("fixtures.yml", line)), [])
        self.assertEqual(list(scan.rules("LICENSE", author)), [])
        self.assertIn("user-home-path", list(scan.rules("LICENSE", HOME_PATH_PREFIX + "synthetic-reviewee/work")))

    def test_diagnostics_redact_file_names_and_do_not_echo_content(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            scan.report("non-example-email", "docs/placeholder" + "@" + "outside-domain.net.log", 9)
        self.assertEqual(out.getvalue(), "non-example-email docs/<email>:9\n")


class GitInputTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.repo = Path(scratch.name)
        self.env = {"PATH": os.environ["PATH"], "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull}
        self.git("init", "-q")
        self.git("config", "user.name", "Synthetic Test")
        self.git("config", "user.email", "developer@example.com")
        self.git("config", "commit.gpgsign", "false")
        self.git("config", "core.autocrlf", "false")
        self.git("commit", "--allow-empty", "-qm", "fixture base")

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.repo, env=self.env, text=True).strip()

    def check(self, *args):
        return subprocess.run([sys.executable, "-B", str(TOOL), *args], cwd=self.repo,
                              env=self.env, capture_output=True, text=True)

    def test_checks_the_index_and_commit_even_after_edits_in_the_worktree(self):
        p = self.repo / "配置有空格.toml"
        p.write_text("# synthetic\npath='safe'\n")
        self.git("add", p.name)
        self.git("commit", "-qm", "clean fixture")
        base = self.git("rev-parse", "HEAD")
        p.write_text("# synthetic\npath='safe'\nlocal='" + HOME_PATH_PREFIX + "simulated-member/dir'\n")
        self.git("add", p.name)
        p.write_text("# synthetic\npath='safe'\n")
        before = self.check("--staged")
        self.assertEqual(before.returncode, 1)
        self.assertEqual(before.stdout, f"user-home-path {p.name}:3\n")
        self.assertEqual(before.stderr, "")
        self.git("commit", "-qm", "synthetic negative case")
        self.assertEqual(self.check("--base", base).stdout, before.stdout)
        self.assertEqual(self.check("--staged").returncode, 0)
        self.assertEqual(self.check("--base", "missing").returncode, 2)

    def test_deleted_content_is_ignored_and_image_review_is_nonblocking(self):
        proof = self.repo / "fixture.yml"
        proof.write_text("address=temporary" + "@" + "demo-mail.net\n")
        self.git("add", proof.name)
        self.git("commit", "-qm", "synthetic baseline")
        proof.unlink()
        self.git("add", "-u")
        img = self.repo / "example.jpg"
        img.write_bytes(b"\xff\xd8\xff\xd9")
        self.git("add", img.name)
        after = self.check("--staged")
        self.assertEqual(after.returncode, 0)
        self.assertEqual(after.stdout, "review-image example.jpg:0\n")
