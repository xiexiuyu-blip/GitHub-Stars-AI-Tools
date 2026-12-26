"""验证 Edge 布局测试使用的程序、启动参数和验收边界。无需启动浏览器。"""
from pathlib import Path
import os
import re
import subprocess
import tempfile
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
const args = [
    '--exact', 'local_captures::tests::browser::local_browser_session',
    '--nocapture', '--test-threads=8', '--color', 'never'
];
assert.deepEqual(browserCommand('win32', env), [file, args]);
const id = '493abe9dabd84985';
const compiled = root + String.raw`\x86_64-pc-windows-msvc\release\build\gsat-desktop/${id}\out\gsat_desktop_lib-${id}.exe`;
for (const variant of [compiled, compiled.replaceAll('\\','/'), compiled.replace('/','\\')]) {
    assert.deepEqual(browserCommand('win32', {...env,FSL_WIN01_BROWSER_EXE:variant}),
        [compiled.replaceAll('/','\\'),args]);
}
for (const bad of [null, [compiled], {}, compiled.replace(id, 'ffffffffffffffff'),
    compiled.replaceAll(id,'ab09'), compiled.replace('gsat-desktop/', 'other/'),
    compiled.replace('/'+id, '/wrong/../'+id), compiled.replace('out','debug'),
    compiled.replace('msvc','gnu'), compiled + ':stream', '\\\\?\\'+file, '', 'tools/cards/run.sh', 'D:gsat_desktop_lib-ab09.exe',
    file.replace('win01-cargo', 'other'), file.replace('release','debug'),
    file.replace('gsat_desktop_lib-ab09', 'gsat_desktop'), file + '.cmd']) {
    assert.throws(() => browserCommand('win32', {...env, FSL_WIN01_BROWSER_EXE: bad}));
}
for (const os of ['linux','darwin']) {
    assert.deepEqual(browserCommand(os,env), ['tools/cards/run.sh',['rust-test','local_browser_session']]);
}
"""], cwd=ROOT, check=True)

    def test_native_layout_rules_match_cargo_paths_on_every_host(self):
        common = (HERE / "common.ps1").read_text("utf-8")
        rules = re.findall(r"\$(?:deps|build)Rule = '([^']+)'", common)
        self.assertEqual(2, len(rules))
        # PowerShell 使用 .NET 的严格字符串结尾，Python 3.12 对应的写法为大写 Z。
        patterns = [re.compile(rule.replace(r"\z", r"\Z")) for rule in rules]
        root = "x86_64-pc-windows-msvc/release/"
        leaf = "gsat_desktop_lib-493abe9dabd84985.exe"
        actual = root + "build/gsat-desktop/493abe9dabd84985/out/" + leaf
        for good in (root + "deps/" + leaf, actual):
            self.assertEqual(1, sum(bool(pattern.fullmatch(good)) for pattern in patterns))
        for bad in (actual.replace("493a", "aaaa", 1), actual.replace("out/", ""),
                    actual.replace("release", "debug"), "../" + actual, actual + ":stream",
                    actual.replace("gsat-desktop", "other"), actual.replace("msvc", "gnu")):
            self.assertFalse(any(pattern.fullmatch(bad) for pattern in patterns))

    @unittest.skipUnless(os.name == "nt", "使用托管 Windows 的真实路径和目录联接")
    def test_native_guard_for_cargo_build_outputs(self):
        # 只执行待测函数，避免引入打包副作用。
        script = (HERE / "common.ps1").read_text("utf-8")
        guard = script[script.index("function Confirm-Win01TestPath"):script.index("function Get-Win01TestExecutable")]
        cases = r"""
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$ExpectedCargo = [IO.Path]::GetFullPath((Join-Path $env:CASE_TMP 'win01-cargo'))
$Target = 'x86_64-pc-windows-msvc'
$releaseRoot = Join-Path (Join-Path $ExpectedCargo $Target) 'release'
$fixtureHash = '493abe9dabd84985'
$fixtureName = 'gsat_desktop_lib-493abe9dabd84985.exe'
function Reject([object]$item) {
    try { $null = Confirm-Win01TestPath $item } catch { return }
    throw '错误接受了非预期测试程序。'
}
foreach ($layout in @('deps', 'build')) {
    $parent = Join-Path $releaseRoot $layout
    if ($layout -eq 'build') {
        foreach ($segment in @('gsat-desktop', $fixtureHash, 'out')) {
            $parent = Join-Path $parent $segment
        }
    }
    $candidate = Join-Path $parent $fixtureName
    $relative = [IO.Path]::GetRelativePath($ExpectedCargo, $candidate).Replace('\', '/')
    $expected = if ($layout -eq 'deps') { 'deps' } else { 'build/gsat-desktop/493abe9dabd84985/out' }
    if ($relative -cne "x86_64-pc-windows-msvc/release/$expected/$fixtureName") {
        throw "隔离夹具 $layout 目录拼接异常。"
    }
    [void][IO.Directory]::CreateDirectory($parent)
    [IO.File]::WriteAllText($candidate, 'fixture')
    try { $seen = Confirm-Win01TestPath ($candidate.Replace('\','/')) }
    catch { throw "正例 $layout 校验失败。$($_.Exception.Message)" }
    if ($seen -cne $candidate) { throw '测试路径未规范化。' }
}
$mixed = $candidate.Replace('gsat-desktop\', 'gsat-desktop/')
if ((Confirm-Win01TestPath $mixed) -cne $candidate) { throw '混合分隔符路径被误拒。' }
Reject (,$candidate)
Reject ([pscustomobject]@{path=$candidate})
$bad = Join-Path $parent 'gsat_desktop_lib-0000000000000000.exe'
[IO.File]::WriteAllText($bad, 'fixture')
Reject $bad
[IO.File]::Delete($candidate)
[void][IO.Directory]::CreateDirectory($candidate)
Reject $candidate
[IO.Directory]::Delete($candidate)
[IO.Directory]::Delete($parent, $true)
$outside = Join-Path $env:CASE_TMP 'elsewhere'
[void][IO.Directory]::CreateDirectory($outside)
[IO.File]::WriteAllText((Join-Path $outside $fixtureName), 'fixture')
[void](New-Item -ItemType Junction -Path $parent -Target $outside)
try { Reject $candidate } finally { [IO.Directory]::Delete($parent) }
"""
        with tempfile.TemporaryDirectory(prefix="合成 路径 ") as tmp:
            probe = Path(tmp) / "check-cargo-path.ps1"
            probe.write_text(guard + cases, encoding="utf-8-sig")
            subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-File", str(probe)],
                           cwd=ROOT, env=dict(os.environ, CASE_TMP=tmp), check=True)

    def test_edge_can_run_after_unrelated_assertions_fail_and_cannot_skip_cases(self):
        workflow = (ROOT / ".github/workflows/win-01.yml").read_text("utf-8")
        step = workflow.split("- name: Validate Windows browser layout", 1)[1].split("- name:", 1)[0]
        self.assertLess(workflow.index("./tools/win-01/rust-tests.ps1"), workflow.index(step))
        for token in ("!cancelled()", "msedge", "browser-layout.ps1"):
            self.assertIn(token, step)
        script = (HERE / "browser-layout.ps1").read_text("utf-8")
        common = (HERE / "common.ps1").read_text("utf-8")
        for token in ("release-test.json", "Confirm-Win01TestPath", "Get-Sha", "IsPathFullyQualified",
                      "runtime/win-x64", "GetRelativePath", "ReparsePoint", "$depsRule", "$buildRule"):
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
