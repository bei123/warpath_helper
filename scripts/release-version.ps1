param([string]$Requested = $env:APP_VERSION)
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$Version = (cargo metadata --no-deps --locked --format-version 1 --manifest-path (Join-Path $Root "Cargo.toml") | ConvertFrom-Json).packages[0].version
if (!$Version -or ($Requested -and $Requested -ne $Version)) {
    throw "Release tag must match Cargo.toml ($Version)"
}
$UiVersion = Get-Content (Join-Path $Root "ui/pubspec.yaml") | Select-String '^version:\s*(\d+\.\d+\.\d+)\+(\d+)\s*$'
if (!$UiVersion -or $UiVersion.Matches[0].Groups[1].Value -ne $Version) {
    throw "ui/pubspec.yaml must match Cargo.toml ($Version)"
}
$BuildNumber = $UiVersion.Matches[0].Groups[2].Value

[pscustomobject]@{ Version = $Version; BuildNumber = $BuildNumber }
