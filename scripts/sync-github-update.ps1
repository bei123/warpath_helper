param(
    [string]$OutDir = "",
    [string]$Repo = "bei123/warpath_helper"
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
if (-not $OutDir) {
    $OutDir = Join-Path $Root "dist\update-site"
}

function Compare-AppVersion([string]$Left, [string]$Right) {
    $a = @($Left -split '[^0-9]+' | Where-Object { $_ } | ForEach-Object { [int]$_ })
    $b = @($Right -split '[^0-9]+' | Where-Object { $_ } | ForEach-Object { [int]$_ })
    $n = [Math]::Max($a.Count, $b.Count)
    for ($i = 0; $i -lt $n; $i++) {
        $x = if ($i -lt $a.Count) { $a[$i] } else { 0 }
        $y = if ($i -lt $b.Count) { $b[$i] } else { 0 }
        if ($x -ne $y) { return $x.CompareTo($y) }
    }
    return 0
}

function Get-LocalVersion([string]$Dir) {
    $manifestPath = Join-Path $Dir "latest.json"
    if (-not (Test-Path $manifestPath)) { return "" }
    try {
        $row = Get-Content $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
        return [string]$row.version
    } catch {
        return ""
    }
}

New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
$localVersion = Get-LocalVersion $OutDir

$api = "https://api.github.com/repos/$Repo/releases/latest"
$jsonPath = Join-Path $env:TEMP "warpath_helper_github_latest.json"
curl.exe -sS -L -A "warpath_helper" -H "Accept: application/vnd.github+json" -o $jsonPath $api
if ($LASTEXITCODE -ne 0) { throw "GitHub latest release request failed" }
$release = Get-Content $jsonPath -Raw -Encoding UTF8 | ConvertFrom-Json
$version = ([string]$release.tag_name).Trim() -replace '^v', ''
if (-not $version) { throw "GitHub latest release has no version" }

$setup = $release.assets | Where-Object { $_.name -like "*Setup*.exe" } | Select-Object -First 1
if (-not $setup) { throw "GitHub release $version has no Setup exe" }

if ($localVersion -and (Compare-AppVersion $version $localVersion) -le 0) {
    Write-Host "GitHub $version is not newer than local $localVersion, keep current package"
    return
}

$setupName = [string]$setup.name
$downloadUrl = [string]$setup.browser_download_url
$expectedSize = [int64]$setup.size
$digest = ([string]$setup.digest).Trim().ToLowerInvariant()
if ($digest.StartsWith("sha256:")) { $digest = $digest.Substring(7) }

$tempSetup = Join-Path $env:TEMP $setupName
curl.exe -sS -L -A "warpath_helper" -o $tempSetup $downloadUrl
if ($LASTEXITCODE -ne 0) { throw "GitHub installer download failed" }
$info = Get-Item $tempSetup
if ($expectedSize -gt 0 -and $info.Length -ne $expectedSize) {
    throw "GitHub installer size mismatch: $($info.Length) != $expectedSize"
}
$sha = (Get-FileHash $tempSetup -Algorithm SHA256).Hash.ToLowerInvariant()
if ($digest -and $sha -ne $digest) {
    throw "GitHub installer hash mismatch"
}

$destSetup = Join-Path $OutDir $setupName
Copy-Item $tempSetup $destSetup -Force
$notes = ([string]$release.body).Trim()
if (-not $notes) { $notes = "战火勋章助手 $version" }
$manifest = @{
    version = $version
    notes = $notes
    sha256 = $sha
    size = $info.Length
    file = $setupName
} | ConvertTo-Json -Compress
$manifestPath = Join-Path $OutDir "latest.json"
[System.IO.File]::WriteAllText($manifestPath, $manifest, [System.Text.UTF8Encoding]::new($false))

Get-ChildItem $OutDir -Filter "warpath_helper-Setup-*.exe" | Where-Object { $_.Name -ne $setupName } | Remove-Item -Force
Remove-Item $tempSetup -Force -ErrorAction SilentlyContinue
Write-Host "Synced GitHub $version to $OutDir"
Write-Host "sha256=$sha size=$($info.Length)"
