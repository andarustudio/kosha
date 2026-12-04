param(
    [switch]$CleanTarget
)

$ErrorActionPreference = "Stop"

$CargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
$WinGetLinks = Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Links"
$MinGwBin = Get-ChildItem (Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages\BrechtSanders.WinLibs*") -Directory -ErrorAction SilentlyContinue |
    ForEach-Object { Join-Path $_.FullName "mingw64\bin" } |
    Where-Object { Test-Path $_ } |
    Select-Object -First 1
if ($MinGwBin) {
    $env:Path = "$MinGwBin;$env:Path"
}
if (Test-Path $WinGetLinks) {
    $env:Path = "$WinGetLinks;$env:Path"
}
if (Test-Path $CargoBin) {
    $env:Path = "$CargoBin;$env:Path"
}

$ProjectRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$CargoTomlPath = Join-Path $ProjectRoot "Cargo.toml"
$CargoText = Get-Content -Path $CargoTomlPath -Raw
$PkgMatch = [regex]::Match($CargoText, '(?ms)^\[package\]\s*(.*?)(?=^\[|\z)')
if (-not $PkgMatch.Success) {
    throw "Gagal menemukan bagian [package] pada Cargo.toml"
}
$VerMatch = [regex]::Match($PkgMatch.Groups[1].Value, '(?m)^\s*version\s*=\s*"([^"]+)"')
if (-not $VerMatch.Success) {
    throw "Gagal membaca versi dari Cargo.toml"
}
$Version = $VerMatch.Groups[1].Value.Trim()

function Remove-TempArtifacts {
    param([string]$RootDir)

    foreach ($name in @(".kosha_write_probe", "kosha-config.json.tmp", "config.json.tmp")) {
        $p = Join-Path $RootDir $name
        if (Test-Path -LiteralPath $p) {
            Remove-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue
        }
    }

    Get-ChildItem -Path $RootDir -File -Force -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -like "*.tmp" -or $_.Name -like "*.tmp.*" -or $_.Extension -eq ".pdb" } |
        Remove-Item -Force -ErrorAction SilentlyContinue

    $TargetTmp = Join-Path $RootDir "target\tmp"
    if (Test-Path -LiteralPath $TargetTmp) {
        Remove-Item -LiteralPath $TargetTmp -Recurse -Force -ErrorAction SilentlyContinue
    }

    foreach ($sub in @("target\debug", "target\release")) {
        $subPath = Join-Path $RootDir $sub
        if (Test-Path -LiteralPath $subPath) {
            Get-ChildItem -Path $subPath -Filter "*.pdb" -File -Force -ErrorAction SilentlyContinue |
                Remove-Item -Force -ErrorAction SilentlyContinue
        }
    }

    Get-ChildItem -Path $env:TEMP -Force -ErrorAction SilentlyContinue |
        Where-Object {
            $_.Name -like "kosha_*"
        } |
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
}

Push-Location $ProjectRoot
try {
    Write-Host "Running unit tests (v$Version)..." -ForegroundColor Cyan
    cargo test
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "Building release binary (v$Version)..." -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $BuiltExe = Join-Path $ProjectRoot "target\release\Kosha.exe"
    $OutExeName = "Kosha v$Version.exe"
    $OutExe = Join-Path $ProjectRoot $OutExeName

    # Hapus executable lama (Kosha.exe / Kosha v*.exe) agar hanya versi terbaru yang tersisa
    Get-ChildItem -Path $ProjectRoot -File -ErrorAction SilentlyContinue |
        Where-Object { ($_.Name -eq "Kosha.exe" -or $_.Name -like "Kosha v*.exe") -and $_.FullName -ne $OutExe } |
        ForEach-Object { Remove-Item -Path $_.FullName -Force -ErrorAction SilentlyContinue }

    Copy-Item -Path $BuiltExe -Destination $OutExe -Force

    if ($CleanTarget) {
        Write-Host "Cleaning full target build cache..." -ForegroundColor Cyan
        cargo clean
    }

    Write-Host "Build succeeded: $OutExe" -ForegroundColor Green
} finally {
    Remove-TempArtifacts -RootDir $ProjectRoot
    Pop-Location
}
