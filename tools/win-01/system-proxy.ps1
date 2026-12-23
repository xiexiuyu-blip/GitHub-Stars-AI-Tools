#requires -Version 7.0
# 在 rust-tests.ps1 之后执行。只验托管 Runner 的 HKCU 手动静态代理，不测 PAC 或交互桌面。
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')

# 直接启动已构建的测试程序；改代理期间不运行 Cargo 或其他联网工具。
$receipt = Get-Content -LiteralPath (Join-Path $Kit 'release-test.json') -Raw | ConvertFrom-Json
$exe = Confirm-Win01TestPath $receipt.executable
if ((Get-Sha $exe) -ne $receipt.sha256) { throw '当前程序与 Rust 专项实测的 release 程序不一致。' }
$case = 'macos_notice::github::network::proxy_connect_uses_hostname_without_resolving_target'
$script:canRemoveFence = $true

function Invoke-ProxyCase([string]$Phase, [int]$Port) {
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $exe
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($arg in @('--exact', $case, '--color=never', '--test-threads=1')) {
        $start.ArgumentList.Add($arg)
    }
    # 只修改子进程环境，不改 Runner 的永久/当前环境，也不输出原代理值。
    foreach ($key in @($start.Environment.Keys)) {
        if ($key -in @('ALL_PROXY', 'HTTP_PROXY', 'HTTPS_PROXY', 'NO_PROXY', 'REQUEST_METHOD')) {
            [void]$start.Environment.Remove($key)
        }
    }
    $start.Environment['FSL_WIN01_PROXY_PHASE'] = $Phase
    $start.Environment['FSL_WIN01_PROXY_PORT'] = [string]$Port
    $start.Environment['PATH'] = "$(Join-Path $Tauri 'runtime');$(Join-Path $Tauri 'runtime/win-x64');$env:PATH"
    $child = [Diagnostics.Process]::Start($start)
    try {
        $stdout = $child.StandardOutput.ReadToEndAsync()
        $stderr = $child.StandardError.ReadToEndAsync()
        if (!$child.WaitForExit(60000)) { throw "静态代理 $Phase 阶段超时。" }
        $output = $stdout.GetAwaiter().GetResult()
        Write-Host $output
        Write-Host ($stderr.GetAwaiter().GetResult())
        if ($child.ExitCode -ne 0 -or $output -notmatch ('(?m)^test ' + [regex]::Escape($case) + ' \.\.\. ok\s*$') -or
            $output -notmatch '(?m)^test result: ok\. 1 passed; 0 failed;') {
            throw "静态代理 $Phase 阶段未观察到指定用例通过。"
        }
    } finally {
        try {
            if (!$child.HasExited) {
                $child.Kill($true)
                if (!$child.WaitForExit(10000)) { throw '未能停止隔离的代理测试进程。' }
            }
        } finally {
            if (!$child.HasExited) { $script:canRemoveFence = $false }
            $child.Dispose()
        }
    }
}

# 封锁该 EXE 的所有出站地址，不依赖手写地址前缀；若本机回环也被拦截，测试必须失败。
# 若 Runner 不能落实规则，拒绝写 HKCU，也不启动测试。禁止为测试开启整机防火墙。
$profiles = @(Get-NetFirewallProfile -PolicyStore ActiveStore)
if ($profiles.Count -ne 3 -or @($profiles | Where-Object {
    [string]$_.Enabled -ne 'True' -or [string]$_.AllowLocalFirewallRules -eq 'False'
}).Count -ne 0) {
    throw '无法保证测试进程的非回环出口已封锁。'
}
$block = "FoxStarsLab-WIN01-$([Guid]::NewGuid().ToString('N'))"
New-NetFirewallRule -Name $block -DisplayName $block -Direction Outbound -Program $exe -Profile Any `
    -Action Block -RemoteAddress Any -Enabled True | Out-Null
try {
    $rule = Get-NetFirewallRule -Name $block -PolicyStore ActiveStore
    $remote = @(($rule | Get-NetFirewallAddressFilter).RemoteAddress)
    $program = ($rule | Get-NetFirewallApplicationFilter).Program
    if ([string]$rule.Enabled -ne 'True' -or [string]$rule.Action -ne 'Block' -or [string]$rule.Direction -ne 'Outbound' -or
        [string]$rule.Profile -ne 'Any' -or $remote.Count -ne 1 -or $remote[0] -ne 'Any' -or $program -ne $exe) {
        throw '程序专属的出口封锁规则未生效。'
    }
    $socket = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    try {
        $socket.Start()
        $port = $socket.LocalEndpoint.Port
    } finally { $socket.Stop() }
    # 子进程在第一次请求前重新独占绑定；端口若已被占用将直接失败。
    $reg = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Internet Settings', $true)
    if ($null -eq $reg) { throw '无法打开 Runner 的 HKCU 静态代理配置。' }
    try {
        $names = @('ProxyServer', 'ProxyOverride', 'ProxyEnable')
        $before = @{}
        foreach ($name in $names) {
            if ($reg.GetValueNames() -contains $name) {
                $before[$name] = @{
                    kind = $reg.GetValueKind($name)
                    value = $reg.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                }
            }
        }
        try {
            $reg.SetValue('ProxyEnable', 0, [Microsoft.Win32.RegistryValueKind]::DWord)
            $reg.SetValue('ProxyServer', "127.0.0.1:$port", [Microsoft.Win32.RegistryValueKind]::String)
            $reg.SetValue('ProxyOverride', '', [Microsoft.Win32.RegistryValueKind]::String)
            $reg.Flush()
            Invoke-ProxyCase 'off' $port
            $reg.SetValue('ProxyEnable', 1, [Microsoft.Win32.RegistryValueKind]::DWord)
            $reg.Flush()
            Invoke-ProxyCase 'on' $port
        } finally {
            # 不存在的原值恢复为不存在；按原始类型回写。某一项失败仍尝试其余两项。
            $failed = @()
            foreach ($name in $names) {
                try {
                    if ($before.ContainsKey($name)) {
                        $reg.SetValue($name, $before[$name].value, $before[$name].kind)
                    } else { $reg.DeleteValue($name, $false) }
                    if (($reg.GetValueNames() -contains $name) -ne $before.ContainsKey($name)) { throw '值存在性不符。' }
                    if ($before.ContainsKey($name)) {
                        $actual = $reg.GetValue($name, $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
                        if ($reg.GetValueKind($name) -ne $before[$name].kind -or
                            ![Collections.StructuralComparisons]::StructuralEqualityComparer.Equals($actual, $before[$name].value)) {
                            throw '恢复的数据或类型不符。'
                        }
                    }
                } catch { $failed += $name }
            }
            $reg.Flush()
            if ($failed.Count) { throw "未能完整恢复 HKCU：$($failed -join ', ')。" }
        }
    } finally { $reg.Dispose() }
} finally {
    if (!$script:canRemoveFence) { throw '子进程未确认退出，保留其出口封锁直至临时 Runner 销毁。' }
    Remove-NetFirewallRule -Name $block
    if (@(Get-NetFirewallRule -PolicyStore ActiveStore | Where-Object Name -eq $block).Count) {
        throw '本轮出站规则在活动策略中仍存在。'
    }
}
Write-Host '三个防火墙配置均开启；HKCU 关闭时仅验选路，开启时四个固定域名均由回环 CONNECT 返回 502。注册表原值和类型已恢复，临时规则已清除。未测 PAC 和交互真机。'
