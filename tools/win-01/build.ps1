. (Join-Path $PSScriptRoot 'common.ps1')

if ((Test-Path -LiteralPath $Kit) -or (Test-Path -LiteralPath $Package) -or
    (Test-Path -LiteralPath $ExpectedCargo)) {
    throw '打包输入不是新目录，拒绝沿用上一轮证据。'
}
[void][IO.Directory]::CreateDirectory($Kit)
[void][IO.Directory]::CreateDirectory($Package)
$env:FSL_MACOS_NOTICE_URL = $null
$env:FSL_MACOS_NOTICE_ORIGIN = $null
$env:FSL_WIN01_PWSH = Join-Path $PSHOME 'pwsh.exe'
function Test-InstallerContents([string]$Installer, [string]$v, [string]$Manifest) {
    # 检查安装包真正内嵌的离线运行时，而非构建机已有的 WebView2。
    $extract = Join-Path $Kit "nsis-$v"
    $wvName = 'MicrosoftEdgeWebView2RuntimeInstaller.exe'
    & 7z.exe x $Installer "-o$extract" -y | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "无法检查 NSIS 内嵌 WebView2，7-Zip 退出码 $LASTEXITCODE。" }
    $installedFiles = @(Get-ChildItem -LiteralPath $extract -Recurse -File)
    $webInstallers = @($installedFiles | Where-Object Name -eq $wvName)
    if ($webInstallers.Count -ne 1) { throw '安装包内未找到唯一的 WebView2 离线安装器。' }
    $wv = $webInstallers[0]
    $embedded = @($installedFiles | Where-Object Name -eq $NativeManifest)
    if ($embedded.Count -ne 1 -or (Get-Sha $embedded[0].FullName) -ne (Get-Sha $Manifest)) {
        throw 'NSIS 内嵌依赖清单与本次构建不符。'
    }
    $native = Get-Content -LiteralPath $Manifest -Raw | ConvertFrom-Json
    foreach ($entry in $native.files) {
        $actual = @($installedFiles | Where-Object Name -eq $entry.name)
        if ($actual.Count -ne 1) { throw "NSIS 内有 $($actual.Count) 个 $($entry.name)，预期 1 个。" }
        if ((Get-Sha $actual[0].FullName) -ne $entry.sha256) { throw "NSIS 内 $($entry.name) 的 SHA-256 与预期分发字节不符。" }
    }
    Write-Host "最终隐私核验 $v 输入 1：NSIS 解包目录；输入 2：网页 dist。"
    $suffix = if ($v -eq $Version) { '' } else { "-$v" }
    & python -B (Join-Path $PSScriptRoot 'package_privacy.py') $extract (Join-Path $Root 'apps/desktop/dist') |
        Tee-Object -FilePath (Join-Path $Evidence "package-privacy$suffix.json") | Out-Host
    if ($LASTEXITCODE -ne 0) { throw '最终 NSIS 内容隐私核验失败。' }
    Save-Json @($installedFiles | ForEach-Object {
        @{ name = [IO.Path]::GetRelativePath($extract, $_.FullName); bytes = $_.Length }
    }) (Join-Path $Evidence "package-contents$suffix.json")
    $sig = Get-AuthenticodeSignature -LiteralPath $wv.FullName
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation(,|$)') {
        throw '离线 WebView2 不是有效的 Microsoft 签名程序。'
    }
    $signature = (Get-AuthenticodeSignature -LiteralPath $Installer).Status.ToString()
    if ($signature -ne 'NotSigned') { throw '安装器不是预期的未签名状态。' }
    return @{ sha256 = Get-Sha $Installer; bytes = (Get-Item -LiteralPath $Installer).Length; signature = $signature
              webView2 = @{ mode = 'offlineInstaller'; bytes = $wv.Length; sha256 = Get-Sha $wv.FullName
                            version = $wv.VersionInfo.FileVersion; signature = $sig.Status.ToString(); vendor = 'Microsoft' } }
}

