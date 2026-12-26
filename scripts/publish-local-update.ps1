param(
    [string]$Version = "",
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
if (-not $Version) {
    if ($env:APP_VERSION) { $Version = $env:APP_VERSION } else { $Version = "1.2.6" }
}
if (-not $OutDir) {
    $OutDir = Join-Path $Root "dist\update-site"
}

$SetupName = "warpath_helper-Setup-$Version.exe"
$Setup = Join-Path $Root "dist\$SetupName"
if (-not (Test-Path $Setup)) { throw "installer not found: $Setup" }

New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
Copy-Item $Setup (Join-Path $OutDir $SetupName) -Force

$bytes = [System.IO.File]::ReadAllBytes($Setup)
$sha = [System.BitConverter]::ToString([System.Security.Cryptography.SHA256]::Create().ComputeHash($bytes)).Replace("-", "").ToLowerInvariant()
$manifest = @{
    version = $Version
    notes = "战火勋章助手 $Version"
    sha256 = $sha
    size = $bytes.Length
    file = $SetupName
} | ConvertTo-Json -Compress
$manifestPath = Join-Path $OutDir "latest.json"
[System.IO.File]::WriteAllText($manifestPath, $manifest, [System.Text.UTF8Encoding]::new($false))
Write-Host "Published local update $Version to $OutDir"
Write-Host "sha256=$sha size=$($bytes.Length)"
