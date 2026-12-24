# MirrorBridge — Windows Desktop Build & Launch Helper
param(
    [switch]$Release,
    [switch]$TestOnly
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot

Push-Location "$Root\desktop"
if (-not (Test-Path "node_modules")) {
    npm install
}
npm run build
Pop-Location

Push-Location "$Root\desktop\src-tauri"
cargo test
if ($LASTEXITCODE -ne 0) { Pop-Location; exit $LASTEXITCODE }

if (-not $TestOnly) {
    if ($Release) {
        cargo build --release --features custom-protocol
        Write-Host "Built release binary: $Root\desktop\src-tauri\target\release\mirrorbridge.exe"
    } else {
        cargo build --features custom-protocol
        Write-Host "Built debug binary: $Root\desktop\src-tauri\target\debug\mirrorbridge.exe"
    }
}
Pop-Location
