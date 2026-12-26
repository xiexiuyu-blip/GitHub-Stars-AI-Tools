#requires -Version 7.0
. (Join-Path $PSScriptRoot 'common.ps1')
if ($identity.mode -ne 'candidate') { throw 'DATA-01.6 只允许正式候选分支交接。' }
$exe = Get-Win01BoundTest
Set-Win01TestRuntime '互导 合成资料'

# 如果只重跑了 Windows，输入仍应绑定本次 run 中实际执行 mac_export 的 attempt。
$head = & git rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or $head -cne $env:GITHUB_SHA -or
    $env:FSL_MAC_EXPORT_RUN -notmatch "^$($env:GITHUB_RUN_ID)-[1-9][0-9]*$") {
    throw 'DATA-01.6 来源提交或运行编号不符。'
}
$env:FSL_DATA016_COMMIT = $head
$env:FSL_DATA016_RUN = $env:FSL_MAC_EXPORT_RUN
$env:FSL_DATA016_DIR = Join-Path $Evidence 'data-016'
if ($env:FSL_MAC_SOURCE -eq 'local-macos-arm64') {
    # 本机导出时 dispatch 尚无 GitHub run id。保留原有运行号检查，并核对传输回执和本机轮次。
    $origin = & python -I -B (Join-Path $PSScriptRoot 'mac_packet.py') bind
    if ($LASTEXITCODE -ne 0 -or $origin -notmatch '^[1-9][0-9]{18}-1$') {
        throw '本机导出与本次运行的 046 交接记录不符。'
    }
    $env:FSL_DATA016_RUN = $origin
}
$env:FSL_DATA016_STAGE = 'win-relay'
$case = 'storage::tests::win01_upgrade::exchange::data_016'
$output = & $exe --exact $case --test-threads=1 --color never
$rc = $LASTEXITCODE
$output | Tee-Object -FilePath (Join-Path $Evidence 'data-016-relay.log') | Out-Host
if ($rc -ne 0 -or $output -notcontains "test $case ... ok" -or
    !(($output -join "`n") -match '(?m)^test result: ok\. 1 passed; 0 failed;') -or
    !(Test-Path -LiteralPath (Join-Path $env:FSL_DATA016_DIR 'windows-x64/receipt.json') -PathType Leaf)) {
    throw 'DATA-01.6 未实际完成 Mac 备份恢复及 Windows 回传。'
}
