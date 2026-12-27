param(
    [string]$Version = "",
    [switch]$TestOnly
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

$Flutter = (Get-Command flutter -ErrorAction Stop).Source
$UiJob = Start-Job -ArgumentList $Root, $Flutter -ScriptBlock {
    param($Root, $Flutter)
    $ErrorActionPreference = "Stop"
    Set-Location (Join-Path $Root "ui")
    & $Flutter pub get --enforce-lockfile
    if ($LASTEXITCODE) { throw "flutter pub get failed" }
    & $Flutter test --no-pub
    if ($LASTEXITCODE) { throw "flutter test failed" }
    & $Flutter analyze --no-pub
    if ($LASTEXITCODE) { throw "flutter analyze failed" }
}

Push-Location $Root
try {
    cargo test --locked
    $RustExit = $LASTEXITCODE
    Wait-Job $UiJob | Out-Null
    Receive-Job $UiJob -ErrorAction Stop
    if ($UiJob.State -ne 'Completed') { throw "Flutter checks failed" }
    if ($RustExit) { throw "cargo test failed ($RustExit)" }
} finally {
    Pop-Location
    Remove-Job $UiJob -Force
}
if ($TestOnly) { return }

& (Join-Path $Root "package.ps1")
if (-not $?) { throw "package.ps1 failed" }

$DistRoot = Join-Path $Root "dist"
$Names = @("warpath_helper-Setup-$Version.exe", "warpath_helper-$Version-windows-x64.zip")
$Lines = foreach ($Name in $Names) {
    $File = Get-Item -LiteralPath (Join-Path $DistRoot $Name) -ErrorAction Stop
    if ($File.PSIsContainer -or !$File.Length) { throw "Invalid artifact: $Name" }
    $Hash = (Get-FileHash -LiteralPath $File.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$Hash *$Name"
}
# GNU sha256sum format: LF, no BOM, relative names in deterministic order.
[IO.File]::WriteAllText((Join-Path $DistRoot "SHA256SUMS.txt"), ($Lines -join "`n") + "`n", [Text.Encoding]::ASCII)
$Lines
