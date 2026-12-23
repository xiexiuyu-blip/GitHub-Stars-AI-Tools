. (Join-Path $PSScriptRoot 'common.ps1')

$install = Join-Path $Kit '中文 安装目录'
$app = Join-Path $install 'gsat-desktop.exe'
$reg = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$Product"
$profileData = Join-Path $env:APPDATA $InstallerId
$db = Join-Path $profileData 'fox-stars-lab.sqlite3'
$webData = Join-Path $Kit '临时 WebView2'
$rules = [Collections.Generic.List[string]]::new()
$checks = [Collections.Generic.List[object]]::new()
$build = Get-Content -LiteralPath (Join-Path $Evidence 'build.json') -Raw | ConvertFrom-Json
if ($build.mode -cne $identity.mode -or $build.candidate -cne $Asset -or
    $build.commit -cne $env:GITHUB_SHA -or $build.identifier -cne $InstallerId -or (Get-Sha $Candidate) -ne $build.sha256 -or
    (Get-Sha $Predecessor) -ne $build.predecessorSha256) {
    throw '安装包与本次独立构建的证据不匹配。'
}
if ((Test-Path -LiteralPath $profileData) -or (Test-Path -LiteralPath $install) -or
    (Test-Path -LiteralPath $reg) -or (Test-Path -LiteralPath $webData)) {
    throw '验证配置不是全新的；不访问或覆盖已有资料。'
}
Assert-Installer $Predecessor $Previous
Assert-Installer $Candidate $Version

