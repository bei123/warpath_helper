$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$DestDir = Join-Path $Root ".deps\rapidocr_onnxruntime\models"
$Dest = Join-Path $DestDir "ch_PP-OCRv3_rec_infer.onnx"
$ExpectedHash = "897A3EDEDB38FEE0DAE2C1CCEE38241F37DF202C9509E3ABCA02E9217C5EE615"
$ExpectedSize = 10690752
$Url = "https://huggingface.co/SWHL/RapidOCR/resolve/main/PP-OCRv3/ch_PP-OCRv3_rec_infer.onnx"

function Test-OcrModel([string]$Path) {
    if (-not (Test-Path $Path)) { return $false }
    $item = Get-Item $Path
    if ($item.Length -ne $ExpectedSize) { return $false }
    return ((Get-FileHash $Path -Algorithm SHA256).Hash -eq $ExpectedHash)
}

if (Test-OcrModel $Dest) {
    Write-Host "OCR model already present: $Dest"
    exit 0
}

New-Item -ItemType Directory -Path $DestDir -Force | Out-Null
$Temp = "$Dest.download"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$ok = $false
for ($attempt = 1; $attempt -le 3; $attempt++) {
    try {
        Write-Host "Downloading OCR model (attempt $attempt)..."
        if (Test-Path $Temp) { Remove-Item $Temp -Force }
        Invoke-WebRequest -Uri $Url -OutFile $Temp -MaximumRedirection 5
        if (-not (Test-OcrModel $Temp)) {
            $size = if (Test-Path $Temp) { (Get-Item $Temp).Length } else { 0 }
            $hash = if (Test-Path $Temp) { (Get-FileHash $Temp -Algorithm SHA256).Hash } else { "" }
            throw "OCR model hash/size mismatch: size=$size hash=$hash"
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

if (-not $ok) { throw "Failed to fetch OCR model" }
Write-Host "OCR model saved to $Dest"
exit 0
