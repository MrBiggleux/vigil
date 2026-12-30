# Checks on a real Windows (CI): what the tests can't see from Linux.
#   ./packaging/windows/smoke.ps1 target\debug\vigil-native.exe
# 1. Analyzing the whole system drive, tree fully opened, doesn't close Vigil.
# 2. The update Vigil starts itself (/S /UPDATE) replaces it and starts it again.
# It installs, then removes, a per-user Vigil: not for a PC where Vigil is used.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = "Stop"
$exe = (Resolve-Path $Exe).Path
$crashLog = "$env:APPDATA\app.vigil.monitor\crash.log"

Write-Host "== Analyze $env:SystemDrive\ at 150 %"
$log = "$env:TEMP\vigil-analyze.txt"
$env:SLINT_SCALE_FACTOR = "1.5"
$env:VIGIL_SIZE = "1280x860"
$env:VIGIL_ANALYZE = "$env:SystemDrive\"
$p = Start-Process $exe -PassThru -RedirectStandardError $log
$env:VIGIL_ANALYZE = $null
# A debug build and a very full drive: about 5 minutes on GitHub's machines.
$started = Get-Date
$deadline = $started.AddMinutes(12)
$lines = @()
while ((Get-Date) -lt $deadline -and -not $p.HasExited) {
  Start-Sleep 2
  $lines = @(Get-Content $log | Where-Object { $_ -match "VIGIL_ANALYZE: (\d+) rows" })
  if ($lines.Count -ge 8) { break } # 8 s on screen with everything open
}
if ($p.HasExited) {
  Get-Content $log | Select-Object -Last 40
  if (Test-Path $crashLog) { Get-Content $crashLog }
  throw "Vigil closed during the analysis (exit code $($p.ExitCode))"
}
if ($lines.Count -lt 8) { throw "The analysis didn't end in time" }
Write-Host "$($lines[-1]) after $([int]((Get-Date) - $started).TotalSeconds) s"
Stop-Process -Id $p.Id -Force
Start-Sleep 1

Write-Host "== Install, then update from Vigil"
$makensis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
if (-not (Test-Path $makensis)) { choco install nsis -y --no-progress | Out-Null }
$setup = "$env:TEMP\Vigil-Setup-0.0.1.exe"
# Fast compression: the debug executable is large.
& $makensis /V2 "/XSetCompressor /FINAL zlib" "/DVERSION=0.0.1" "/DVIVERSION=0.0.1.0" "/DEXE=$exe" "/DOUTFILE=$setup" "$PSScriptRoot\vigil.nsi"
if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
Start-Process $setup "/S" -Wait
$installed = "$env:LOCALAPPDATA\Programs\Vigil\Vigil.exe"
if (-not (Test-Path $installed)) { throw "Not installed" }

$old = Start-Process $installed -PassThru
Start-Sleep 6
if ($old.HasExited) { throw "The installed Vigil doesn't stay open" }
# Not -Wait: it would also wait for the Vigil that the installer starts again.
$update = Start-Process $setup "/S", "/UPDATE" -PassThru
if (-not $update.WaitForExit(120000)) { throw "The update didn't end" }
Start-Sleep 6
$new = @(Get-Process Vigil -ErrorAction SilentlyContinue)
if (-not $old.HasExited) { throw "The old Vigil is still running" }
if ($new.Count -eq 0) { throw "Vigil didn't come back after the update" }
Write-Host "Updated: process $($old.Id) replaced by $($new[0].Id)"

Start-Process "$env:LOCALAPPDATA\Programs\Vigil\Uninstall.exe" "/S" -Wait
foreach ($i in 1..15) { if (Test-Path $installed) { Start-Sleep 1 } }
if (Test-Path $installed) { throw "Not uninstalled" }
Write-Host "OK"
