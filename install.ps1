# Install the Rust Teams caption recorder/watchdog and switch autostart to it.
# ASCII-only by design so Windows PowerShell 5.1 (cp936) never misdecodes it.
# Backs up the existing Scheduled Task XML and HKCU Run value before switching.

param(
    [string]$SourceDir = '',
    [switch]$BuildFromSource
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $SourceDir) {
    if (Test-Path (Join-Path $root 'dist\teams-caption-watchdog.exe')) {
        $SourceDir = Join-Path $root 'dist'
    } elseif (Test-Path (Join-Path $root 'target\release\teams-caption-watchdog.exe')) {
        $SourceDir = Join-Path $root 'target\release'
    } else {
        Write-Host 'Prebuilt binaries not found; trying cargo build --release...' -ForegroundColor Yellow
        Push-Location $root
        try {
            cargo build --release
            if ($LASTEXITCODE -ne 0) { throw 'cargo build failed; install Rust or download prebuilt release zip into dist\' }
        } finally {
            Pop-Location
        }
        $SourceDir = Join-Path $root 'target\release'
    }
}

if ($BuildFromSource) {
    Push-Location $root
    try {
        cargo build --release
        if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }
    } finally {
        Pop-Location
    }
    $SourceDir = Join-Path $root 'target\release'
}

$recorderExe = Join-Path $SourceDir 'teams-caption-recorder.exe'
$watchdogExe = Join-Path $SourceDir 'teams-caption-watchdog.exe'
if (-not (Test-Path $recorderExe)) { throw "Missing $recorderExe" }
if (-not (Test-Path $watchdogExe)) { throw "Missing $watchdogExe" }

$dest = Join-Path $env:USERPROFILE 'Documents\TeamsCaptions\tools-rust'
New-Item -ItemType Directory -Force -Path $dest | Out-Null
$recDest = Join-Path $dest 'teams-caption-recorder.exe'
$wdDest  = Join-Path $dest 'teams-caption-watchdog.exe'

Write-Host '== Installing Rust Teams Caption Recorder ==' -ForegroundColor Cyan

# 1) Backup existing Scheduled Task XML and Run key value.
# Never overwrite a known-good Python backup when Rust is ALREADY installed.
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$oldRun = (Get-ItemProperty -Path $runKey -Name 'TeamsCaptionWatchdog' -ErrorAction SilentlyContinue).TeamsCaptionWatchdog
$taskName = 'TeamsCaptionWatchdog'
$oldTask = Get-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue

$latestFile = Join-Path $dest 'latest-backup.txt'
$reuseBak = $false
$bak = ''
if (Test-Path $latestFile) {
    $prev = (Get-Content $latestFile -Raw).Trim()
    if ($prev -and (Test-Path (Join-Path $prev 'run-value-existed.txt'))) {
        $prun = ''
        if (Test-Path (Join-Path $prev 'run-value.txt')) { $prun = [IO.File]::ReadAllText((Join-Path $prev 'run-value.txt')) }
        $pxml = ''
        if (Test-Path (Join-Path $prev 'task.xml')) { $pxml = Get-Content (Join-Path $prev 'task.xml') -Raw }
        if ($prun -notmatch 'tools-rust' -and $pxml -notmatch 'teams-caption-watchdog\.exe') {
            $reuseBak = $true
            $bak = $prev
        }
    }
}

if ($reuseBak) {
    Write-Host "Keeping existing Python backup untouched: $bak" -ForegroundColor Yellow
} else {
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $bak = Join-Path $dest "backup-$stamp"
    New-Item -ItemType Directory -Force -Path $bak | Out-Null
    if ($oldRun) {
        [IO.File]::WriteAllText((Join-Path $bak 'run-value.txt'), [string]$oldRun)
        Set-Content -Path (Join-Path $bak 'run-value-existed.txt') -Value '1' -Encoding ASCII
    } else {
        Set-Content -Path (Join-Path $bak 'run-value-existed.txt') -Value '0' -Encoding ASCII
    }
    if ($oldTask) {
        Export-ScheduledTask -TaskName $taskName | Out-File -FilePath (Join-Path $bak 'task.xml') -Encoding utf8
    }
    Set-Content -Path $latestFile -Value $bak -Encoding ASCII
}

