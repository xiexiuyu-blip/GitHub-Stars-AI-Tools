# 一次性托管账号、.verify 命名空间和随机条目标识由 Rust 探针再次校验。
function New-CredentialProbe {
    $env:TAURI_CONFIG = Get-Content -LiteralPath (Join-Path $Kit "verify-$Version.json") -Raw
    $env:PATH = "$(Join-Path $Tauri 'runtime');$(Join-Path $Tauri 'runtime/win-x64');$env:PATH"
    & cargo test --manifest-path (Join-Path $Tauri 'Cargo.toml') --locked --target $Target --release --lib --no-run | Out-Host
    if ($LASTEXITCODE -ne 0) { throw '凭据验证程序未构建。' }
    $exe = @(Get-ChildItem -LiteralPath (Join-Path $ExpectedCargo "$Target/release/deps") -File -Filter 'gsat_desktop_lib-*.exe')
    if ($exe.Count -ne 1) { throw '无法唯一识别凭据验证程序。' }
    return $exe[0].FullName
}

function Test-CredentialPhase([string]$Executable, [string]$Nonce, [string]$Phase) {
    $case = 'auth::credential_tests::windows::win01_credential_native_reopen_replace_delete'
    try {
        $env:FSL_WIN01_CREDENTIAL_NONCE = $Nonce
        $env:FSL_WIN01_CREDENTIAL_PHASE = $Phase
        $out = & $Executable --exact $case --color never
        if ($LASTEXITCODE -ne 0 -or !(($out -join "`n") -match 'test result: ok\. 1 passed; 0 failed;')) {
            throw "隔离凭据阶段失败：$Phase。"
        }
        Write-Event "credential-$Phase" 'passed'
    } finally {
        $env:FSL_WIN01_CREDENTIAL_NONCE = $null
        $env:FSL_WIN01_CREDENTIAL_PHASE = $null
    }
}
