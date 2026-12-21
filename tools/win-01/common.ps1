# 仅用于新分配的 GitHub 托管 Runner。固定验证身份，拒绝本机或自托管执行。
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$Root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$Product = 'Fox Stars Lab WIN-01'
$VerifyId = 'com.foxwork.fox-stars-lab.verify'
$Target = 'x86_64-pc-windows-msvc'
$Previous = '0.0.1'
if (!$IsWindows -or ![Environment]::Is64BitProcess -or $env:GITHUB_ACTIONS -ne 'true' -or
    $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_ARCH -ne 'X64' -or
    $env:GITHUB_REPOSITORY -ne 'xiexiuyu-blip/GitHub-Stars-AI-Tools' -or
    ($env:GITHUB_REF -ne 'refs/heads/feat/win-01-windows-x64' -and !($env:GITHUB_REF -eq 'refs/heads/main' -and $env:GITHUB_EVENT_NAME -eq 'workflow_dispatch')) -or !$env:RUNNER_TEMP -or
    !$env:GITHUB_WORKSPACE -or [IO.Path]::GetFullPath($env:GITHUB_WORKSPACE) -ne $Root) {
    throw '此脚本只在 WIN-01 分支的 GitHub 托管 Windows x64 Runner 上运行。'
}
$Tauri = Join-Path $Root 'apps/desktop/src-tauri'
$Version = (Get-Content -LiteralPath (Join-Path $Tauri 'tauri.conf.json') -Raw | ConvertFrom-Json).version
if ($Version -notmatch '^\d+\.\d+\.\d+$' -or [version]$Version -le [version]$Previous) {
    throw '候选版本不满足本轮合成前序版本的覆盖条件。'
}
$Kit = Join-Path $env:RUNNER_TEMP 'win01-package'
$Work = Join-Path $Root 'target/verification/win-01/work/packaging'
$Evidence = Join-Path $Work 'evidence'
$Package = Join-Path $Work 'package'
$Asset = "Fox-Stars-Lab_$($Version)_x64-setup.exe"
$Candidate = Join-Path $Package $Asset
$Predecessor = Join-Path $Kit 'predecessor.exe'
$NativeManifest = 'win-01-dependencies.json'
$ExpectedCargo = Join-Path $env:RUNNER_TEMP 'win01-cargo'
if (!$env:CARGO_TARGET_DIR -or [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) -ne $ExpectedCargo) {
    throw '必须使用流水线分配的独立 Cargo 目标目录。'
}
# 不把工作副本、Cargo 缓存路径或完整 PDB 路径嵌入要分发的第一方 PE。
$flags = @("--remap-path-prefix=$Root=/src", "--remap-path-prefix=$env:USERPROFILE=/build-user",
           "--remap-path-prefix=$env:RUNNER_TEMP=/build", '-C', 'link-arg=/PDBALTPATH:%_PDB%', '--cfg', 'win01_native_credentials')
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
[void][IO.Directory]::CreateDirectory($Evidence)

function Save-Json($Value, [string]$File) {
    ConvertTo-Json -InputObject $Value -Depth 12 | Set-Content -LiteralPath $File -Encoding utf8NoBOM
}

function Get-Sha([string]$File) {
    (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Assert-Installer([string]$File, [string]$ExpectedVersion) {
    $v = (Get-Item -LiteralPath $File).VersionInfo
    if ($v.ProductName -cne $Product -or $v.ProductVersion -cne $ExpectedVersion) {
        throw '安装包产品名或版本与独立验证配置不符，拒绝安装。'
    }
}

function Write-Event([string]$Stage, [string]$State) {
    $entry = [ordered]@{ utc = [DateTime]::UtcNow.ToString('o'); stage = $Stage; state = $State }
    $entry | ConvertTo-Json -Compress | Add-Content -LiteralPath (Join-Path $Evidence 'steps.jsonl') -Encoding utf8NoBOM
    Write-Host "$Stage $State"
}
