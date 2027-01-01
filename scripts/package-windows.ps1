param(
    [Parameter(Mandatory = $true)][string]$Target,
    [Parameter(Mandatory = $true)][string]$Name,
    [ValidateSet('full', 'minimal')][string]$Variant = 'full'
)

$ErrorActionPreference = 'Stop'

$dirName = if ($Variant -eq 'minimal') { "$Name-minimal" } else { $Name }
$outDir = Join-Path 'dist' $dirName
if (Test-Path -LiteralPath $outDir) {
    Remove-Item -LiteralPath $outDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $outDir, (Join-Path $outDir 'models'), (Join-Path $outDir 'docs') | Out-Null

$binDir = Join-Path "target/$Target/release" ''
if (-not (Test-Path -LiteralPath $binDir)) {
    $binDir = Join-Path 'target/release' ''
}
foreach ($bin in 'lvdou-speech.exe', 'lvdou-speech-core.exe', 'lvdou-speech-server.exe') {
    $source = Join-Path $binDir $bin
    if (-not (Test-Path -LiteralPath $source)) {
        throw "missing binary: $source"
    }
    Copy-Item -LiteralPath $source -Destination $outDir
}

Copy-Item -LiteralPath README.md, LICENSE -Destination $outDir
Copy-Item -LiteralPath 'models/lvdou-89kb.lvd', 'models/g2p.zg2u' -Destination (Join-Path $outDir 'models')
Copy-Item -LiteralPath 'docs/api.md' -Destination (Join-Path $outDir 'docs')

$archive = Join-Path 'dist' "$dirName.zip"
Compress-Archive -Path "$outDir/*" -DestinationPath $archive -Force
Write-Host "packaged: $archive"