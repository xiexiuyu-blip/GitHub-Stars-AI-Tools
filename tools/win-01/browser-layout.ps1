#requires -Version 7.0
# 与原生专项共享已校验的 release 库测试程序，不经 Bash 或二次编译。
. (Join-Path $PSScriptRoot 'common.ps1')
$env:FSL_WIN01_BROWSER_EXE = Get-Win01BoundTest
Set-Win01TestRuntime '浏览器 合成资料'

& node tools/dev-ui/acceptance.mjs --windows-layout
if ($LASTEXITCODE -ne 0) { throw "Edge 浏览器布局验收失败，退出码 $LASTEXITCODE。" }
$result = Get-Content -LiteralPath (Join-Path $env:FSL_ACCEPTANCE_OUT 'results.json') -Raw -Encoding utf8 | ConvertFrom-Json
$cases = @($result.results)
if (!$result.fixtureOnly -or $cases.Count -ne 55 -or
    @($cases.name | Sort-Object -Unique).Count -ne 55 -or
    @($cases | Where-Object { $_.passed -ne $true }).Count -ne 0) {
    throw 'Edge 必须在隔离夹具下实际执行并通过全部 55 个不同的布局用例。'
}
