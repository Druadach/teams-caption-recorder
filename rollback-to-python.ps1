# Roll back from the Rust watchdog/recorder to the previous Python setup.
# Uses the backup written by install.ps1 (Scheduled Task XML + HKCU Run value).
# ASCII-only by design.

$ErrorActionPreference = 'Stop'

$dest = Join-Path $env:USERPROFILE 'Documents\TeamsCaptions\tools-rust'
$latestFile = Join-Path $dest 'latest-backup.txt'
if (-not (Test-Path $latestFile)) {
    throw "No install backup found at $latestFile"
}
$bak = (Get-Content $latestFile -Raw).Trim()
if (-not (Test-Path $bak)) { throw "Backup directory missing: $bak" }

$taskName = 'TeamsCaptionWatchdog'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

Write-Host '== Rolling back to Python watchdog ==' -ForegroundColor Cyan

# 1) Stop Rust watchdog and its recorders.
Stop-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
Get-CimInstance Win32_Process -Filter "Name = 'teams-caption-watchdog.exe' or Name = 'teams-caption-recorder.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($dest, [StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object {
        Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue
        Write-Host "stopped rust pid $($_.ProcessId)"
    }

# Validate backup is not polluted with Rust paths; fall back to Python tools copy if needed.
$xmlPath = Join-Path $bak 'task.xml'
$prevXml = ''
if (Test-Path $xmlPath) { $prevXml = Get-Content $xmlPath -Raw }
$prevRun = ''
if (Test-Path (Join-Path $bak 'run-value.txt')) { $prevRun = [IO.File]::ReadAllText((Join-Path $bak 'run-value.txt')) }

$pyw = $null
$cmd = Get-Command pythonw.exe -ErrorAction SilentlyContinue
if ($cmd) { $pyw = $cmd.Source }
if (-not $pyw -and (Test-Path 'C:\Python314\pythonw.exe')) { $pyw = 'C:\Python314\pythonw.exe' }
if (-not $pyw) { Write-Host 'ERROR: pythonw.exe not found' -ForegroundColor Red; exit 1 }

$pyScript = Join-Path $env:USERPROFILE 'Documents\TeamsCaptions\tools\caption_watchdog.py'
if (-not (Test-Path $pyScript)) { $pyScript = Join-Path $env:USERPROFILE 'Documents\PI\github\teams-caption-recorder\caption_watchdog.py' }
if (-not (Test-Path $pyScript)) { Write-Host "ERROR: Python caption_watchdog.py not found" -ForegroundColor Red; exit 1 }

$polluted = ($prevXml -match 'teams-caption-watchdog\.exe') -or ($prevRun -match 'tools-rust')

# 2) Restore HKCU Run value.
$existed = (Get-Content (Join-Path $bak 'run-value-existed.txt') -Raw).Trim()
if ($polluted) {
    Write-Host 'Backup contained Rust paths (polluted); using Python tools fallback.' -ForegroundColor Yellow
    Set-ItemProperty -Path $runKey -Name $taskName -Value ("`"" + $pyw + "`" `"" + $pyScript + "`"")
} elseif ($existed -eq '1' -and $prevRun) {
    Set-ItemProperty -Path $runKey -Name $taskName -Value $prevRun
} else {
    Remove-ItemProperty -Path $runKey -Name $taskName -ErrorAction SilentlyContinue
}

# 3) Restore Scheduled Task from exported XML (or fallback).
if ($polluted) {
    $action = New-ScheduledTaskAction -Execute $pyw -Argument "`"$pyScript`""
    $trig = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME
    $set = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)
    Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trig -Settings $set -Force | Out-Null
} elseif (Test-Path $xmlPath) {
    Register-ScheduledTask -TaskName $taskName -Xml $prevXml -Force | Out-Null
} else {
    $action = New-ScheduledTaskAction -Execute $pyw -Argument "`"$pyScript`""
    Set-ScheduledTask -TaskName $taskName -Action $action | Out-Null
}

Enable-ScheduledTask -TaskName $taskName | Out-Null
Start-ScheduledTask -TaskName $taskName
Start-Sleep -Seconds 3

$running = Get-CimInstance Win32_Process -Filter "Name like 'python%'" -ErrorAction SilentlyContinue |
    Where-Object { $_.CommandLine -match 'caption_watchdog\.py' }
if ($running) {
    Write-Host "Rollback complete. Python watchdog running (PID $($running[0].ProcessId))." -ForegroundColor Green
} else {
    Write-Host "ERROR: Task started but pythonw caption_watchdog not found; rollback incomplete." -ForegroundColor Red
    exit 1
}
