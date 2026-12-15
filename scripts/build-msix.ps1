#Requires -Version 5.1
<#
.SYNOPSIS
  Build OneDay as a locally signed MSIX (full-trust desktop app) for testing.

.DESCRIPTION
  1. Builds the frontend + release exe with the Microsoft Store Tauri config.
  2. Stages ONLY the exe, manifest and assets (never target/) into build\msix\layout.
  3. Generates a self-signed dev certificate (devcert.pfx) if missing.
  4. Packages + signs build\msix\OneDay_<version>_x64.msix with winapp.

  No purchased code-signing certificate is needed: the Microsoft Store re-signs
  the package during certification.

.PARAMETER SkipBuild
  Reuse the existing src-tauri\target\release exe (faster iteration).

.PARAMETER Unsigned
  Produce an unsigned MSIX (what Partner Center accepts for submission).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\build-msix.ps1
#>
param(
    [switch]$SkipBuild,
    [switch]$Unsigned
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# winapp is installed as a WindowsApps alias; make sure it is resolvable.
$env:Path += ";$env:LOCALAPPDATA\Microsoft\WindowsApps"
if (-not (Get-Command winapp -ErrorAction SilentlyContinue)) {
    throw "winapp CLI not found. Install it with: winget install Microsoft.WinAppCli"
}
if ($env:WINAPP_CLI_TELEMETRY_OPTOUT -eq $null) { $env:WINAPP_CLI_TELEMETRY_OPTOUT = "1" }

$manifest    = Join-Path $root "Package.appxmanifest"
$layout      = Join-Path $root "build\msix\layout"
$outDir      = Join-Path $root "build\msix"
$cert        = Join-Path $root "devcert.pfx"

if (-not (Test-Path $manifest)) { throw "Missing Package.appxmanifest at $manifest" }

$manifestXml = [xml](Get-Content $manifest -Raw)
$pkgVersion  = $manifestXml.Package.Identity.Version
$outMsix     = Join-Path $outDir "OneDay_${pkgVersion}_x64.msix"

# ---------------------------------------------------------------- 1. build
if (-not $SkipBuild) {
    Write-Host "==> Building frontend + release exe (Store config)" -ForegroundColor Cyan
    # Use the npm script (not `npm run tauri -- ... --config`) because npm
    # swallows the `--config` flag itself.
    npm run tauri:build:store
    if ($LASTEXITCODE -ne 0) { throw "tauri build failed with exit code $LASTEXITCODE" }
}

$releaseCandidates = @(
    (Join-Path $root "target\release"),
    (Join-Path $root "src-tauri\target\release")
)
$exe = $null
foreach ($dir in $releaseCandidates) {
    $exe = @("OneDay.exe", "oneday.exe") |
        ForEach-Object { Join-Path $dir $_ } |
        Where-Object { Test-Path $_ } |
        Select-Object -First 1
    if ($exe) { break }
}
if (-not $exe) { throw "Release exe not found (looked in $($releaseCandidates -join ', ')); run without -SkipBuild first." }
Write-Host "==> Using exe: $exe"

# ---------------------------------------------------------------- 2. stage
Write-Host "==> Staging package layout: $layout" -ForegroundColor Cyan
if (Test-Path $layout) { Remove-Item $layout -Recurse -Force }
New-Item -ItemType Directory -Path $layout -Force | Out-Null

# Tauri embeds frontend assets in the exe, so the exe + manifest + assets is all.
Copy-Item $exe (Join-Path $layout "oneday.exe") -Force
Copy-Item $manifest (Join-Path $layout "Package.appxmanifest") -Force
Copy-Item (Join-Path $root "Assets") (Join-Path $layout "Assets") -Recurse -Force

$sizeMb = [math]::Round((Get-ChildItem $layout -Recurse -File | Measure-Object Length -Sum).Sum / 1MB, 1)
Write-Host "==> Layout size: $sizeMb MB"
if ($sizeMb -gt 250) { throw "Layout unexpectedly large ($sizeMb MB) - did target/ leak in?" }

# ---------------------------------------------------------------- 3. cert
if ($Unsigned) {
    Write-Host "==> Skipping certificate (unsigned package for Store upload)" -ForegroundColor Yellow
} elseif (-not (Test-Path $cert)) {
    Write-Host "==> Generating self-signed dev certificate" -ForegroundColor Cyan
    winapp cert generate --manifest $manifest --output $cert --if-exists Skip --export-cer
    if ($LASTEXITCODE -ne 0) { throw "winapp cert generate failed" }
}

# ---------------------------------------------------------------- 4. pack
New-Item -ItemType Directory -Path $outDir -Force | Out-Null
Write-Host "==> Packaging MSIX" -ForegroundColor Cyan
if ($Unsigned) {
    winapp pack $layout --manifest $manifest --no-sign --output $outMsix
} else {
    winapp pack $layout --manifest $manifest --cert $cert --output $outMsix
}
if ($LASTEXITCODE -ne 0) { throw "winapp pack failed with exit code $LASTEXITCODE" }

Write-Host "==> MSIX: $outMsix" -ForegroundColor Green
Get-Item $outMsix | Select-Object FullName, Length, LastWriteTime
Write-Host "Install it with: powershell -ExecutionPolicy Bypass -File scripts\install-msix.ps1"
