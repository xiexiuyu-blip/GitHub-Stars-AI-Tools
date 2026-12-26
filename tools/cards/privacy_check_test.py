"""核验真实暂存区和提交差异。泄露反例全部由合成文本构造。"""
import base64
import contextlib
import io
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
import unittest

import privacy_check as scan


TOOL = Path(scan.__file__).resolve()
HOME_PATH_PREFIX = "/" + "Users/"
SYNTHETIC_VALUE = "0123456789abcdef" * 4
SYNTHETIC_MAIL = "review-case" + "@" + "outside-domain.net"
HEADER = "Authorization: Bearer "
SHORT_BASIC = base64.b64encode(b"u:p").decode("ascii")
SYNTHETIC_BASIC = base64.b64encode(b"fixture-person:synthetic-test-only").decode("ascii")
TOKEN_VALUE = "13579bdf" * 5
BASIC_HEADER = "Authorization" + ": Basic "
TOKEN_HEADER = "Authorization" + ": token "
AUTH_SAMPLE = BASIC_HEADER + SYNTHETIC_BASIC + "\n" + TOKEN_HEADER + TOKEN_VALUE + "\n"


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

    def test_display_unit_is_not_a_credential_key(self):
        label = "n ? n + ' token' : '未开启'"
        self.assertEqual(list(scan.rules("summary.mjs", label)), [])
        for key in ("token", "'token'", '"token"', "api_token"):
            with self.subTest(key=key):
                line = label + ", {" + key + ": '" + TOKEN_VALUE + "'}"
                self.assertEqual(list(scan.assigned_literals(line)), [TOKEN_VALUE])
                self.assertIn("credential-literal", list(scan.rules("summary.mjs", line)))

    def test_format_call_and_short_synthetic_api_keys_still_scan_neighbouring_values(self):
        unit = "on ? format(n) + ' token' : '未开启'"
        self.assertEqual(list(scan.rules("panel.mjs", unit)), [])
        key = "api" + "Key: "
        for path in ("view.test.ts", "src/tests/loopback.rs"):
            for value in ("k", "fixture"):
                assignment = key + repr(value)
                self.assertEqual(list(scan.rules(path, assignment)), [])
                self.assertIn("credential-literal", list(scan.rules("server.ts", assignment)))
                for bad in (key + repr(TOKEN_VALUE), "password" + ": 'k'", HEADER + TOKEN_VALUE,
                            key + repr(value + "suffix")):
                    self.assertIn("credential-literal", list(scan.rules(path, unit + ", " + assignment + ", " + bad)))

    def test_diagnostics_redact_file_names_and_do_not_echo_content(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            scan.report("non-example-email", "docs/placeholder" + "@" + "outside-domain.net.log", 9)
        self.assertEqual(out.getvalue(), "non-example-email docs/<email>:9\n")

    def test_keeps_auth_references_placeholders_and_normal_hashes(self):
        for line in (
            HEADER + "$ACCESS_TOKEN",
            HEADER + "${{ secrets.API_TOKEN }}",
            HEADER + "${ACCESS_TOKEN}",
            HEADER + "<access-token>",
            HEADER + "YOUR_ACCESS_TOKEN",
            HEADER + "fixture-inbox",
            HEADER + "SYNTHETIC_ONLY",
            BASIC_HEADER + "$SERVICE_CREDENTIALS",
            BASIC_HEADER + "YOUR_ACCESS_TOKEN",
            TOKEN_HEADER + "${ACCESS_TOKEN}",
            TOKEN_HEADER + "fixture-inbox",
            'curl --header "' + BASIC_HEADER + '${{ secrets.EXAMPLE_API_TOKEN }}" "$SERVICE"',
            "curl -H '" + TOKEN_HEADER + "<access-token>' " + '"$SERVICE"',
            'curl -H "' + BASIC_HEADER.rstrip() + '" "$SERVICE"',
            'curl -H "' + TOKEN_HEADER.rstrip() + '" "$SERVICE"',
            '"Authorization": "Basic"',
            "'authorization': 'token'",
            "sha256=" + SYNTHETIC_VALUE,
            "let token = settings.saved_token;",
            "const token = settings.saved.value;",
        ):
            self.assertEqual(list(scan.rules("integration.md", line)), [])
        self.assertEqual(list(scan.rules("config.yml", "TOKEN" + "=" + "segment.second.third")),
                         ["credential-literal"])
        self.assertEqual(list(scan.rules("config.yml", 'TOKEN' + '="Basic ' + SYNTHETIC_BASIC + '"')),
                         ["credential-literal"])


class GitInputTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.repo = Path(scratch.name)
        self.env = {"PATH": os.environ["PATH"], "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull}
        self.git("init", "-q", "-b", "main")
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

    def commit_file(self, name, text, message="synthetic fixture"):
        (self.repo / name).write_text(text, encoding="utf-8")
        self.git("add", "--", name)
        self.git("commit", "-qm", message)
        return self.git("rev-parse", "HEAD")

    def install_ci_fixture(self):
        workflow = (TOOL.parents[2] / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        steps = workflow.split("      - name: Check privacy of added content\n", 1)[1]
        self.ci_step = textwrap.dedent(steps.split("        run: |\n", 1)[1].split("\n      - name:", 1)[0])
        target = self.repo / "tools/cards/privacy_check.py"
        target.parent.mkdir(parents=True)
        target.write_bytes(TOOL.read_bytes())
        self.git("add", "--", str(target.relative_to(self.repo)))
        self.git("commit", "-qm", "synthetic CI harness")
        return self.git("rev-parse", "HEAD")

    def ci(self, base="", before="", event=""):
        return subprocess.run(["bash", "-eu", "-c", self.ci_step], cwd=self.repo,
                              env=dict(self.env, PR_BASE=base, PUSH_BEFORE=before, CHECK_EVENT=event),
                              capture_output=True, text=True)

    def assert_check(self, result, code, stdout):
        values = (SYNTHETIC_VALUE, SYNTHETIC_MAIL, SYNTHETIC_BASIC, TOKEN_VALUE, SHORT_BASIC)
        for value in values:
            self.assertNotIn(value, result.stdout + result.stderr)
        self.assertEqual(result.returncode, code)
        self.assertEqual(result.stdout, stdout)
        self.assertEqual(result.stderr, "")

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

    def test_authorization_headers_and_curl_are_detected_in_index_and_range(self):
        base = self.git("rev-parse", "HEAD")
        name = "api-notes.md"
        p = self.repo / name
        headers = (
            HEADER + SYNTHETIC_VALUE,
            "curl --header '" + HEADER + SYNTHETIC_VALUE + "' " + '"$SERVICE"',
            'curl -H "authorization: bearer ' + SYNTHETIC_VALUE + '" "$SERVICE"',
            BASIC_HEADER + SYNTHETIC_BASIC,
            BASIC_HEADER + SHORT_BASIC,
            '"Authorization": "bAsIc ' + SYNTHETIC_BASIC + '"',
            "curl --header '" + BASIC_HEADER + SYNTHETIC_BASIC + "' " + '"$SERVICE"',
            TOKEN_HEADER + TOKEN_VALUE,
            "curl -H 'AUTHORIZATION: ToKeN " + TOKEN_VALUE + "' " + '"$SERVICE"',
            "'authorization': 'token " + TOKEN_VALUE + "'",
            'curl -H "X-API-Key' + ': ' + SYNTHETIC_VALUE + '" "$SERVICE"',
        )
        for index, line in enumerate(headers):
            with self.subTest(case=index):
                p.write_text("example\n" + line + "\n", encoding="utf-8")
                self.git("add", "--", name)
                p.write_text("unstaged example\n", encoding="utf-8")
                self.assert_check(self.check("--staged"), 1, "credential-literal api-notes.md:2\n")
        self.commit_file(name, "example\n" + "\n".join(headers) + "\n")
        expected = "".join(f"credential-literal api-notes.md:{line}\n" for line in range(2, len(headers) + 2))
        self.assert_check(self.check("--base", base), 1, expected)
        self.assert_check(self.check("--base", "main~1", "--merge-base"), 1, expected)

    def test_placeholder_authorization_headers_pass_in_git(self):
        base = self.git("rev-parse", "HEAD")
        name = "public-examples.md"
        (self.repo / name).write_text(
            'curl -H "' + BASIC_HEADER + '$USER_AND_PASSWORD" "$SERVICE"\n'
            'curl -H "' + TOKEN_HEADER + '${{ secrets.EXAMPLE_API_TOKEN }}" "$SERVICE"\n'
            '"Authorization": "Basic"\n'
            "const token = settings.saved_token;\n",
            encoding="utf-8",
        )
        self.git("add", name)
        self.assert_check(self.check("--staged"), 0, "")
        self.git("commit", "-qm", "safe synthetic headers")
        self.assert_check(self.check("--base", base), 0, "")

    def test_middle_commit_is_detected_before_push_and_by_all_ci_events(self):
        base = self.install_ci_fixture()
        self.git("update-ref", "refs/remotes/origin/main", base)
        self.commit_file("config.txt", HEADER + SYNTHETIC_VALUE + "\ncontact=" + SYNTHETIC_MAIL + "\n" + AUTH_SAMPLE)
        self.commit_file("config.txt", "clean in final tree\n")
        expected = ("credential-literal config.txt:1\nnon-example-email config.txt:2\n"
                    "credential-literal config.txt:3\ncredential-literal config.txt:4\n")
        self.assert_check(self.check("--base", base), 1, expected)
        self.assert_check(self.ci(base=base, event="pull_request"), 1, expected)
        self.assert_check(self.ci(before=base, event="push"), 1, expected)
        self.assert_check(self.ci(before="0" * 40, event="push"), 1, expected)
        self.assert_check(self.ci(before="1" * 40, event="push"), 2, "git-scan-failed .:0\n")
        self.assert_check(self.ci(event="pull_request"), 2, "git-scan-failed .:0\n")

    def test_normal_commits_can_remove_old_content_and_new_branch_uses_fork_point(self):
        self.install_ci_fixture()
        old_main = self.commit_file("legacy.txt", "contact=" + SYNTHETIC_MAIL + "\n")
        self.git("branch", "topic")
        current_main = self.commit_file("legacy.txt", "upstream already cleaned\n")
        self.git("update-ref", "refs/remotes/origin/main", current_main)
        self.git("switch", "-q", "topic")
        self.commit_file("public.txt", "first change\n")
        self.commit_file("public.txt", "second change\n")
        self.assert_check(self.ci(before="0" * 40, event="push"), 0, "")
        # 以现有远端头为基线时，最终差异也应抓到旧行重现。
        self.assert_check(self.check("--base", current_main), 1, "non-example-email legacy.txt:1\n")
        self.commit_file("legacy.txt", "topic cleaned\n")
        self.assert_check(self.check("--base", old_main), 0, "")

    def test_merge_only_content_is_detected_even_when_a_later_commit_removes_it(self):
        base = self.install_ci_fixture()
        self.commit_file("config.txt", "initial value\n")
        self.git("branch", "other")
        self.git("switch", "-q", "-c", "topic")
        self.commit_file("config.txt", "topic value\n")
        self.git("switch", "-q", "other")
        self.commit_file("config.txt", "upstream value\n")
        self.git("switch", "-q", "topic")
        with self.assertRaises(subprocess.CalledProcessError):
            self.git("merge", "--no-ff", "--no-edit", "other")
        self.commit_file("config.txt", "resolved value\n" + HEADER + SYNTHETIC_VALUE + "\n" + AUTH_SAMPLE)
        self.assertEqual(len(self.git("rev-list", "--parents", "-n", "1", "HEAD").split()), 3)
        self.commit_file("config.txt", "clean after the merge\n")
        expected = "".join(f"credential-literal config.txt:{line}\n" for line in range(2, 5))
        self.assert_check(self.check("--base", base), 1, expected)
        self.assert_check(self.ci(base=base, event="pull_request"), 1, expected)

    def test_merge_does_not_report_existing_content_inherited_from_upstream(self):
        base = self.install_ci_fixture()
        self.git("switch", "-q", "-c", "topic")
        self.commit_file("safe.txt", "topic value\n")
        self.git("switch", "-q", "main")
        upstream = self.commit_file("legacy.txt", "contact=" + SYNTHETIC_MAIL + "\n")
        self.git("switch", "-q", "topic")
        self.git("merge", "--no-ff", "--no-edit", "main")
        self.assert_check(self.ci(base=upstream, event="pull_request"), 0, "")
        self.assert_check(self.ci(before=base, event="push"), 1, "non-example-email legacy.txt:1\n")