function Deny-Outbound([string]$Program) {
    $name = 'win01-' + [Guid]::NewGuid().ToString('N')
    New-NetFirewallRule -Name $name -DisplayName $name -Direction Outbound -Action Block -Profile Any -Program $Program | Out-Null
    $rules.Add($name)
}
function Invoke-Setup([string]$File, [string]$Arguments) {
    # NSIS 的 /D= 必须位于末尾，值含空格时也不能添加引号。
    $start = [Diagnostics.ProcessStartInfo]::new($File, $Arguments)
    $start.UseShellExecute = $false
    $proc = [Diagnostics.Process]::Start($start)
    try {
        if (!$proc.WaitForExit(240000)) { $proc.Kill($true); throw 'NSIS 安装或卸载超时。' }
        if ($proc.ExitCode -ne 0) { throw "NSIS 退出码 $($proc.ExitCode)。" }
    } finally { $proc.Dispose() }
}
function Assert-Installed([string]$v) {
    $record = Get-ItemProperty -LiteralPath $reg
    if ($record.DisplayVersion -cne $v -or $record.InstallLocation.Trim('"') -ne $install) {
        throw '注册的安装目录或版本不匹配。'
    }
    $external = Join-Path $Evidence "native-$v.json"
    if ((Get-Sha (Join-Path $install $NativeManifest)) -ne (Get-Sha $external)) {
        throw '安装目录中的依赖清单与构建清单不一致。'
    }
    $native = Get-Content -LiteralPath $external -Raw | ConvertFrom-Json
    if ($native.target -ne $Target -or $native.onnxRuntime.linkage -ne 'static' -or
        'zvec_c_api.dll' -notin $native.files.name -or 'gsat-desktop.exe' -notin $native.files.name) {
        throw '缺少所需的原生依赖证据。'
    }
    foreach ($file in $native.files) {
        if ($file.name -notmatch '^[\w.-]+\.(dll|exe)$') { throw '清单含非根目录文件名。' }
        if ((Get-Sha (Join-Path $install $file.name)) -ne $file.sha256) { throw "已安装文件哈希错误：$($file.name)" }
    }
    & python -B (Join-Path $PSScriptRoot 'package_privacy.py') $install (Join-Path $Root 'apps/desktop/dist') |
        Tee-Object -FilePath (Join-Path $Evidence "privacy-$v.json") | Out-Host
    if ($LASTEXITCODE -ne 0) { throw '安装目录或内嵌网页的隐私核验失败。' }
    foreach ($item in @('LICENSE', 'tools/mcp/fox-stars-lab-mcp-server.mjs', 'docs/release/windows-x64.md')) {
        if ((Get-Sha (Join-Path $Root $item)) -ne (Get-Sha (Join-Path $install ([IO.Path]::GetFileName($item))))) {
            throw '安装包缺少对应版本的许可或 MCP 文件。'
        }
    }
    if (Test-Path -LiteralPath (Join-Path $install 'mac-trial-checklist.md')) {
        throw 'Windows 安装目录混入了 Mac 专用清单。'
    }
    return $native
}
function Assert-Launch($Native, [string]$Label) {
    $start = [Diagnostics.ProcessStartInfo]::new($app)
    $start.UseShellExecute = $false
    $start.WorkingDirectory = $install
    # 不把 CI 令牌、编译器 PATH、模型缓存或提供商配置传给应用。
    $start.Environment.Clear()
    foreach ($n in @('SystemRoot', 'WINDIR', 'SystemDrive', 'USERPROFILE', 'HOMEDRIVE', 'HOMEPATH',
            'APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ProgramData', 'ProgramFiles', 'ProgramFiles(x86)',
            'CommonProgramFiles', 'ALLUSERSPROFILE', 'COMSPEC', 'USERNAME', 'USERDOMAIN')) {
        $value = [Environment]::GetEnvironmentVariable($n)
        if ($value) { $start.Environment[$n] = $value }
    }
    $start.Environment['PATH'] = [Environment]::SystemDirectory
    $start.Environment['WEBVIEW2_USER_DATA_FOLDER'] = $webData
    $start.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = '--disable-background-networking --disable-component-update --disable-sync --host-resolver-rules="MAP * ~NOTFOUND"'
    $proc = [Diagnostics.Process]::Start($start)
    try {
        $ready = $false
        $clock = [Diagnostics.Stopwatch]::StartNew()
        while ($clock.Elapsed.TotalSeconds -lt 60) {
            $proc.Refresh()
            if ($proc.HasExited) { throw "主程序提前退出：$($proc.ExitCode)。" }
            if ($proc.MainWindowHandle -ne [IntPtr]::Zero -and $proc.Responding -and (Test-Path -LiteralPath $db)) {
                $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($proc.Id) AND Name='msedgewebview2.exe'" -Property ProcessId)
                if ($children.Count -gt 0) { $ready = $true; break }
            }
            Start-Sleep -Milliseconds 400
        }
        if (!$ready) { throw '未同时观察到响应的主窗口、WebView2 子进程和独立数据库。' }
        $loaded = @{}
        foreach ($m in $proc.Modules) { $loaded[$m.ModuleName] = $m.FileName }
        if (!$loaded.ContainsKey('zvec_c_api.dll')) { throw '进程未加载 zvec。' }
        $local = @()
        foreach ($entry in $Native.files) {
            if ($loaded.ContainsKey($entry.name)) {
                if ($loaded[$entry.name] -ne (Join-Path $install $entry.name)) { throw "进程从安装目录以外借用了 $($entry.name)。" }
                $local += $entry.name
            }
        }
        if (!$proc.CloseMainWindow() -or !$proc.WaitForExit(30000) -or $proc.ExitCode -ne 0) {
            throw '应用未正常关闭。'
        }
        $checks.Add(@{ launch = $Label; loadedFromInstall = $local; webView2Child = $true; normalClose = $true })
    } finally {
        if (!$proc.HasExited) { $proc.Kill($true); [void]$proc.WaitForExit(10000) }
        $proc.Dispose()
    }
}
function Check-Db([string]$Mode) {
    $env:FSL_RUNNER_SMOKE_ID = $InstallerId
    & python -B (Join-Path $PSScriptRoot 'smoke_db.py') $Mode
    if ($LASTEXITCODE -ne 0) { throw '独立资料库验证失败。' }
}
function Preserve-RunnerProfile([string]$Label) {
    $profile = Get-Item -LiteralPath $profileData
    if (!$profile.PSIsContainer -or $profile.Name -cne $InstallerId -or ($profile.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw '隔离资料目录身份异常，不移动任何数据。'
    }
    # 在原卷保全已关闭的整个资料目录，不逐个移动 WAL，也不覆盖其它演练。
    [IO.Directory]::Move($profile.FullName, "$profileData.win01-$credentialNonce-$Label")
}

function Remove-App([string]$ExpectedData = 'check') {
    Invoke-Setup (Join-Path $install 'uninstall.exe') '/S'
    # NSIS 默认复制到临时目录卸载，初始进程退出不等于卸载完成。
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ((Test-Path -LiteralPath $install) -or (Test-Path -LiteralPath $reg)) {
        if ($clock.Elapsed.TotalSeconds -gt 45) { throw '卸载后程序目录或登记仍存在。' }
        Start-Sleep -Milliseconds 250
    }
    Check-Db $ExpectedData
}

. (Join-Path $PSScriptRoot 'credential-smoke.ps1')
$credentialExe = New-CredentialProbe
$credentialNonce = [Guid]::NewGuid().ToString('N')
$credentialWritten = $false
$stage = 'smoke-preflight'
try {
    Write-Event $stage 'started'
    $active = @(Get-NetConnectionProfile | ForEach-Object {
        if ($_.NetworkCategory -eq 'DomainAuthenticated') { 'Domain' } else { $_.NetworkCategory.ToString() }
    } | Sort-Object -Unique)
    if ($active.Count -eq 0) { throw '无法核实活动网络配置，拒绝启动验证应用。' }
    foreach ($profileName in $active) {
        if ((Get-NetFirewallProfile -PolicyStore ActiveStore -Name $profileName).Enabled -ne 'True') {
            throw '活动网络未启用防火墙，拒绝启动验证应用。'
        }
    }
    Deny-Outbound $app
    Write-Event $stage 'passed'

    $stage = 'clean-candidate-on-hosted-runner'
    Write-Event $stage 'started'
    Invoke-Setup $Candidate "/S /NS /D=$install"
    $first = Assert-Installed $Version
    $browsers = @(foreach ($base in @([Environment]::GetFolderPath('ProgramFilesX86'), $env:LOCALAPPDATA)) {
        $dir = Join-Path $base 'Microsoft/EdgeWebView/Application'
        if (Test-Path -LiteralPath $dir) {
            foreach ($versionDir in (Get-ChildItem -LiteralPath $dir -Directory)) {
                $browser = Join-Path $versionDir.FullName 'msedgewebview2.exe'
                if (Test-Path -LiteralPath $browser) { $browser }
            }
        }
    })
    if ($browsers.Count -eq 0) { throw '未找到可隔离的 WebView2 程序。' }
    foreach ($browser in $browsers) { Deny-Outbound $browser }
    Assert-Launch $first 'fresh-candidate-first-open'
    Assert-Launch $first 'fresh-candidate-second-open'
    Check-Db 'seed'
    Remove-App
    Preserve-RunnerProfile 'candidate-first-open'
    $webData = Join-Path $Kit '前序 WebView2'
    Write-Event $stage 'passed'

    $stage = 'install-predecessor'
    Write-Event $stage 'started'
    Invoke-Setup $Predecessor "/S /NS /D=$install"
    $old = Assert-Installed $Previous
    Assert-Launch $old 'predecessor'
    Check-Db 'seed'
    $credentialWritten = $true
    Test-CredentialPhase $credentialExe $credentialNonce 'write'
    Check-Db 'save-pair'
    $pair = Join-Path $Kit 'predecessor-paired.sqlite3'
    $pairSha = Get-Sha $pair
    Write-Event $stage 'passed'

    $stage = 'upgrade-current'
    Write-Event $stage 'started'
    Invoke-Setup $Candidate "/S /NS /UPDATE /D=$install"
    $current = Assert-Installed $Version
    Check-Db 'check'
    Assert-Launch $current 'upgraded'
    Test-CredentialPhase $credentialExe $credentialNonce 'replace'
    Check-Db 'mark-upgraded'
    Write-Event $stage 'passed'

    $stage = 'uninstall-retain'
    Write-Event $stage 'started'
    Remove-App 'check-upgraded'
    Write-Event $stage 'passed'

    $stage = 'reinstall-current'
    Write-Event $stage 'started'
    Invoke-Setup $Candidate "/S /NS /D=$install"
    $again = Assert-Installed $Version
    Assert-Launch $again 'reinstalled-candidate'
    Test-CredentialPhase $credentialExe $credentialNonce 'delete'
    Test-CredentialPhase $credentialExe $credentialNonce 'absent'
    $credentialWritten = $false
    Remove-App 'check-upgraded'
    Write-Event $stage 'passed'

    $stage = 'paired-rollback'
    Write-Event $stage 'started'
    if ((Get-Sha $pair) -ne $pairSha) { throw '前序包配对快照摘要不一致。' }
    Preserve-RunnerProfile 'upgraded'
    Check-Db 'restore-pair'
    $webData = Join-Path $Kit '回退 WebView2'
    Invoke-Setup $Predecessor "/S /NS /D=$install"
    $rollback = Assert-Installed $Previous
    Assert-Launch $rollback 'paired-predecessor'
    Remove-App
    Write-Event $stage 'passed'
    Save-Json @{ scope = 'hosted-runner; same-source predecessor; not a clean Windows machine'
                 identifier = $InstallerId; installer = $Asset; sha256 = $build.sha256; launches = $checks
                 pairedSnapshotSha256 = $pairSha; preservedUpgradedProfile = $true
                 retainedSyntheticRow = $true; historicalMigrationTested = $false; credentialTested = 'native verify probe across installer; not GUI sign-in' } (Join-Path $Evidence 'smoke.json')
} catch {
    Write-Event $stage 'failed'
    throw
} finally {
    try {
        if ($credentialWritten) { Test-CredentialPhase $credentialExe $credentialNonce 'cleanup' }
    } finally {
        foreach ($name in $rules) { Remove-NetFirewallRule -Name $name }
    }
}
