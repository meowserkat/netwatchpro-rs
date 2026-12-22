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
function Uninstall([string] $dir) {
    Run (Join-Path $dir 'Uninstall.exe') '/S'
    # The uninstaller hands over to a copy of itself in TEMP and returns at once.
    for ($i = 0; $i -lt 60 -and ((Test-Path "$dir\NetWatchPro.exe") -or (InstalledVersion)); $i++) { Start-Sleep -Milliseconds 500 }
    Check (-not (Test-Path "$dir\NetWatchPro.exe")) 'program removed'
    Check (-not (InstalledVersion)) 'removed from Apps & Features'
}

Write-Host '== Silent install'
Run $Setup '/S'
Check (Test-Path "$default\NetWatchPro.exe") "installed in $default"
Check ((InstalledVersion) -eq $Version) "Apps & Features shows $Version"
Check (((icacls "$default\config") -join ' ') -match 'BUILTIN\\Users:\(OI\)\(CI\)\(M\)') 'users can change settings'
$bytes = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$default\NetWatchPro.exe"))
Check ($bytes -notmatch 'VCRUNTIME140') 'needs no Visual C++ runtime'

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

Write-Host '== Silent upgrade over a running copy'
$json = Get-Content $config -Raw | ConvertFrom-Json
$json.check_interval_sec = 17
$json | ConvertTo-Json -Depth 20 | Set-Content $config -Encoding utf8NoBOM
Run $Setup '/S'
Check (-not (Get-Process NetWatchPro -ErrorAction SilentlyContinue)) 'running copy closed'
Check ((Get-Content $config -Raw | ConvertFrom-Json).check_interval_sec -eq 17) 'settings kept'

Write-Host '== Silent uninstall'
Uninstall $default
Check (Test-Path $config) 'settings kept for a later reinstall'
Remove-Item $default -Recurse -Force

Write-Host '== /CONFIG= and /D='
$custom = 'C:\Tools\NetWatchPro'
$source = Join-Path $env:RUNNER_TEMP 'netwatchpro_config.json'
Copy-Item (Join-Path $PSScriptRoot '..\deploy_config.json') $source
Run $Setup "/S /CONFIG=$source /D=$custom"
Check (Test-Path "$custom\NetWatchPro.exe") "installed in $custom"
Check ((Get-FileHash "$custom\config\config.json").Hash -eq (Get-FileHash $source).Hash) 'supplied settings deployed'
Start-Process "$custom\NetWatchPro.exe"
Start-Sleep 5
Check ([bool](Get-Process NetWatchPro -ErrorAction SilentlyContinue)) 'runs with the supplied settings'
Check ((Get-Content "$custom\config\config.json" -Raw) -match 'Domain Controller') 'supplied settings still there after a start'
StopApp
Uninstall $custom

Write-Host 'Installer test passed.'
