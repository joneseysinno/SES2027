# Move stores SES no longer opens out of the data folder (ADR 0036).
# Nothing is deleted: everything goes to <data>\old\<date>. Run with the
# server stopped. Usage: .\scripts\tidy-old-data.ps1 [-Data D:\SES2027\data]
param([string]$Data = (Join-Path $PSScriptRoot "..\data"))

$Data = (Resolve-Path $Data).Path
if (-not (Test-Path (Join-Path $Data "ledger"))) {
    Write-Error "No ledger folder in $Data; is this the SES data folder?"
    exit 1
}
$dest = Join-Path $Data ("old\" + (Get-Date -Format "yyyy-MM-dd"))
New-Item -ItemType Directory -Force -Path $dest | Out-Null
# graph.redb: the ruvector store before ADR 0004.
# meta, spaces, blocks, sessions: the infinite-db 0.4 layout.
foreach ($name in "graph.redb", "meta", "spaces", "blocks", "sessions") {
    $p = Join-Path $Data $name
    if (Test-Path $p) {
        Move-Item -Path $p -Destination $dest
        Write-Host "moved $name -> $dest"
    }
}
$broken = Join-Path $PSScriptRoot "..\data.broken"
if (Test-Path $broken) {
    Move-Item -Path $broken -Destination (Join-Path $dest "data.broken")
    Write-Host "moved data.broken -> $dest"
}
Write-Host "Done. The live store is $Data\ledger."
