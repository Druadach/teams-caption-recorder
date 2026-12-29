param(
    [switch]$RemoveSettings
)

$ErrorActionPreference = 'SilentlyContinue'

Write-Host '== Teams Caption Recorder (Rust) uninstaller ==' -ForegroundColor Cyan

$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$taskName = 'TeamsCaptionWatchdog'
$dest = Join-Path $env:USERPROFILE 'Documents\TeamsCaptions\tools-rust'

# 1) Remove autostart: HKCU Run value + Scheduled Task.
Remove-ItemProperty -Path $runKey -Name $taskName -ErrorAction SilentlyContinue
Write-Host 'HKCU Run autostart entry removed (if present)'

$task = Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
if ($task) {
    Stop-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
    Write-Host "Scheduled task '$taskName' removed"
}

# 2) Stop running Rust watchdog / recorder processes installed in tools-rust only.
Get-CimInstance Win32_Process -Filter "Name = 'teams-caption-watchdog.exe' or Name = 'teams-caption-recorder.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($dest, [StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object {
        Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue
        Write-Host "stopped pid $($_.ProcessId)"
    }

Start-Sleep -Milliseconds 500

# 3) Remove installed Rust binaries and install-time backups (never touches Python 'tools' dir).
if (Test-Path $dest) {
    Remove-Item -Path $dest -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host "removed program directory: $dest"
}

# 4) Settings file kept by default so a reinstall keeps preferences.
if ($RemoveSettings) {
    $cfg = Join-Path $env:APPDATA 'TeamsCaptionRecorder'
    if (Test-Path $cfg) { Remove-Item -Path $cfg -Recurse -Force -ErrorAction SilentlyContinue }
    Write-Host 'removed settings.ini directory'
}

Write-Host ''
Write-Host 'Uninstalled. All transcript .txt files and logs in Documents\TeamsCaptions are kept.' -ForegroundColor Green
