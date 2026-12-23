. (Join-Path $PSScriptRoot 'common.ps1')

$stage = 'rust-win01'
try {
    Write-Event $stage 'started'
    $scratch = Join-Path $Kit 'rust-合成资料'
    [void][IO.Directory]::CreateDirectory($scratch)
    $env:TMP = $scratch
    $env:TEMP = $scratch
    $env:TMPDIR = $scratch
    $env:PATH = "$(Join-Path $Tauri 'runtime');$(Join-Path $Tauri 'runtime/win-x64');$env:PATH"
    $env:TAURI_CONFIG = @{ identifier = $VerifyId; productName = $Product; bundle = @{ createUpdaterArtifacts = $false } } | ConvertTo-Json -Compress
    # 打包失败也能独立诊断原生库测试，不借用正式身份或其它运行的资源。
    if (!(Test-Path -LiteralPath (Join-Path $Root 'apps/desktop/dist/index.html'))) {
        & pnpm --filter @gsat/desktop build
        if ($LASTEXITCODE -ne 0) { throw '无法构建原生测试需要的前端上下文。' }
    }
    & node (Join-Path $Root 'apps/desktop/scripts/prepare-native-runtime.mjs') --bootstrap --target $Target
    if ($LASTEXITCODE -ne 0) { throw '获取测试用 x64 运行库失败。' }
    & python -B (Join-Path $Root 'apps/desktop/scripts/windows_runtime.py') init
    if ($LASTEXITCODE -ne 0) { throw '运行库目录初始化失败。' }
    $log = Join-Path $Work 'rust-win01.log'
    & cargo check --manifest-path (Join-Path $Tauri 'Cargo.toml') --locked --target $Target --release
    if ($LASTEXITCODE -ne 0) { throw 'Windows 原生 cargo check 失败。' }
    & cargo test --manifest-path (Join-Path $Tauri 'Cargo.toml') --locked --target $Target --release --lib -- --test-threads=4 --color never --skip auth::tests::macos_secure_store_initializes_keychain_before_entry_creation 2>&1 |
        Tee-Object -FilePath $log
    if ($LASTEXITCODE -ne 0) { throw "Windows 专项 Rust 测试退出码 $LASTEXITCODE。" }
    $summary = Select-String -Path $log -Pattern '^test result: ok\. ([1-9]\d*) passed; 0 failed;'
    if (!$summary -or @($summary).Count -ne 1) { throw '未观察到非零通过数的 WIN-01 测试结果。' }
    foreach ($case in @('win01_windows_drive_unc_and_extended_paths','win01_039_to_043','win01_040_to_043',
            'win01_041_to_043','win01_043_to_043','twenty_sequential_captures_fetch_and_reopen_without_external_tools')) {
        if (!(Select-String -LiteralPath $log -Pattern "^test .*::${case} \.\.\. ok$")) { throw "未实际执行 $case。" }
    }
    Save-Json @{ scope = 'full Windows library'; passed = [int]$summary.Matches[0].Groups[1].Value } (Join-Path $Evidence 'rust-win01.json')
    $exe = Get-Win01TestExecutable
    Save-Json @{ executable = $exe; sha256 = Get-Sha $exe } (Join-Path $Kit 'release-test.json')
    $cases = @(
        'local_api::tests::control::win01_windows_control_acl_and_locked_replacement',
        'local_api::tests::control::win01_windows_reopening_legacy_control_protects_its_actual_dacl',
        'local_api::tests::control::win01_windows_staging_acl_is_private_before_writing_any_bytes',
        'local_api::tests::readonly::win01_readonly_windows_paths_are_absent_from_results_and_counts'
    )
    $receipts = foreach ($case in $cases) {
        $output = & $exe --exact $case --test-threads=1 --color never
        $rc = $LASTEXITCODE
        $output | Out-Host
        if ($rc -ne 0 -or $output -notcontains "test $case ... ok" -or
            !(($output -join "`n") -match '(?m)^test result: ok\. 1 passed; 0 failed;')) {
            throw "未观察到 $case 恰好通过一次。"
        }
        @{ case = $case; passed = 1 }
    }
    Save-Json @($receipts) (Join-Path $Evidence 'windows-exact.json')
    & python -B (Join-Path $PSScriptRoot 'no_console_children.py') $exe |
        Tee-Object -FilePath (Join-Path $Evidence 'capture-20-processes.log')
    if ($LASTEXITCODE -ne 0) { throw '连续收集子进程核验失败。' }
    Write-Event $stage 'passed'
} catch {
    Write-Event $stage 'failed'
    throw
}
