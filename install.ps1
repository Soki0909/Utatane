# Builds utatane and runs it from %LOCALAPPDATA%\utatane\bin, now and at every sign-in.
# Conversations survive; an agent in the middle of a turn is stopped.
#
#   install.ps1          at once. Not from inside Utatane, which it stops.
#   install.ps1 -Later   from anywhere, an agent's session too: builds here, then a
#                        window outside waits until every agent is at rest.
#
# What happened is in %LOCALAPPDATA%\utatane\update.txt. If the new one does not
# start, the one before comes back. -Root and -Port are for bench/install.ps1.
param([switch]$SkipBuild, [switch]$Later, [switch]$Outside, [int]$WaitMinutes = 240, [string]$Root, [int]$Port = 18800)
$ErrorActionPreference = 'Stop'
$test = [bool]$Root
if (-not $test) { $Root = Join-Path $env:LOCALAPPDATA 'utatane' }
$bin, $next, $log = 'bin', 'next', 'update.txt' | ForEach-Object { Join-Path $Root $_ }
$names = 'utatane.exe', 'utatane-window.exe'
$from = if ($Outside) { $next } else { "$PSScriptRoot\target\release" }

function Note($m) { $l = "$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss') $m"; Add-Content $log $l; Write-Host $l }
# How many agents are at work; nothing if no core answers, -1 if it is too old to say.
function Get-Busy {
    try { $r = Invoke-WebRequest "http://127.0.0.1:$Port/busy" -SkipHttpErrorCheck -TimeoutSec 3 } catch { return $null }
    if ($r.StatusCode -eq 200) { [int]"$($r.Content)" } else { -1 }
}
function Start-Core {
    # Through Explorer, so that it does not inherit this terminal or an agent's environment.
    if ($test) { Start-Process "$bin\utatane.exe" '--tray', '0', '--port', $Port, '--data', "`"$Root`"" } else { explorer.exe "$bin\utatane.exe" }
    foreach ($i in 1..60) {
        Start-Sleep -Milliseconds 250
        try { Invoke-WebRequest "http://127.0.0.1:$Port/" -SkipHttpErrorCheck -TimeoutSec 2 | Out-Null; return $true } catch { }
    }
    $false
}
# Only the installed copy; one started for a test is left alone.
function Stop-Core {
    Get-Process utatane, utatane-window -ErrorAction SilentlyContinue | Where-Object { $_.Path -and (Split-Path $_.Path) -eq $bin } | ForEach-Object { $_.Kill(); $_.WaitForExit(); $_.ProcessName }
}

New-Item -ItemType Directory -Force $bin, $next | Out-Null
if (-not $SkipBuild -and -not $Outside) {
    cargo build --release --manifest-path "$PSScriptRoot\Cargo.toml"
    if ($LASTEXITCODE) { throw 'build failed' }
}

if ($Later) {
    if ((Get-Busy) -eq -1) { throw 'the running Utatane is too old to say who is at work; run install.cmd once from outside it' }
    # Copies, so that work on the source may go on meanwhile.
    foreach ($n in $names) { Copy-Item "$from\$n" "$next\$n" -Force }
    Copy-Item $PSCommandPath "$next\install.ps1" -Force
    $more = if ($test) { " -Root `"$Root`" -Port $Port" }
    Set-Content "$next\update.cmd" "@title Utatane update`r`n@pwsh -NoProfile -File `"$next\install.ps1`" -Outside -WaitMinutes $WaitMinutes$more`r`n@if errorlevel 1 pause"
    Note 'asked for: waits until every agent is at rest'
    # Explorer's child, not ours: it outlives the session that asked.
    explorer.exe "$next\update.cmd"
    exit 0
}

if ($Outside) {
    $only = [Threading.Mutex]::new($false, "utatane-update-$Port")
    # The one already waiting takes the newer files.
    try { if (-not $only.WaitOne(0)) { Note 'one is waiting already'; exit 0 } } catch [Threading.AbandonedMutexException] { }
    $end = (Get-Date).AddMinutes($WaitMinutes); $calm = 0; $told = ''
    while ($calm -lt 3) {
        if ((Get-Date) -gt $end) { Note "gave up: agents were at work for $WaitMinutes minutes. Nothing changed"; exit 1 }
        $n = Get-Busy
        $calm = if ($n) { 0 } else { $calm + 1 }
        # Which and why, by number and never by title.
        $why = if ($n) { try { [Text.Encoding]::UTF8.GetString((Invoke-WebRequest "http://127.0.0.1:$Port/busy?why" -TimeoutSec 3).RawContentStream.ToArray()) } catch { "$n" } }
        if ($why -and $why -ne $told) { $told = $why; Note "waiting for: $why" }
        Start-Sleep 4
    }
}

if (Test-Path "$Root\sessions.json") { Copy-Item "$Root\sessions.json" "$Root\sessions.before.json" -Force }
$ran = @(Stop-Core)
try {
    foreach ($n in $names) {
        if (Test-Path "$bin\$n") { Move-Item "$bin\$n" "$bin\$n.old" -Force }
        Copy-Item "$from\$n" "$bin\$n"
    }
    if (-not (Start-Core)) { throw 'the new one did not start; see log.txt' }
}
catch {
    Note "failed: $_"
    Stop-Core | Out-Null
    foreach ($n in $names) { if (Test-Path "$bin\$n.old") { Copy-Item "$bin\$n.old" "$bin\$n" -Force } }
    Note $(if (Start-Core) { 'the one before is running again' } else { 'the one before did not start either' })
    exit 1
}
if (-not $test) {
    $lnk = (New-Object -ComObject WScript.Shell).CreateShortcut("$([Environment]::GetFolderPath('Programs'))\Utatane.lnk")
    $lnk.TargetPath = "$bin\utatane-window.exe"
    $lnk.IconLocation = "$bin\utatane-window.exe,0"
    $lnk.Description = '待っているAIを、話を覚えたままうたた寝させる'
    $lnk.Save()
    Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' 'utatane' "`"$bin\utatane.exe`""
    if ($ran -contains 'utatane-window') { explorer.exe "$bin\utatane-window.exe" }
}
Note 'done: utatane is running'
if ($Outside) { Start-Sleep 3 }
