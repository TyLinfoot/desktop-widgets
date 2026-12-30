# Builds dist\ with the portable .exe, the installer and their checksums.
# Needs Rust and NSIS (https://nsis.sourceforge.io). Works in PowerShell 5.1 and later.
param([string]$MakeNsis)

$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)

if (-not $MakeNsis) {
    $onPath = Get-Command makensis -ErrorAction SilentlyContinue
    $MakeNsis = if ($onPath) { $onPath.Source } else { "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
}
if (-not (Test-Path $MakeNsis)) { throw 'NSIS was not found. Install it, or pass -MakeNsis <path to makensis.exe>.' }

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
# Keep the name of whoever builds it out of the .exe, where file paths would otherwise show it.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$flags = '-Ctarget-feature=+crt-static', "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$PWD=."
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
cargo build --release --locked
$built = $LASTEXITCODE
Remove-Item Env:CARGO_ENCODED_RUSTFLAGS
if ($built) { throw 'Build failed' }

New-Item -ItemType Directory -Force dist | Out-Null
Remove-Item dist\DesktopWidgets-*, dist\SHA256SUMS.txt -ErrorAction SilentlyContinue
Copy-Item target\release\DesktopWidgets.exe "dist\DesktopWidgets-$version-portable.exe"
$exe = (Resolve-Path target\release\DesktopWidgets.exe).Path
& $MakeNsis /V2 "/DVERSION=$version" "/DEXE=$exe" installer\setup.nsi
if ($LASTEXITCODE) { throw 'Installer failed' }

Get-ChildItem "dist\DesktopWidgets-$version-*.exe" | Get-FileHash -Algorithm SHA256 |
    ForEach-Object { "$($_.Hash.ToLower())  $(Split-Path $_.Path -Leaf)" } |
    Set-Content -Encoding ascii dist\SHA256SUMS.txt
Get-ChildItem dist | Select-Object Name, Length
