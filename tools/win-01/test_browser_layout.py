"""验证 Edge 布局测试使用的程序、启动参数和验收边界。无需启动浏览器。"""
from pathlib import Path
import subprocess
import unittest

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


class BrowserLayoutTests(unittest.TestCase):
    def test_windows_uses_exact_native_stdio_test_instead_of_a_shell(self):
        subprocess.run(["node", "--input-type=module", "-e", r"""
import assert from 'node:assert/strict';
import { browserCommand } from './tools/dev-ui/local-rework.mjs';
const root = String.raw`D:\托管 测试\win01-cargo`;
const file = root + String.raw`\x86_64-pc-windows-msvc\release\deps\gsat_desktop_lib-ab09.exe`;
const env = { CARGO_TARGET_DIR: root, FSL_WIN01_BROWSER_EXE: file };
assert.deepEqual(browserCommand('win32', env), [file, [
    '--exact', 'local_captures::tests::browser::local_browser_session',
    '--nocapture', '--test-threads=8', '--color', 'never'
]]);
for (const bad of ['', 'tools/cards/run.sh', 'D:gsat_desktop_lib-ab09.exe',
    file.replace('win01-cargo', 'other'), file.replace('release','debug'),
    file.replace('gsat_desktop_lib-ab09', 'gsat_desktop'), file + '.cmd']) {
    assert.throws(() => browserCommand('win32', {...env, FSL_WIN01_BROWSER_EXE: bad}));
}
for (const os of ['linux','darwin']) {
    assert.deepEqual(browserCommand(os,env), ['tools/cards/run.sh',['rust-test','local_browser_session']]);
}
"""], cwd=ROOT, check=True)

    def test_edge_can_run_after_unrelated_assertions_fail_and_cannot_skip_cases(self):
        workflow = (ROOT / ".github/workflows/win-01.yml").read_text("utf-8")
        step = workflow.split("- name: Validate Windows browser layout", 1)[1].split("- name:", 1)[0]
        self.assertLess(workflow.index("./tools/win-01/rust-tests.ps1"), workflow.index(step))
        for token in ("!cancelled()", "msedge", "browser-layout.ps1"):
            self.assertIn(token, step)
        script = (HERE / "browser-layout.ps1").read_text("utf-8")
        common = (HERE / "common.ps1").read_text("utf-8")
        for token in ("release-test.json", "Confirm-Win01TestPath", "Get-Sha", "IsPathFullyQualified",
                      "runtime/win-x64", "$ExpectedCargo, $Target, 'release', 'deps'"):
            self.assertIn(token, common)
        for token in ("common.ps1", "Get-Win01BoundTest", "Set-Win01TestRuntime",
                      "FSL_WIN01_BROWSER_EXE", "acceptance.mjs --windows-layout",
                      "results.json", "55", "fixtureOnly"):
            self.assertIn(token, script)
        native = (HERE / "rust-tests.ps1").read_text("utf-8")
        self.assertLess(native.index("release-test.json"), native.index("& cargo test --manifest-path"))

    def test_distinct_diagnostics_still_block_candidate_upload(self):
        workflow = (ROOT / ".github/workflows/win-01.yml").read_text("utf-8")
        delivery = workflow.index("- name: Retain isolated candidate")
        for name in ("data-016.ps1", "browser-layout.ps1", "system-proxy.ps1"):
            script = f"./tools/win-01/{name}"
            self.assertLess(workflow.index(script), delivery)
            step = workflow.split(script, 1)[0].rsplit("- name:", 1)[1]
            self.assertIn("!cancelled()", step)
            self.assertNotIn("steps.native_tests.outcome", step)
            self.assertIn("Get-Win01BoundTest", (HERE / name).read_text("utf-8"))
        self.assertNotIn("continue-on-error", workflow)
        relay = (HERE / "data-016.ps1").read_text("utf-8")
        for token in ("GITHUB_SHA", "GITHUB_RUN_ID", "win-relay", "data_016", "--exact",
                      "windows-x64/receipt.json", "1 passed; 0 failed;"):
            self.assertIn(token, relay)
