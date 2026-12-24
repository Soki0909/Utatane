# The updater, on a copy of its own: installs, waits outside for its turn, and brings
# the one before back when the new one does not start. Needs a release build.
$ErrorActionPreference = 'Stop'
$root = Join-Path ([IO.Path]::GetTempPath()) "utatane-install-$PID"; $port = 18821; $bad = 0
$me = Join-Path $PSScriptRoot '../install.ps1' | Resolve-Path
function Check($what, $ok) { Write-Host $(if ($ok) { 'PASS' } else { 'FAIL' }) $what; if (-not $ok) { $script:bad++ } }
function Core { Get-Process utatane -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq "$root\bin\utatane.exe" } }
function Said($t, $s) { foreach ($i in 1..($s * 2)) { if ((Get-Content "$root\update.txt" -Raw -ErrorAction SilentlyContinue) -match $t) { return $true }; Start-Sleep -Milliseconds 500 }; $false }
try {
    pwsh -NoProfile -File $me -SkipBuild -Root $root -Port $port | Out-Null
    $first = Core; Check 'it installs and starts' ($LASTEXITCODE -eq 0 -and $first)
    Check 'the core says how many are at work' ((Invoke-WebRequest "http://127.0.0.1:$port/busy").Content -eq '0')
    Check 'but not to a page' ((Invoke-WebRequest "http://127.0.0.1:$port/busy" -Headers @{ Origin = 'http://x' } -SkipHttpErrorCheck).StatusCode -eq 401)
    Clear-Content "$root\update.txt"
    $t = Get-Date; pwsh -NoProfile -File $me -SkipBuild -Later -Root $root -Port $port | Out-Null
    Check 'asking for later returns at once' (((Get-Date) - $t).TotalSeconds -lt 10 -and (Core).Id -eq $first.Id)
    Check 'and a window outside does it' ((Said 'done:' 60) -and (Core).Id -ne $first.Id)
    Start-Sleep 5; Clear-Content "$root\update.txt"
    Set-Content "$root\next\utatane.exe" 'broken'; $was = (Get-Item "$root\bin\utatane.exe").Length
    pwsh -NoProfile -File $me -Outside -Root $root -Port $port | Out-Null
    Check 'a broken one is taken back' ($LASTEXITCODE -eq 1 -and (Core) -and (Get-Item "$root\bin\utatane.exe").Length -eq $was)
    Get-Content "$root\update.txt"
}
finally { Core | ForEach-Object { $_.Kill(); $_.WaitForExit() }; Remove-Item $root -Recurse -Force -ErrorAction SilentlyContinue }
exit $bad