# 2) Stop Python watchdog / recorders and any previously running Rust instances.
Stop-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
Get-CimInstance Win32_Process -Filter "Name like 'python%'" -ErrorAction SilentlyContinue |
    Where-Object { $_.CommandLine -match 'caption_(watchdog|recorder)\.py' } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
Get-CimInstance Win32_Process -Filter "Name = 'teams-caption-watchdog.exe' or Name = 'teams-caption-recorder.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($dest, [StringComparison]::OrdinalIgnoreCase) } |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
# Wait until all tools-rust processes have exited and released file locks before overwriting.
for ($i = 0; $i -lt 20; $i++) {
    $left = @(Get-CimInstance Win32_Process -Filter "Name = 'teams-caption-watchdog.exe' or Name = 'teams-caption-recorder.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($dest, [StringComparison]::OrdinalIgnoreCase) })
    if ($left.Count -eq 0) { break }
    Start-Sleep -Milliseconds 500
    $left | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
}
$stillLocked = @(Get-CimInstance Win32_Process -Filter "Name = 'teams-caption-watchdog.exe' or Name = 'teams-caption-recorder.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($dest, [StringComparison]::OrdinalIgnoreCase) })
if ($stillLocked.Count -gt 0) { throw "Failed to stop old tools-rust processes before copying new binaries." }

# 3) Copy binaries into destination.
Copy-Item $recorderExe $recDest -Force
Copy-Item $watchdogExe $wdDest -Force

# 4) Point Scheduled Task and HKCU Run entry at the Rust watchdog.
# Respect an explicit "auto-start off" setting made in the panel/tray menu.
$autoStartWanted = $true
if ($oldTask -and ((-not $oldRun) -or (-not $oldTask.Settings.Enabled))) { $autoStartWanted = $false }

$action = New-ScheduledTaskAction -Execute $wdDest -WorkingDirectory $dest
if ($oldTask) {
    # Keep the existing task's trigger/principal/settings, override power/time-limit fields.
    $st = $oldTask.Settings
    $st.ExecutionTimeLimit = 'PT0S'
    $st.DisallowStartIfOnBatteries = $false
    $st.StopIfGoingOnBatteries = $false
    Set-ScheduledTask -TaskName $taskName -Action $action -Settings $st | Out-Null
} else {
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -DontStopOnIdleEnd -ExecutionTimeLimit ([TimeSpan]::Zero)
    Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings -Force | Out-Null
}

Set-ItemProperty -Path $runKey -Name 'TeamsCaptionWatchdog' -Value "`"$wdDest`""

# 5) Start and verify (enable temporarily so Start-ScheduledTask works).
Enable-ScheduledTask -TaskName $taskName | Out-Null
Start-ScheduledTask -TaskName $taskName
Start-Sleep -Seconds 3
$running = Get-CimInstance Win32_Process -Filter "Name = 'teams-caption-watchdog.exe'" -ErrorAction SilentlyContinue |
    Where-Object { $_.ExecutablePath -eq $wdDest }
if (-not $running) {
    throw "Rust watchdog failed to start; check $env:USERPROFILE\Documents\TeamsCaptions\watchdog_log.txt"
}

if (-not $autoStartWanted) {
    Remove-ItemProperty -Path $runKey -Name 'TeamsCaptionWatchdog' -ErrorAction SilentlyContinue
    Disable-ScheduledTask -TaskName $taskName | Out-Null
    Write-Host '  autostart : OFF (preserved user preference; running for this session)' -ForegroundColor Yellow
}

Write-Host ''
Write-Host 'Installed and switched to Rust (autostart).' -ForegroundColor Green
Write-Host "  watchdog : $wdDest (PID $($running[0].ProcessId))"
Write-Host "  recorder : $recDest"
Write-Host "  output   : $env:USERPROFILE\Documents\TeamsCaptions\"
Write-Host "  backup   : $bak"
Write-Host '  rollback : powershell -ExecutionPolicy Bypass -File rollback-to-python.ps1'
