# Installs, runs, upgrades and uninstalls NetWatchProSetup.exe the way PDQ Deploy does.
# Run by .github/workflows/netwatchpro-release.yml on a throwaway machine. It removes NetWatch Pro
# and its settings, so it refuses to run anywhere else.
param(
    [Parameter(Mandatory)] [string] $Setup,
    [Parameter(Mandatory)] [string] $Version
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'This script wipes the installed NetWatch Pro. It only runs on GitHub Actions.' }

$Setup = (Resolve-Path $Setup).Path
$default = Join-Path $env:ProgramFiles 'NetWatchPro'
$uninstallKeys = @(
    'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\NetWatchPro',
    'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\NetWatchPro'
)

function Check([bool] $ok, [string] $what) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}
function Run([string] $exe, [string] $arguments) {
    Write-Host "> $exe $arguments"
    $p = Start-Process $exe -ArgumentList $arguments -PassThru
    if (-not $p.WaitForExit(120000)) { $p.Kill(); throw "$exe did not finish within 2 minutes" }
    Check ($p.ExitCode -eq 0) "exit code 0 (got $($p.ExitCode))"
}
function InstalledVersion {
    $uninstallKeys | Where-Object { Test-Path $_ } | ForEach-Object { (Get-ItemProperty $_).DisplayVersion } | Select-Object -First 1
}
function StopApp {
    Get-Process NetWatchPro -ErrorAction SilentlyContinue | Stop-Process -Force -PassThru | Wait-Process -Timeout 20
}
$shortcuts = @("$env:PUBLIC\Desktop\NetWatch Pro.lnk", "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\NetWatch Pro\NetWatch Pro.lnk")
function Uninstall([string] $dir) {
    Run (Join-Path $dir 'Uninstall.exe') '/S'
    # The uninstaller hands over to a copy of itself in TEMP and returns at once.
    for ($i = 0; $i -lt 60 -and ((Test-Path "$dir\NetWatchPro.exe") -or (InstalledVersion)); $i++) { Start-Sleep -Milliseconds 500 }
    Check (-not (Test-Path "$dir\NetWatchPro.exe")) 'program removed'
    Check (-not (InstalledVersion)) 'removed from Apps & Features'
    Check (-not ($shortcuts | Where-Object { Test-Path $_ })) 'shortcuts removed'
}

Write-Host '== Silent install'
Run $Setup '/S'
Check (Test-Path "$default\NetWatchPro.exe") "installed in $default"
Check ((InstalledVersion) -eq $Version) "Apps & Features shows $Version"
Check (((icacls "$default\config") -join ' ') -match 'BUILTIN\\Users:\(OI\)\(CI\)\(M\)') 'users can change settings'
$bytes = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$default\NetWatchPro.exe"))
Check ($bytes -notmatch 'VCRUNTIME140') 'needs no Visual C++ runtime'

Check (-not ($shortcuts | Where-Object { -not (Test-Path $_) })) 'shortcuts made for all users'

Write-Host '== First start'
Start-Process "$default\NetWatchPro.exe"
$config = "$default\config\config.json"
for ($i = 0; $i -lt 30 -and -not ((Test-Path $config) -and (Get-ChildItem "$default\logs" -File)); $i++) { Start-Sleep 1 }
Check (Test-Path $config) 'default settings written'
Check ([bool](Get-ChildItem "$default\logs" -File)) 'log file written'
Start-Sleep 5
Check ([bool](Get-Process NetWatchPro -ErrorAction SilentlyContinue)) 'still running after 5 seconds'
$panic = Get-ChildItem "$default\logs" -File | Select-String 'PANIC'
Check (-not $panic) "no crash in the log $panic"

