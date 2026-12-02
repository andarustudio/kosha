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
Push-Location $ProjectRoot
try {
    Write-Host "Running unit tests..." -ForegroundColor Cyan
    cargo test
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "Building release binary..." -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $BuiltExe = Join-Path $ProjectRoot "target\release\Kosha.exe"
    $OutExe = Join-Path $ProjectRoot "Kosha.exe"
    Copy-Item -Path $BuiltExe -Destination $OutExe -Force

    Write-Host "Build succeeded: $OutExe" -ForegroundColor Green
} finally {
    Pop-Location
}
