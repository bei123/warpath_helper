param(
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
if (!$Version) { $Version = $env:APP_VERSION }
$Version = (& (Join-Path $PSScriptRoot "release-version.ps1") -Requested $Version).Version
$Setup = Join-Path $Root "dist\warpath_helper-Setup-$Version.exe"
if (-not (Test-Path $Setup)) { throw "installer not found: $Setup" }

$Worker = Join-Path $Root "workers\quiz-bank"
$Stage = Join-Path $env:TEMP "warpath_helper_update_publish"
if (Test-Path $Stage) { Remove-Item $Stage -Recurse -Force }
New-Item -ItemType Directory -Path $Stage | Out-Null

$ChunkSize = 20MB
$bytes = [System.IO.File]::ReadAllBytes($Setup)
$sha = [System.BitConverter]::ToString([System.Security.Cryptography.SHA256]::Create().ComputeHash($bytes)).Replace("-", "").ToLowerInvariant()
$parts = [Math]::Ceiling($bytes.Length / $ChunkSize)
for ($i = 0; $i -lt $parts; $i++) {
    $start = $i * $ChunkSize
    $len = [Math]::Min($ChunkSize, $bytes.Length - $start)
    $part = Join-Path $Stage ("setup-{0}-{1}.bin" -f $Version, $i)
    $slice = New-Object byte[] $len
    [Array]::Copy($bytes, $start, $slice, 0, $len)
    [System.IO.File]::WriteAllBytes($part, $slice)
    Push-Location $Worker
    npx wrangler kv key put "setup:${Version}:$i" --path $part --binding APP_UPDATES --remote
    if ($LASTEXITCODE -ne 0) { throw "upload chunk $i failed" }
    Pop-Location
}

$manifest = @{
    version = $Version
    notes = "战火勋章助手 $Version"
    sha256 = $sha
    size = $bytes.Length
    parts = [int]$parts
} | ConvertTo-Json -Compress
$manifestPath = Join-Path $Stage "latest.json"
[System.IO.File]::WriteAllText($manifestPath, $manifest, [System.Text.UTF8Encoding]::new($false))
Push-Location $Worker
npx wrangler kv key put "latest" --path $manifestPath --binding APP_UPDATES --remote
if ($LASTEXITCODE -ne 0) { throw "upload manifest failed" }
Pop-Location
Write-Host "Published $Version parts=$parts size=$($bytes.Length) sha256=$sha"