Write-Host '== GPS port is shared, and a malformed packet does no harm'
# Stands in for the CAD software: a second listener on the same port.
$cad = [Net.Sockets.UdpClient]::new()
$cad.Client.SetSocketOption('Socket', 'ReuseAddress', $true)
$cad.Client.Bind([Net.IPEndPoint]::new([Net.IPAddress]::Any, 17335))
$cad.Client.ReceiveTimeout = 5000
$router = [Net.Sockets.UdpClient]::new()
$router.EnableBroadcast = $true
$to = [Net.IPEndPoint]::new([Net.IPAddress]::Broadcast, 17335)
$bad = [Text.Encoding]::Latin1.GetBytes("`$GPRMC,1,A,$([char]255).0,N,$([char]255).0,W,0,0")
$fix = [Text.Encoding]::ASCII.GetBytes('$GPRMC,164201.00,A,1234.567890,N,03412.345678,W,0.0,116.5,220726,2.1,W,A,V*42..$PCPTI,IBR900-236,164201,164201*08')
[void] $router.Send($bad, $bad.Length, $to)
Start-Sleep 1
[void] $router.Send($fix, $fix.Length, $to)
$from = [Net.IPEndPoint]::new([Net.IPAddress]::Any, 0)
Check ($cad.Receive([ref] $from).Length -eq $bad.Length -and $cad.Receive([ref] $from).Length -eq $fix.Length) 'other software on the port gets every packet'
Start-Sleep 1
Check ([bool](Get-ChildItem "$default\logs" -File | Select-String 'signal acquired')) 'GPS fix received after the malformed packet'
$cad.Dispose(); $router.Dispose()

Write-Host '== Silent upgrade over a running copy'
$json = Get-Content $config -Raw | ConvertFrom-Json
$json.check_interval_sec = 17
$json | ConvertTo-Json -Depth 20 | Set-Content $config -Encoding utf8NoBOM
Run $Setup '/S'
Check (-not (Get-Process NetWatchPro -ErrorAction SilentlyContinue)) 'running copy closed'
Check ((Get-Content $config -Raw | ConvertFrom-Json).check_interval_sec -eq 17) 'settings kept'

Write-Host '== A linked config folder must not pass rights on to its target'
$target = Join-Path $env:RUNNER_TEMP 'link_target'
New-Item -ItemType Directory $target | Out-Null
$before = (icacls $target) -join ' '
Remove-Item "$default\config" -Recurse -Force
New-Item -ItemType Junction -Path "$default\config" -Target $target | Out-Null
Run $Setup '/S'
Check (((icacls $target) -join ' ') -eq $before) 'link target permissions unchanged'
Check (-not ((Get-Item "$default\config").Attributes -band [IO.FileAttributes]::ReparsePoint)) 'link replaced by a real folder'

Write-Host '== A /CONFIG= file that is missing'
$p = Start-Process $Setup -ArgumentList '/S /CONFIG=C:\no\such\file.json' -PassThru
Check ($p.WaitForExit(120000) -and $p.ExitCode -eq 3) "exit code 3 (got $($p.ExitCode))"

Write-Host '== Program file in use: setup must report failure'
$lock = [IO.File]::Open("$default\NetWatchPro.exe", 'Open', 'Read', 'None')
$p = Start-Process $Setup -ArgumentList '/S' -PassThru
$done = $p.WaitForExit(60000)
$lock.Dispose()
Check ($done -and $p.ExitCode -eq 2) "exit code 2 (got $($p.ExitCode))"

Write-Host '== Silent uninstall'
Uninstall $default
Check (Test-Path "$default\config") 'config folder kept for a later reinstall'
Remove-Item $default -Recurse -Force

Write-Host '== /CONFIG= and /D='
$custom = 'C:\Tools\NetWatchPro'
$source = Join-Path $env:RUNNER_TEMP 'netwatchpro_config.json'
Copy-Item (Join-Path $PSScriptRoot '..\deploy_config.json') $source
Run $Setup "/S /CONFIG=$source /D=$custom"
Check (Test-Path "$custom\NetWatchPro.exe") "installed in $custom"
$acl = (icacls $custom) -join ' '
Check ($acl -match 'BUILTIN\\Users:\(OI\)\(CI\)\(RX\)' -and $acl -notmatch 'Authenticated Users') 'users cannot replace the program'
Check (((icacls "$custom\config") -join ' ') -match 'BUILTIN\\Users:\(OI\)\(CI\)\(M\)') 'users can change settings there'
Check ((Get-FileHash "$custom\config\config.json").Hash -eq (Get-FileHash $source).Hash) 'supplied settings deployed'
Start-Process "$custom\NetWatchPro.exe"
Start-Sleep 5
Check ([bool](Get-Process NetWatchPro -ErrorAction SilentlyContinue)) 'runs with the supplied settings'
Check ((Get-Content "$custom\config\config.json" -Raw) -match 'Domain Controller') 'supplied settings still there after a start'
StopApp
Uninstall $custom

Write-Host 'Installer test passed.'
