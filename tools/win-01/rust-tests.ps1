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
    $env:TAURI_CONFIG = $VerifyConfig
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
    $required = @(
        'win01_039_to_044','win01_040_to_044','win01_041_to_044','win01_042_to_044','win01_043_to_044',
        'win01_044_to_045','win01_045_reopen','win01_044_to_046','win01_045_to_046','win01_046_reopen',
        'win01_windows_drive_unc_and_extended_paths','win01_windows_deny_delete_preserves_original_until_unlock',
        'win01_busy_wal_restore_keeps_old_writes_and_retries','win01_concurrent_backup_names_are_exclusive',
        'win01_failed_result_publication_keeps_pending_marker','win01_missing_source_is_not_created_by_backup',
        'win01_refuses_windows_device_and_stream_names_before_io','win01_only_production_release_may_use_the_production_tree',
        'win01_refresh_uses_native_identity_components_before_io',
        'twenty_sequential_captures_fetch_and_reopen_without_external_tools',
        'the_rerank_deadline_covers_slow_headers_and_the_body_together',
        'the_old_options_give_the_body_its_own_fresh_window'
    )
    foreach ($case in $required) {
        $hits = @(Select-String -LiteralPath $log -Pattern "^test .*::${case} \.\.\. ok$")
        if ($hits.Count -ne 1) { throw "未观察到 $case 恰好通过一次。" }
    }
    Save-Json @{
        scope = 'full Windows library'; passed = [int]$summary.Matches[0].Groups[1].Value
        checked = $required; rerankDeadlineStrictlyBelowMs = 1500
    } (Join-Path $Evidence 'rust-win01.json')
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
    if ($identity.mode -eq 'candidate') {
        # 如果只重跑了 Windows，输入仍应绑定本次 run 中实际执行 mac_export 的 attempt。
        $head = & git rev-parse HEAD
        if ($LASTEXITCODE -ne 0 -or $head -cne $env:GITHUB_SHA -or
            $env:FSL_MAC_EXPORT_RUN -notmatch "^$($env:GITHUB_RUN_ID)-[1-9][0-9]*$") {
            throw 'DATA-01.6 来源提交或运行编号不符。'
        }
        $env:FSL_DATA016_COMMIT = $head
        $env:FSL_DATA016_RUN = $env:FSL_MAC_EXPORT_RUN
        $env:FSL_DATA016_DIR = Join-Path $Evidence 'data-016'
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
    }
    Write-Event $stage 'passed'
} catch {
    Write-Event $stage 'failed'
    throw
}
