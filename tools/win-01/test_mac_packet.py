"""只检查传输边界。真实跨端结果仍须通过两次原生恢复。"""
import base64
import lzma
from pathlib import Path
import subprocess
import sys
import unittest

import mac_packet as m

HEAD = "1" * 40


def wire(compressed):
    return m.sha(compressed) + "." + base64.b64encode(compressed).decode()


class DispatchTests(unittest.TestCase):
    def test_explicit_candidate_branch_and_owner_only(self):
        owner = m.REPO.split("/")[0]
        context = dict(GITHUB_REPOSITORY=m.REPO, GITHUB_REF="refs/heads/" + m.BRANCH,
                       GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_SHA=HEAD,
                       GITHUB_WORKFLOW_REF=f"{m.REPO}/.github/workflows/win-01.yml@refs/heads/{m.BRANCH}",
                       GITHUB_ACTOR=owner, GITHUB_TRIGGERING_ACTOR=owner,
                       RUNNER_OS="Linux", RUNNER_ARCH="X64",
                       RUNNER_ENVIRONMENT="github-hosted", GITHUB_ACTIONS="true")
        self.assertEqual(m.BRANCH, "release/v2.3.1-dual-platform")
        m.authorized(context, HEAD, True)
        m.authorized(dict(context, RUNNER_OS="Windows"), HEAD, False)
        for key in context:
            with self.subTest(key=key), self.assertRaises(ValueError):
                m.authorized(dict(context, **{key: "other"}), HEAD, True)
        with self.assertRaises(ValueError):
            m.authorized(context, "2" * 40, True)
        for suffix in ("-copy", "/next", ".1"):
            with self.assertRaises(ValueError):
                m.authorized(dict(context, GITHUB_REF=context["GITHUB_REF"] + suffix,
                                  GITHUB_WORKFLOW_REF=context["GITHUB_WORKFLOW_REF"] + suffix), HEAD, True)
        with self.assertRaises(ValueError):
            m.authorized(dict(context, GITHUB_SHA="bad"), "bad", True)

    def test_upload_never_accepts_an_input_path(self):
        result = subprocess.run([sys.executable, "-I", "-B", m.__file__, "export", "some.sqlite3"],
                                capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, b"")

    def test_rejects_missing_digest_bad_compression_bombs_and_trailing_payload(self):
        blob = lzma.compress(b"{}\n\nSQLite format 3")
        for case in ("", "a" * (m.LIMIT + 1), "00." + base64.b64encode(blob).decode(),
                     m.sha(blob) + ".!", wire(blob), wire(blob + b"trailer"),
                     wire(lzma.compress(bytes(m.SIZE + 1024)))):
            with self.assertRaises(ValueError):
                m.decode(case, HEAD)

    def test_receipt_and_hash_alone_never_authorize_another_file(self):
        run = "1800000000000000000-1"
        marker = f"已提交 · macos-arm64 · {HEAD} · {run}"
        raw = (b"SQLite format 3\0" + marker.encode()
               + b"2026-12-26T00:00:00.000Z" * 72).ljust(m.SIZE, b"\0")
        record = dict(source=m.MAC, commit=HEAD, run=run, schema="046",
                      file="manual-20261226-000000.sqlite3",
                      sha256=m.sha(raw), walMarker=marker, previousSha256=None)
        header = m.pretty(record)
        with self.assertRaises(ValueError):
            m.encode(header, raw, HEAD)
        with self.assertRaises(ValueError):
            m.decode(wire(lzma.compress(header + b"\n\n" + raw)), HEAD)

    def test_normal_and_manual_release_gates_are_separate(self):
        wf = (m.ROOT / ".github/workflows/win-01.yml").read_text("utf8")
        self.assertIn("inputs.mac_packet != '' && 'ubuntu-24.04' || 'macos-15'", wf)
        self.assertNotIn("${{ inputs.mac_packet }}", wf)
        self.assertIn("python3 -I -B tools/win-01/mac_packet.py receive", wf)
        self.assertIn("if: success()", wf)
        script = (Path(__file__).parent / "data-016.ps1").read_text("utf8")
        self.assertLess(script.index("GITHUB_RUN_ID"), script.index("mac_packet.py"))
        self.assertLess(script.index("mac_packet.py"), script.index("win-relay"))
