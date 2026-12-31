param(
    [string]$Destination = (Join-Path (Split-Path -Parent $PSScriptRoot) "models")
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Destination | Out-Null

$files = @(
    @{ Name = "lvdou-89kb.lvd"; Url = "https://raw.githubusercontent.com/di404/lvdou-tts/main/models/lvdou-89kb.lvd" },
    @{ Name = "g2p.zg2u"; Url = "https://raw.githubusercontent.com/di404/lvdou-tts/main/web/models/g2p.zg2u" }
)

foreach ($file in $files) {
    $target = Join-Path $Destination $file.Name
    if (Test-Path $target) {
        Write-Host "已存在: $target"
        continue
    }
    Write-Host "下载 $($file.Url)"
    Invoke-WebRequest -Uri $file.Url -OutFile $target
    Write-Host "已下载: $target"
}

Write-Host "模型位于 $Destination"
