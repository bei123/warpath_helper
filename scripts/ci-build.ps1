param(
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot

if (!$Version -and !$env:APP_VERSION -and $env:GITHUB_REF_TYPE -eq "tag" -and $env:GITHUB_REF_NAME -match "^v(.+)$") {
    $Version = $Matches[1]
}
if (!$Version) { $Version = $env:APP_VERSION }
$Version = (& (Join-Path $PSScriptRoot "release-version.ps1") -Requested $Version).Version
$env:APP_VERSION = $Version
Write-Host "Building version $Version"

& (Join-Path $PSScriptRoot "fetch-ocr-model.ps1")
if (-not $?) { throw "fetch OCR model failed" }

Push-Location $Root
cargo test
if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }
Pop-Location

$Flutter = Get-Command flutter -ErrorAction SilentlyContinue
if (-not $Flutter) { throw "Flutter not found on PATH" }

Push-Location (Join-Path $Root "ui")
& $Flutter.Source pub get
if ($LASTEXITCODE -ne 0) { throw "flutter pub get failed" }
& $Flutter.Source test
if ($LASTEXITCODE -ne 0) { throw "flutter test failed" }
& $Flutter.Source analyze
if ($LASTEXITCODE -ne 0) { throw "flutter analyze failed" }
Pop-Location

& (Join-Path $Root "package.ps1")
if (-not $?) { throw "package.ps1 failed" }

$DistRoot = Join-Path $Root "dist"
$Setup = Join-Path $DistRoot "warpath_helper-Setup-$Version.exe"
if (-not (Test-Path $Setup)) { throw "installer not found: $Setup" }
$Portable = Join-Path $DistRoot "warpath_helper"
$Zip = Join-Path $DistRoot "warpath_helper-$Version-windows-x64.zip"
if (Test-Path $Zip) { Remove-Item $Zip -Force }
Compress-Archive -Path $Portable -DestinationPath $Zip -Force

Write-Host "Artifacts:"
Get-ChildItem $DistRoot -File | Select-Object Name, Length, FullName
