. (Join-Path $PSScriptRoot 'common.ps1')

if ((Test-Path -LiteralPath $Kit) -or (Test-Path -LiteralPath $Package) -or
    (Test-Path -LiteralPath $ExpectedCargo)) {
    throw '打包输入不是新目录，拒绝沿用上一轮证据。'
}
[void][IO.Directory]::CreateDirectory($Kit)
[void][IO.Directory]::CreateDirectory($Package)
$env:FSL_MACOS_NOTICE_URL = $null
$env:FSL_MACOS_NOTICE_ORIGIN = $null
# 不把工作副本、Cargo 缓存路径或完整 PDB 路径嵌入要分发的第一方 PE。
$flags = @("--remap-path-prefix=$Root=/src", "--remap-path-prefix=$env:USERPROFILE=/build-user",
           "--remap-path-prefix=$env:RUNNER_TEMP=/build", '-C', 'link-arg=/PDBALTPATH:%_PDB%')
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
$stage = 'build-init'
try {
    foreach ($v in @($Previous, $Version)) {
        $stage = "build-$v"
        Write-Event $stage 'started'
        # 同源两次编译；只覆盖临时 Tauri 配置，不改 Cargo/package/正式版本。
        $overlay = @{ identifier = $VerifyId; productName = $Product; bundle = @{ createUpdaterArtifacts = $false } }
        if ($v -eq $Previous) { $overlay.version = $v }
        $config = Join-Path $Kit "verify-$v.json"
        Save-Json $overlay $config
        Push-Location (Join-Path $Root 'apps/desktop')
        try {
            & node node_modules/@tauri-apps/cli/tauri.js build --target $Target --bundles nsis --config $config -- --locked 2>&1 |
                Tee-Object -FilePath (Join-Path $Work "$stage.log")
            if ($LASTEXITCODE -ne 0) { throw "Tauri 构建失败，退出码 $LASTEXITCODE。" }
        } finally { Pop-Location }
        $out = Join-Path $ExpectedCargo "$Target/release/bundle/nsis"
        $matchesForVersion = @(Get-ChildItem -LiteralPath $out -Filter "*_$($v)_x64-setup.exe" -File)
        if ($matchesForVersion.Count -ne 1) { throw "未生成唯一的 $v x64 NSIS 包。" }
        Assert-Installer $matchesForVersion[0].FullName $v
        $dest = if ($v -eq $Previous) { $Predecessor } else { $Candidate }
        Move-Item -LiteralPath $matchesForVersion[0].FullName -Destination $dest
        Copy-Item -LiteralPath (Join-Path $Tauri "runtime/win-x64/$NativeManifest") -Destination (Join-Path $Evidence "native-$v.json")
        Write-Event $stage 'passed'
    }

    $stage = 'inspect-webview2'
    Write-Event $stage 'started'
    # 检查安装包真正内嵌的离线运行时，而非构建机已有的 WebView2。
    $extract = Join-Path $Kit 'webview2'
    $wvName = 'MicrosoftEdgeWebView2RuntimeInstaller.exe'
    & 7z.exe e $Candidate "-o$extract" "-ir!$wvName" -y
    if ($LASTEXITCODE -ne 0) { throw "无法检查 NSIS 内嵌 WebView2，7-Zip 退出码 $LASTEXITCODE。" }
    $wv = Get-Item -LiteralPath (Join-Path $extract $wvName)
    $sig = Get-AuthenticodeSignature -LiteralPath $wv.FullName
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation(,|$)') {
        throw '离线 WebView2 不是有效的 Microsoft 签名程序。'
    }
    $sha = Get-Sha $Candidate
    "$sha  $Asset" | Set-Content -LiteralPath (Join-Path $Package 'SHA256SUMS') -Encoding ascii
    $candidateSignature = (Get-AuthenticodeSignature -LiteralPath $Candidate).Status.ToString()
    if ($candidateSignature -ne 'NotSigned') { throw '候选包不是预期的未签名状态。' }
    $build = [ordered]@{
        commit = $env:GITHUB_SHA; runnerImage = $env:ImageVersion; target = $Target
        productName = $Product; identifier = $VerifyId; version = $Version; predecessorVersion = $Previous
        candidate = $Asset; signature = $candidateSignature; bytes = (Get-Item -LiteralPath $Candidate).Length; sha256 = $sha
        predecessorSha256 = Get-Sha $Predecessor
        webView2 = @{ mode = 'offlineInstaller'; bytes = $wv.Length; sha256 = Get-Sha $wv.FullName
                      version = $wv.VersionInfo.FileVersion; signature = $sig.Status.ToString(); vendor = 'Microsoft' }
    }
    Save-Json $build (Join-Path $Evidence 'build.json')
    Write-Event $stage 'passed'
} catch {
    Write-Event $stage 'failed'
    throw
}
