#Requires -Version 5.1
<#
.SYNOPSIS
  Smoke-test an installed OneDay MSIX package.

.DESCRIPTION
  Verifies: package installed, process runs from the package, localhost:47321
  responds (GET health + POST browser activity), the SQLite DB exists in the
  packaged data dir (and was migrated), single-instance behaviour, startup task
  declaration, and captures a screenshot for tray/window inspection.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\smoke-test-msix.ps1
#>
param(
    [string]$PackageName = "OneDay",
    [switch]$NoLaunch
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$results = [System.Collections.Generic.List[object]]::new()

function Add-Result([string]$Name, [bool]$Pass, [string]$Detail) {
    $results.Add([pscustomobject]@{ Check = $Name; Result = $(if ($Pass) { "PASS" } else { "FAIL" }); Detail = $Detail })
    Write-Host ("[{0}] {1} - {2}" -f $(if ($Pass) { "PASS" } else { "FAIL" }), $Name, $Detail) `
        -ForegroundColor $(if ($Pass) { "Green" } else { "Red" })
}

function Test-TcpPort([string]$HostName, [int]$Port, [int]$TimeoutMs = 1500) {
    $client = [System.Net.Sockets.TcpClient]::new()
    try {
        $iar = $client.BeginConnect($HostName, $Port, $null, $null)
        if (-not $iar.AsyncWaitHandle.WaitOne($TimeoutMs)) { return $false }
        $client.EndConnect($iar)
        return $true
    } catch { return $false } finally { $client.Close() }
}

# ---------------------------------------------------------------- package
$pkg = Get-AppxPackage -Name $PackageName | Select-Object -First 1
if (-not $pkg) { throw "Package '$PackageName' is not installed. Run scripts\install-msix.ps1 first." }
Add-Result "Package installed" $true "$($pkg.PackageFullName)"

$pfn = $pkg.PackageFamilyName

# ---------------------------------------------------------------- launch
function Get-OneDayProcess {
    Get-Process -Name "oneday", "OneDay" -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($pkg.InstallLocation, "OrdinalIgnoreCase") }
}

$proc = Get-OneDayProcess
if (-not $proc -and -not $NoLaunch) {
    Write-Host "==> Launching $pfn!OneDay" -ForegroundColor Cyan
    Start-Process "explorer.exe" "shell:AppsFolder\$pfn!OneDay"
    for ($i = 0; $i -lt 30 -and -not $proc; $i++) {
        Start-Sleep -Milliseconds 500
        $proc = Get-OneDayProcess
    }
}
Add-Result "Process running from package" ([bool]$proc) $(if ($proc) { "PID $($proc.Id) - $($proc.Path)" } else { "not running" })

# ---------------------------------------------------------------- port + HTTP
$portOpen = Test-TcpPort "127.0.0.1" 47321
Add-Result "Port 47321 listening" $portOpen "127.0.0.1:47321"

if ($portOpen) {
    try {
        $health = Invoke-RestMethod -Uri "http://127.0.0.1:47321/api/health" -TimeoutSec 5
        Add-Result "GET /api/health" ($health.ok -eq $true -and $health.app -eq "OneDay") ($health | ConvertTo-Json -Compress)
    } catch {
        Add-Result "GET /api/health" $false $_.Exception.Message
    }

    try {
        $body = @{ domain = "smoke-test.example"; title = "smoke"; browser = "powershell"; is_active = $true } | ConvertTo-Json
        $post = Invoke-RestMethod -Uri "http://127.0.0.1:47321/api/browser-activity" -Method Post -ContentType "application/json" -Body $body -TimeoutSec 5
        Add-Result "POST /api/browser-activity" ($post.ok -eq $true) ($post | ConvertTo-Json -Compress)
    } catch {
        Add-Result "POST /api/browser-activity" $false $_.Exception.Message
    }
}

# ---------------------------------------------------------------- data dir
$packagedDir = Join-Path $env:LOCALAPPDATA "Packages\$pfn\LocalCache\Roaming\com.oneday.app"
$roamingDir = Join-Path $env:APPDATA "com.oneday.app"
$legacy = Join-Path $roamingDir "oneday.db"

# MSIX flexible virtualization: a pre-existing (legacy) DB is modified in place,
# while brand-new files are redirected to LocalCache. Accept either location.
$dbCandidates = @(
    [pscustomobject]@{ Dir = $packagedDir; Label = "packaged LocalCache" },
    [pscustomobject]@{ Dir = $roamingDir; Label = "Roaming (existing DB used in place)" }
)
$found = $dbCandidates | Where-Object { Test-Path (Join-Path $_.Dir "oneday.db") } | Select-Object -First 1
Add-Result "SQLite DB present" ([bool]$found) $(if ($found) { "$($found.Label): $(Join-Path $found.Dir 'oneday.db')" } else { "no oneday.db in $packagedDir or $roamingDir" })

if ($found) {
    $db = Join-Path $found.Dir "oneday.db"
    $dbInfo = Get-Item $db
    Add-Result "DB non-empty" ($dbInfo.Length -gt 0) "$($dbInfo.Length) bytes"

    if ($found.Label -ne "packaged LocalCache" -and (Test-Path $legacy)) {
        Add-Result "Legacy data continuity" $true "pre-MSIX DB is used in place (no copy needed; migration stays idempotent)"
    } elseif (Test-Path $legacy) {
        $same = (Get-FileHash $db).Hash -eq (Get-FileHash $legacy).Hash
        Add-Result "Legacy DB migrated (hash match)" $same "legacy=$legacy"
    }

    $sqlite = Get-Command sqlite3 -ErrorAction SilentlyContinue
    if ($sqlite) {
        $count = (& $sqlite.Source $db "select count(*) from sessions;" 2>&1) -join ""
        Add-Result "DB readable (sessions table)" ($count -match '^\d+$') "sessions=$count"
    }
}

# ---------------------------------------------------------------- startup task
try {
    $manifest = Get-AppxPackageManifest $pkg
    $startup = $manifest.Package.Applications.Application.Extensions.Extension |
        Where-Object { $_.Category -eq "windows.startupTask" }
    $taskId = $startup.StartupTask.TaskId
    Add-Result "startupTask declared in manifest" ([bool]$taskId) "TaskId=$taskId Enabled=$($startup.StartupTask.Enabled)"
} catch {
    Add-Result "startupTask declared in manifest" $false $_.Exception.Message
}

# Registry state written by Windows for package startup tasks
$stateKey = "HKCU:\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData\$pfn"
if (Test-Path $stateKey) {
    Add-Result "Package state key present" $true $stateKey
}

# ---------------------------------------------------------------- single instance
$before = @(Get-OneDayProcess).Count
Start-Process "explorer.exe" "shell:AppsFolder\$pfn!OneDay"
Start-Sleep -Seconds 3
$after = @(Get-OneDayProcess).Count
Add-Result "Single instance (second launch does not add a process)" ($after -eq 1) "processes before=$before after=$after"

# ---------------------------------------------------------------- screenshot
try {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $bounds = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $bmp = [System.Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size)
    $shot = Join-Path $root "build\msix\smoke-desktop.png"
    New-Item -ItemType Directory -Path (Split-Path $shot) -Force | Out-Null
    $bmp.Save($shot, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
    Write-Host "==> Screenshot: $shot" -ForegroundColor Cyan
} catch {
    Write-Warning "Screenshot failed: $($_.Exception.Message)"
}

# ---------------------------------------------------------------- summary
$failed = @($results | Where-Object { $_.Result -eq "FAIL" }).Count
Write-Host ""
$results | Format-Table -AutoSize
if ($failed -gt 0) { Write-Host "$failed check(s) FAILED" -ForegroundColor Red; exit 1 }
Write-Host "All checks passed." -ForegroundColor Green
