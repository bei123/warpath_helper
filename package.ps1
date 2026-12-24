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
if (-not $Version) { $Version = "1.0.0" }

$Model = Join-Path $Root ".deps\rapidocr_onnxruntime\models\ch_PP-OCRv3_rec_infer.onnx"
if (-not (Test-Path $Model)) {
    Write-Host "OCR model missing, fetching..."
    & (Join-Path $Root "scripts\fetch-ocr-model.ps1")
    if ($LASTEXITCODE -ne 0) { throw "fetch OCR model failed" }
}

Write-Host "Building Rust backend..."
Push-Location $Root
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
Pop-Location

Write-Host "Building Flutter UI..."
Push-Location (Join-Path $Root "ui")
& $Flutter build windows
if ($LASTEXITCODE -ne 0) { throw "flutter build failed" }
Pop-Location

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
Copy-Item (Join-Path $Root ".deps\rapidocr_onnxruntime\models\ch_PP-OCRv3_rec_infer.onnx") (Join-Path $Dist "models") -Force
New-Item -ItemType Directory -Path (Join-Path $Dist "assets") | Out-Null
Copy-Item (Join-Path $Root "assets\ppocr_chars.txt") (Join-Path $Dist "assets") -Force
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

Write-Host "Packaged to $Dist"
Get-ChildItem $Dist | Select-Object Name, Length, Mode

if (-not $Iscc) {
    throw "Inno Setup 6 not found. Install JRSoftware.InnoSetup and rerun package.ps1"
}

Write-Host "Building installer..."
$Iss = Join-Path $Root "installer\warpath_helper.iss"
& $Iscc "/DMyAppVersion=`"$Version`"" $Iss
if ($LASTEXITCODE -ne 0) { throw "installer build failed" }

Get-ChildItem $DistRoot -Filter "*.exe" | Select-Object Name, Length, FullName
