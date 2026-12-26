# 仅用于新分配的 GitHub 托管 Runner。分支决定安装包身份，拒绝本机或自托管执行。
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$Root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$VerifyProduct = 'Fox Stars Lab WIN-01'
$VerifyId = 'com.foxwork.fox-stars-lab.verify'
$Target = 'x86_64-pc-windows-msvc'
$Previous = '0.0.1'
if (!$IsWindows -or ![Environment]::Is64BitProcess -or !$env:RUNNER_TEMP -or
    !$env:GITHUB_WORKSPACE -or [IO.Path]::GetFullPath($env:GITHUB_WORKSPACE) -ne $Root) {
    throw '此脚本只在本仓库的托管 Windows x64 Runner 上运行。'
}
$identityJson = & python -B (Join-Path $PSScriptRoot 'installer_identity.py')
if ($LASTEXITCODE -ne 0) { throw '安装包身份校验失败。' }
$identity = $identityJson | ConvertFrom-Json
$InstallerId = $identity.identifier
$Product = $identity.product
$Version = $identity.version
$Asset = $identity.asset
# 即便演练正式包，原生凭据测试和 Rust 测试也始终使用独立身份。
$VerifyConfig = @{ identifier = $VerifyId; productName = $VerifyProduct; bundle = @{ createUpdaterArtifacts = $false } } | ConvertTo-Json -Compress
$Tauri = Join-Path $Root 'apps/desktop/src-tauri'
if ($Version -notmatch '^\d+\.\d+\.\d+$' -or [version]$Version -le [version]$Previous) {
    throw '候选版本不满足本轮合成前序版本的覆盖条件。'
}
$Kit = Join-Path $env:RUNNER_TEMP 'win01-package'
$Work = Join-Path $Root 'target/verification/win-01/work/packaging'
$Evidence = Join-Path $Work 'evidence'
$Package = Join-Path $Work 'package'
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
# Rust 的 remap 不处理 C 错误记录中的 __FILE__。参数文件只留在 Runner，不让依赖把账号路径打印进编译日志。
& python -B (Join-Path $PSScriptRoot 'native_paths.py')
if ($LASTEXITCODE -ne 0) { throw '原生路径映射未就绪。' }
$env:AWS_LC_SYS_CC_x86_64_pc_windows_msvc = (Get-Command clang-cl.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
$rsp = (Join-Path $env:RUNNER_TEMP 'win01-aws-lc.rsp').Replace('\', '/')
$env:CC_SHELL_ESCAPED_FLAGS = '1'
$env:AWS_LC_SYS_CFLAGS_x86_64_pc_windows_msvc = '"@' + $rsp + '"'
[void][IO.Directory]::CreateDirectory($Evidence)

function Save-Json($Value, [string]$File) {
    ConvertTo-Json -InputObject $Value -Depth 12 | Set-Content -LiteralPath $File -Encoding utf8NoBOM
}

function Get-Sha([string]$File) {
    (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Confirm-Win01TestPath([object]$File) {
    if ($File -isnot [string] -or ![IO.Path]::IsPathFullyQualified($File) -or
        $File -notmatch '\A[A-Za-z]:[\\/]') { throw 'Cargo 测试路径需要本机绝对路径。' }
    # 固定从当前隔离目录计算相对路径。拒绝折返，不从目录名或日志中猜测程序。
    $probeRoot = [IO.Path]::GetFullPath($ExpectedCargo.Replace('/', '\'))
    $probeInput = $File.Replace('/', '\')
    $probePath = [IO.Path]::GetFullPath($probeInput)
    if ($probeInput -cne $probePath) { throw 'Cargo 测试路径含非规范路径段。' }
    $probeRelative = [IO.Path]::GetRelativePath($probeRoot, $probePath).Replace('\', '/')
    $probeParts = $probeRelative.Split('/')
    if ($probeParts[0] -cne 'x86_64-pc-windows-msvc' -or $probeParts[0] -cne $Target) {
        throw 'Cargo 测试程序不属于当前隔离目录下的 Windows x64 目标。'
    }
    $depsRule = '\Ax86_64-pc-windows-msvc/release/deps/gsat_desktop_lib-[0-9a-f]+\.exe\z'
    $buildRule = '\Ax86_64-pc-windows-msvc/release/build/gsat-desktop/([0-9a-f]{16})/out/gsat_desktop_lib-\1\.exe\z'
    if (![regex]::IsMatch($probeRelative, $depsRule) -and ![regex]::IsMatch($probeRelative, $buildRule)) {
        throw "Cargo 测试程序布局、名称或构建标识不符（相对路径共 $($probeParts.Count) 段）。"
    }
    # 从受控 Cargo 根逐级检查，禁止借目录联接、符号链接或其他重解析点跳出。
    $probeItem = $probeRoot
    for ($level = 0; $level -le $probeParts.Count; $level++) {
        if ($level -gt 0) { $probeItem += '\' + $probeParts[$level - 1] }
        try { $probeAttrs = [IO.File]::GetAttributes($probeItem) }
        catch { throw "无法读取 Cargo 测试路径第 $level 层属性。" }
        if (($probeAttrs -band [IO.FileAttributes]::ReparsePoint) -or
            ($probeAttrs -band [IO.FileAttributes]::Device) -or
            ([bool]($probeAttrs -band [IO.FileAttributes]::Directory) -ne ($level -lt $probeParts.Count))) {
            throw "Cargo 测试路径第 $level 层含重解析点或意外文件类型。"
        }
    }
    if (!(Test-Path -LiteralPath $probePath -PathType Leaf)) { throw 'Cargo 测试程序不是普通文件。' }
    return $probePath
}

function Get-Win01TestExecutable {
    $manifest = Join-Path $Tauri 'Cargo.toml'
    $messages = & cargo test --manifest-path $manifest --locked --target $Target --release --lib --no-run --message-format=json-render-diagnostics
    if ($LASTEXITCODE -ne 0) { throw '未能构建本轮 Windows release 库测试程序。' }
    $bins = @(foreach ($line in $messages) {
        $msg = ConvertFrom-Json -InputObject $line
        if ($msg.reason -eq 'compiler-artifact' -and $msg.profile.test -and
            $msg.target.name -ceq 'gsat_desktop_lib' -and $msg.manifest_path -eq $manifest -and $msg.executable) {
            Confirm-Win01TestPath $msg.executable
        }
    })
    if ($bins.Count -ne 1) { throw "本次 cargo test 返回 $($bins.Count) 个目标测试程序，预期 1 个。" }
    return $bins[0]
}

# 自同一 Rust 构建回执启动独立诊断。每步重算摘要，拒绝旧文件、不同平台和脚本替代。
function Get-Win01BoundTest {
    $receipt = Get-Content -LiteralPath (Join-Path $Kit 'release-test.json') -Raw | ConvertFrom-Json
    $exe = Confirm-Win01TestPath $receipt.executable
    if ((Get-Sha $exe) -cne $receipt.sha256) { throw '测试程序与本次 Rust 测试构建不一致。' }
    return $exe
}

function Set-Win01TestRuntime([string]$Label) {
    $scratch = Join-Path $Kit $Label
    [void][IO.Directory]::CreateDirectory($scratch)
    $env:TMP = $scratch
    $env:TEMP = $scratch
    $env:TMPDIR = $scratch
    $env:PATH = "$(Join-Path $Tauri 'runtime');$(Join-Path $Tauri 'runtime/win-x64');$env:PATH"
    $env:TAURI_CONFIG = $VerifyConfig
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
