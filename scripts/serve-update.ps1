param(
    [int]$Port = 8787,
    [string]$RootDir = "",
    [int]$SyncSeconds = 300
)

$ErrorActionPreference = "Stop"
$Repo = Split-Path -Parent $PSScriptRoot
if (-not $RootDir) {
    $RootDir = Join-Path $Repo "dist\update-site"
}
New-Item -ItemType Directory -Path $RootDir -Force | Out-Null

$node = Get-Command node -ErrorAction SilentlyContinue
if (-not $node) { throw "Node.js not found" }

$env:PORT = "$Port"
$env:UPDATE_DIR = $RootDir
$env:DATA_DIR = Join-Path $Repo "server\data"
$env:SYNC_SECONDS = "$SyncSeconds"
Write-Host "Starting Node update server on port $Port"
& $node.Source (Join-Path $Repo "server\server.js")
