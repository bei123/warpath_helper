$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$DistRoot = Join-Path $Root "dist"
$Dist = Join-Path $DistRoot "warpath_helper"
$Flutter = @(
    "D:\sdk\flutter\bin\flutter.bat",
    "$env:LOCALAPPDATA\flutter\bin\flutter.bat",
    "$env:USERPROFILE\flutter\bin\flutter.bat",
    "C:\flutter\bin\flutter.bat",
    "D:\flutter\bin\flutter.bat"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $Flutter) {
    $cmd = Get-Command flutter -ErrorAction SilentlyContinue
    if ($cmd) { $Flutter = $cmd.Source }
}
if (-not $Flutter) { throw "Flutter not found" }
$Iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $Iscc) {
    $isccCmd = Get-Command iscc -ErrorAction SilentlyContinue
    if ($isccCmd) { $Iscc = $isccCmd.Source }
}

$Version = $env:APP_VERSION
if (-not $Version) { $Version = "1.2.4" }
$Version = ($Version -replace '[^0-9A-Za-z._-]', '')
if (-not $Version) { $Version = "1.2.4" }

$Model = Join-Path $Root "models\PP-OCRv6_rec_small.onnx"
$Dict = Join-Path $Root "assets\ppocrv6_dict.txt"
if (-not (Test-Path $Model) -or -not (Test-Path $Dict)) {
    Write-Host "OCR model missing, fetching..."
    & (Join-Path $Root "scripts\fetch-ocr-model.ps1")
    if (-not $?) { throw "fetch OCR model failed" }
}

Write-Host "Building Rust backend..."
Push-Location $Root
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
Pop-Location

Write-Host "Building Flutter UI..."
Push-Location (Join-Path $Root "ui")
& $Flutter build windows --build-name=$Version --build-number=6
if ($LASTEXITCODE -ne 0) { throw "flutter build failed" }
Pop-Location

$Preserve = Join-Path $DistRoot "_preserve"
if (Test-Path $Preserve) {
    Remove-Item $Preserve -Recurse -Force
}
New-Item -ItemType Directory -Path $Preserve | Out-Null
foreach ($name in @("quiz_bank.json", "quiz_misses", "learned", "cake_templates", "cake_config.json", "update_source.txt", "device_id.txt")) {
    $src = Join-Path $Dist $name
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $Preserve $name) -Recurse -Force
    }
}

if (Test-Path $Dist) {
    Remove-Item $Dist -Recurse -Force
}
New-Item -ItemType Directory -Path $Dist | Out-Null

$UiRelease = Join-Path $Root "ui\build\windows\x64\runner\Release"
Copy-Item (Join-Path $UiRelease "*") $Dist -Recurse -Force

Copy-Item (Join-Path $Root "target\release\warpath_helper.exe") $Dist -Force

$DirectML = Join-Path $Root "target\release\DirectML.dll"
if (Test-Path $DirectML) {
    $resolved = (Get-Item $DirectML).Target
    if ($resolved) {
        Copy-Item $resolved (Join-Path $Dist "DirectML.dll") -Force
    } else {
        Copy-Item $DirectML (Join-Path $Dist "DirectML.dll") -Force
    }
}

Copy-Item (Join-Path $Root "samples") (Join-Path $Dist "samples") -Recurse -Force
New-Item -ItemType Directory -Path (Join-Path $Dist "models") | Out-Null
Copy-Item (Join-Path $Root "models\PP-OCRv6_rec_small.onnx") (Join-Path $Dist "models") -Force
New-Item -ItemType Directory -Path (Join-Path $Dist "assets") | Out-Null
Copy-Item (Join-Path $Root "assets\ppocrv6_dict.txt") (Join-Path $Dist "assets") -Force
if (Test-Path (Join-Path $Root "cake_templates")) {
    Copy-Item (Join-Path $Root "cake_templates") (Join-Path $Dist "cake_templates") -Recurse -Force
}
if (Test-Path (Join-Path $Root "cake_config.json")) {
    Copy-Item (Join-Path $Root "cake_config.json") (Join-Path $Dist "cake_config.json") -Force
}
if (Test-Path (Join-Path $Root "learned")) {
    Copy-Item (Join-Path $Root "learned") (Join-Path $Dist "learned") -Recurse -Force
}

$RuntimeDlls = @(
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "msvcp140.dll",
    "msvcp140_1.dll"
)
foreach ($dll in $RuntimeDlls) {
    $src = Join-Path $env:SystemRoot "System32\$dll"
    if (-not (Test-Path $src)) { throw "missing runtime $dll" }
    Copy-Item $src (Join-Path $Dist $dll) -Force
}

foreach ($name in @("quiz_bank.json", "quiz_misses", "learned", "cake_templates", "cake_config.json", "update_source.txt", "device_id.txt")) {
    $src = Join-Path $Preserve $name
    $dest = Join-Path $Dist $name
    if (Test-Path $src) {
        if (Test-Path $dest) {
            Remove-Item $dest -Recurse -Force
        }
        Copy-Item $src $dest -Recurse -Force
    }
}
if (Test-Path $Preserve) {
    Remove-Item $Preserve -Recurse -Force
}
if (-not (Test-Path (Join-Path $Dist "quiz_bank.json")) -and (Test-Path (Join-Path $Root "quiz_bank.json"))) {
    Copy-Item (Join-Path $Root "quiz_bank.json") (Join-Path $Dist "quiz_bank.json") -Force
}
if (-not (Test-Path (Join-Path $Dist "cake_templates")) -and (Test-Path (Join-Path $Root "cake_templates"))) {
    Copy-Item (Join-Path $Root "cake_templates") (Join-Path $Dist "cake_templates") -Recurse -Force
}
if (-not (Test-Path (Join-Path $Dist "cake_config.json")) -and (Test-Path (Join-Path $Root "cake_config.json"))) {
    Copy-Item (Join-Path $Root "cake_config.json") (Join-Path $Dist "cake_config.json") -Force
}
if (-not (Test-Path (Join-Path $Dist "update_source.txt")) -and (Test-Path (Join-Path $Root "update_source.txt"))) {
    Copy-Item (Join-Path $Root "update_source.txt") (Join-Path $Dist "update_source.txt") -Force
}

Set-Content -Path (Join-Path $Dist "version.txt") -Value $Version -Encoding ascii
Write-Host "Packaged to $Dist"
Get-ChildItem $Dist | Select-Object Name, Length, Mode

if ($Iscc) {
    Write-Host "Building installer with $Iscc ..."
    $Iss = Join-Path $Root "installer\warpath_helper.iss"
    & $Iscc "/DMyAppVersion=$Version" $Iss
    if ($LASTEXITCODE -ne 0) { throw "installer build failed" }
    $built = Join-Path $DistRoot "warpath_helper-Setup.exe"
    $setup = Join-Path $DistRoot "warpath_helper-Setup-$Version.exe"
    if (-not (Test-Path $built)) { throw "installer output missing: $built" }
    if (Test-Path $setup) { Remove-Item $setup -Force }
    Move-Item $built $setup -Force
    Get-ChildItem $DistRoot -Filter "*.exe" | Select-Object Name, Length, FullName
} else {
    Write-Host "Inno Setup 6 not found, skipped installer"
}

$Zip = Join-Path $DistRoot "warpath_helper-$Version-windows-x64.zip"
if (Test-Path $Zip) { Remove-Item $Zip -Force }
Compress-Archive -Path $Dist -DestinationPath $Zip -Force
Get-Item $Zip | Select-Object Name, Length, FullName
