param(
  [Parameter(Mandatory = $true)][string]$Version
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

if ($Version -notmatch '^\d+\.\d+\.\d+$') {
  throw "Version must be three-part semver, e.g. 0.1.2"
}
$msixVersion = "$Version.0"

function Replace-First([string]$text, [string]$pattern, [string]$replacement, [string]$label) {
  $r = [regex]::new($pattern)
  $m = $r.Match($text)
  if (-not $m.Success) { throw "Pattern not found for $label" }
  return $text.Substring(0, $m.Index) + $r.Replace($m.Value, $replacement) + $text.Substring($m.Index + $m.Length)
}

$pkgPath = Join-Path $root 'package.json'
$pkg = Get-Content $pkgPath -Raw
$pkg = Replace-First $pkg '(?m)^(\s*"version"\s*:\s*")[^"]+(")' ('${1}' + $Version + '${2}') 'package.json version'
Set-Content $pkgPath -Value $pkg -Encoding UTF8

$lockPath = Join-Path $root 'package-lock.json'
$lock = Get-Content $lockPath -Raw
$lock = Replace-First $lock '(?m)^(\s*"version"\s*:\s*")[^"]+(")' ('${1}' + $Version + '${2}') 'package-lock.json root version'
$lock = Replace-First $lock '(?ms)("packages"\s*:\s*\{\s*""\s*:\s*\{.*?"version"\s*:\s*")[^"]+(")' ('${1}' + $Version + '${2}') 'package-lock.json packages."" version'
Set-Content $lockPath -Value $lock -Encoding UTF8

$tauriPath = Join-Path $root 'src-tauri/tauri.conf.json'
$tauri = Get-Content $tauriPath -Raw
$tauri = Replace-First $tauri '(?m)^(\s*"version"\s*:\s*")[^"]+(")' ('${1}' + $Version + '${2}') 'tauri.conf.json version'
Set-Content $tauriPath -Value $tauri -Encoding UTF8

$cargoPath = Join-Path $root 'src-tauri/Cargo.toml'
$cargo = Get-Content $cargoPath -Raw
$cargo = Replace-First $cargo '(?m)^(version\s*=\s*")[^"]+(")' ('${1}' + $Version + '${2}') 'Cargo.toml version'
Set-Content $cargoPath -Value $cargo -Encoding UTF8

$lockCargoPath = Join-Path $root 'Cargo.lock'
$lockCargo = Get-Content $lockCargoPath -Raw
$lockCargo = Replace-First $lockCargo '(?ms)(\[\[package\]\]\r?\nname = "oneday"\r?\nversion = ")[^"]+(")' ('${1}' + $Version + '${2}') 'Cargo.lock oneday version'
Set-Content $lockCargoPath -Value $lockCargo -Encoding UTF8

$manifestPath = Join-Path $root 'Package.appxmanifest'
$manifest = Get-Content $manifestPath -Raw
$manifest = Replace-First $manifest '(Version=")[^"]+(")' ('${1}' + $msixVersion + '${2}') 'Package.appxmanifest Identity Version'
Set-Content $manifestPath -Value $manifest -Encoding UTF8

Write-Host "Bumped to $Version (MSIX $msixVersion)"
Write-Host "Updated: package.json, package-lock.json, src-tauri/tauri.conf.json, src-tauri/Cargo.toml, Cargo.lock, Package.appxmanifest"
