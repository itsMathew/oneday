#Requires -Version 5.1
<#
.SYNOPSIS
  Trust the local dev certificate and install the OneDay MSIX for testing.

.DESCRIPTION
  Imports devcert.cer into the CURRENT USER's Trusted People store (no admin
  required) and installs build\msix\OneDay_*.msix via Add-AppxPackage.

  Windows 11 has sideloading enabled by default. If Add-AppxPackage is blocked
  by policy, an administrator must enable "Sideload apps" / Developer Mode.

.PARAMETER Uninstall
  Remove the installed package and the development certificate.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\install-msix.ps1
  powershell -ExecutionPolicy Bypass -File scripts\install-msix.ps1 -Uninstall
#>
param(
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$packageName = "OneDay"
$certPath = Join-Path $root "devcert.cer"
$msix = Get-ChildItem (Join-Path $root "build\msix") -Filter "OneDay_*.msix" -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1

if ($Uninstall) {
    Get-AppxPackage -Name $packageName | Remove-AppxPackage
    Get-ChildItem Cert:\CurrentUser\TrustedPeople | Where-Object { $_.Subject -like "*CN=OneDay Software*" } |
        Remove-Item -Force
    Write-Host "==> Package and dev certificate removed" -ForegroundColor Green
    return
}

if (-not $msix) { throw "No MSIX found in build\msix. Build it first: scripts\build-msix.ps1" }

if (Test-Path $certPath) {
    # Already-trusted certs are harmless to re-import.
    Import-Certificate -FilePath $certPath -CertStoreLocation Cert:\CurrentUser\TrustedPeople | Out-Null
    Write-Host "==> Dev certificate trusted for current user" -ForegroundColor Cyan
} else {
    Write-Warning "devcert.cer not found; package signature may not be trusted."
}

Write-Host "==> Installing $($msix.FullName)" -ForegroundColor Cyan
Add-AppxPackage -Path $msix.FullName
Get-AppxPackage -Name $packageName | Select-Object Name, Version, PackageFullName, InstallLocation
Write-Host "==> Launch with: explorer shell:AppsFolder\$( (Get-AppxPackage -Name $packageName).PackageFamilyName )!OneDay" -ForegroundColor Green
