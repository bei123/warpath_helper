$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$DestDir = Join-Path $Root "models"
$Dest = Join-Path $DestDir "PP-OCRv6_rec_small.onnx"
$Dict = Join-Path $Root "assets\ppocrv6_dict.txt"
$ExpectedHash = "6F327246B50388F3C176AE304BD95767EA6DC0C9AE92153EF8CBE210B3C14884"
$ExpectedSize = 21234383
$ExpectedDictHash = "B5F2BFE2BDD9448429E3E82B51C789775D9B42F2403D082B00662EB77E401C5D"
$ExpectedDictSize = 74947
$Url = "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/rec/PP-OCRv6_rec_small.onnx"
$DictUrl = "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/paddle/PP-OCRv6/rec/PP-OCRv6_rec_small/ppocrv6_dict.txt"

function Test-FileHash([string]$Path, [int64]$Size, [string]$Hash) {
    if (-not (Test-Path $Path)) { return $false }
    $item = Get-Item $Path
    if ($item.Length -ne $Size) { return $false }
    return ((Get-FileHash $Path -Algorithm SHA256).Hash -eq $Hash)
}

function Get-VerifiedFile([string]$Url, [string]$Dest, [int64]$Size, [string]$Hash, [string]$Label) {
    if (Test-FileHash $Dest $Size $Hash) {
        Write-Host "$Label already present: $Dest"
        return
    }
    $parent = Split-Path -Parent $Dest
    New-Item -ItemType Directory -Path $parent -Force | Out-Null
    $Temp = "$Dest.download"
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $ok = $false
    for ($attempt = 1; $attempt -le 3; $attempt++) {
        try {
            Write-Host "Downloading $Label (attempt $attempt)..."
            if (Test-Path $Temp) { Remove-Item $Temp -Force }
            Invoke-WebRequest -Uri $Url -OutFile $Temp -MaximumRedirection 5
            if (-not (Test-FileHash $Temp $Size $Hash)) {
                $actualSize = if (Test-Path $Temp) { (Get-Item $Temp).Length } else { 0 }
                $actualHash = if (Test-Path $Temp) { (Get-FileHash $Temp -Algorithm SHA256).Hash } else { "" }
                throw "$Label hash/size mismatch: size=$actualSize hash=$actualHash"
            }
            Move-Item $Temp $Dest -Force
            $ok = $true
            break
        } catch {
            Write-Host "Download failed: $($_.Exception.Message)"
            if ($attempt -eq 3) { throw }
            Start-Sleep -Seconds (5 * $attempt)
        }
    }
    if (-not $ok) { throw "Failed to fetch $Label" }
    Write-Host "$Label saved to $Dest"
}

Get-VerifiedFile $Url $Dest $ExpectedSize $ExpectedHash "OCR model"
Get-VerifiedFile $DictUrl $Dict $ExpectedDictSize $ExpectedDictHash "OCR dictionary"
exit 0
