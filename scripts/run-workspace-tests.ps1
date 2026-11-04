[CmdletBinding()]
param([string]$VaultRoot)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (!$VaultRoot) { $VaultRoot = Join-Path $root 'vault' }
$VaultRoot = [IO.Path]::GetFullPath($VaultRoot)
$env:CARGO_HOME = Join-Path $VaultRoot 'runtimes/rust/cargo'
$env:RUSTUP_HOME = Join-Path $VaultRoot 'runtimes/rust/rustup'
$cargoBin = Join-Path $env:CARGO_HOME 'bin'
$nativeBin = Join-Path $VaultRoot 'toolchains/msys2/ucrt64/bin'
$env:PATH = "$cargoBin;$nativeBin;$($env:PATH)"
$cargoExe = Join-Path $cargoBin 'cargo.exe'
if (!(Test-Path -LiteralPath $cargoExe -PathType Leaf)) {
    throw 'Managed Cargo is unavailable. Select an existing -VaultRoot; this runner never installs dependencies.'
}
Write-Host "Running all workspace unit tests..." -ForegroundColor Cyan
Push-Location -LiteralPath $root
try {
    & $cargoExe test --offline --locked --workspace
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo workspace tests failed with exit code $LASTEXITCODE"
    }
} finally {
    Pop-Location
}
Write-Host "All workspace unit tests passed cleanly." -ForegroundColor Green