$checked = @{}
$stage = 'build-init'
try {
    foreach ($v in @($Previous, $Version)) {
        $stage = "build-$v"
        Write-Event $stage 'started'
        # 同源两次编译；只覆盖临时 Tauri 配置，不改 Cargo/package/正式版本。
        $env:FSL_WIN01_CARGO_RECEIPT = Join-Path $Kit "cargo-$v.jsonl"
        $overlay = @{ identifier = $InstallerId; productName = $Product; bundle = @{ createUpdaterArtifacts = $false } }
        if ($v -eq $Previous) { $overlay.version = $v }
        $config = Join-Path $Kit "installer-$v.json"
        Save-Json $overlay $config
        Push-Location (Join-Path $Root 'apps/desktop')
        try {
            $cli = 'node_modules/@tauri-apps/cli/tauri.js'
            & node $cli build --target $Target --no-bundle --config $config -- --locked --message-format=json-render-diagnostics > $env:FSL_WIN01_CARGO_RECEIPT
            if ($LASTEXITCODE -ne 0) { throw "Tauri 构建失败，退出码 $LASTEXITCODE。" }
            $exe = Join-Path $ExpectedCargo "$Target/release/gsat-desktop.exe"
            Write-Host "隐私预检 $v 输入 1：Cargo 主程序。"
            $scan = & python -B (Join-Path $PSScriptRoot 'package_privacy.py') --cargo-exe $exe
            if ($LASTEXITCODE -ne 0) {
                & python -B (Join-Path $PSScriptRoot 'trace_home.py') $exe
                throw 'Cargo 主程序隐私预检失败，不生成候选包。'
            }
            $cargoSha = Get-Sha $exe
            Save-Json @{ version = $v; cargoSha256 = $cargoSha; privacy = ($scan | ConvertFrom-Json) } (Join-Path $Evidence "cargo-privacy-$v.json")
            @{ reason = 'win01-executable'; sha256 = $cargoSha } | ConvertTo-Json -Compress |
                Add-Content -LiteralPath $env:FSL_WIN01_CARGO_RECEIPT -Encoding utf8NoBOM
            & node $cli bundle --target $Target --bundles nsis --config $config 2>&1 |
                Tee-Object -FilePath (Join-Path $Work "$stage.log")
            if ($LASTEXITCODE -ne 0) { throw "NSIS 打包失败，退出码 $LASTEXITCODE。" }
        } finally { Pop-Location }
        $out = Join-Path $ExpectedCargo "$Target/release/bundle/nsis"
        $matchesForVersion = @(Get-ChildItem -LiteralPath $out -Filter "*_$($v)_x64-setup.exe" -File)
        if ($matchesForVersion.Count -ne 1) { throw "未生成唯一的 $v x64 NSIS 包。" }
        Assert-Installer $matchesForVersion[0].FullName $v
        $dest = if ($v -eq $Previous) { $Predecessor } else { $Candidate }
        Move-Item -LiteralPath $matchesForVersion[0].FullName -Destination $dest
        $manifest = Join-Path $Tauri "runtime/win-x64/$NativeManifest"
        $deps = Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json
        $main = @($deps.files | Where-Object name -eq 'gsat-desktop.exe')
        if ($main.Count -ne 1 -or $main[0].cargoSha256 -ne $cargoSha) { throw '依赖清单与本次 Cargo 原件不符。' }
        Copy-Item -LiteralPath $manifest -Destination (Join-Path $Evidence "native-$v.json")
        Write-Event $stage 'passed'
        $stage = "inspect-$v"
        Write-Event $stage 'started'
        $checked[$v] = Test-InstallerContents $dest $v (Join-Path $Evidence "native-$v.json")
        Write-Event $stage 'passed'
    }

    $stage = 'seal-candidate'
    Write-Event $stage 'started'
    $current = $checked[$Version]
    "$($current.sha256)  $Asset" | Set-Content -LiteralPath (Join-Path $Package 'SHA256SUMS') -Encoding ascii
    $build = [ordered]@{
        commit = $env:GITHUB_SHA; runnerImage = $env:ImageVersion; target = $Target
        mode = $identity.mode; productName = $Product; identifier = $InstallerId; version = $Version; predecessorVersion = $Previous
        candidate = $Asset; signature = $current.signature; bytes = $current.bytes; sha256 = $current.sha256
        predecessorSha256 = $checked[$Previous].sha256; predecessor = $checked[$Previous]
        webView2 = $current.webView2
    }
    Save-Json $build (Join-Path $Evidence 'build.json')
    Write-Event $stage 'passed'
} catch {
    Write-Event $stage 'failed'
    throw
}
