# Makes target\utatane-<version>-windows-x64.zip, to hand to others: both programs and
# every notice their licences ask for. Runs here and in .github/workflows/release.yml.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$triple = 'x86_64-pc-windows-msvc'
$out = "$root\target\pack"
Push-Location $root
try {
    $meta = cargo metadata --format-version 1 --locked --filter-platform $triple | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'cargo metadata failed' }
    $cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
    # The C runtime goes inside, for not every PC has it. Paths of this PC, with the
    # user's name in them, stay out.
    $env:CARGO_ENCODED_RUSTFLAGS = '-Ctarget-feature=+crt-static', "--remap-path-prefix=$cargo=cargo", "--remap-path-prefix=$root=utatane" -join [char]0x1f
    cargo build --release --locked --target $triple --target-dir $out
    if ($LASTEXITCODE) { throw 'build failed' }

    $version = ($meta.packages | Where-Object name -EQ 'utatane').version
    $name = "utatane-$version-windows-x64"
    $dir = "$out\$name"
    if (Test-Path $dir) { Remove-Item $dir -Recurse }
    New-Item -ItemType Directory $dir | Out-Null
    foreach ($n in 'utatane.exe', 'utatane-window.exe') {
        $exe = "$out\$triple\release\$n"
        $text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($exe))
        if ($text.Contains($HOME, 'OrdinalIgnoreCase') -or $text.Contains($root, 'OrdinalIgnoreCase')) { throw "$n names a folder of this PC" }
        if ($text -match '(?i)vcruntime\d+\S*\.dll') { throw "$n needs $($Matches[0])" }
        Copy-Item $exe $dir
    }

    $where = @{}
    $meta.packages | ForEach-Object { $where["$($_.name) v$($_.version)"] = $_ }
    $used = cargo tree --locked -e normal --target $triple --prefix none -f '{p}' | ForEach-Object { ($_ -split ' ')[0..1] -join ' ' } | Sort-Object -Unique
    if ($LASTEXITCODE) { throw 'cargo tree failed' }
    $notes = foreach ($k in $used) {
        $p = $where[$k]
        if (-not $p) { throw "$k is unknown" }
        if ($p.name -eq 'utatane') { continue }
        $files = Get-ChildItem (Split-Path $p.manifest_path) -File | Where-Object Name -Match 'licen[sc]e|copying|notice|copyright'
        # These carry none; licenses\webview2-com.txt has it.
        if (-not $files -and $p.name -notlike 'webview2-com*') { throw "$k has no licence file" }
        "$('=' * 78)`n$k  ($($p.license))`n$($p.repository)`n"
        $files | ForEach-Object { "--- $($_.Name)`n$((Get-Content $_ -Raw).Trim())`n" }
    }
    $ours = Get-Item "$root\assets\LICENSE.xterm", "$root\licenses\*" | ForEach-Object { "$('=' * 78)`n$(if ($_.Name -eq 'LICENSE.xterm') { "xterm.js and addon-fit`n`n" })$((Get-Content $_ -Raw).Trim())`n" }
    Set-Content "$dir\THIRD-PARTY.txt" (@($ours) + @($notes) -join "`n")
    Copy-Item "$(rustc --print sysroot)\share\doc\rust\COPYRIGHT-library.html" "$dir\THIRD-PARTY-rust-library.html"
    Copy-Item "$root\LICENSE" "$dir\LICENSE.txt"
    Copy-Item "$PSScriptRoot\pack-readme.txt" "$dir\はじめに.txt"

    $zip = "$root\target\$name.zip"
    Compress-Archive $dir $zip -Force
    Write-Host "$zip  $((Get-FileHash $zip).Hash)"
}
finally { Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue; Pop-Location }
