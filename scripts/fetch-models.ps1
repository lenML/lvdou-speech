param(
    [string]$Destination = (Join-Path (Split-Path -Parent $PSScriptRoot) "models")
)

$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path $Destination | Out-Null

$files = @(
    @{
        Name = "lvdou-89kb.lvd"
        Url = "https://raw.githubusercontent.com/di404/lvdou-tts/main/models/lvdou-89kb.lvd"
        Sha256 = "B7D9B5D5DAD1D80B877DC22A794DA64B4A0D1B809B554A6D5DFD866049E1A018"
    },
    @{
        Name = "g2p.zg2u"
        Url = "https://raw.githubusercontent.com/di404/lvdou-tts/main/web/models/g2p.zg2u"
        Sha256 = "59E8220039D0D700EECD64B282F7C0DD949EFDB1FF514EE8667D17DFCC5A1CBB"
    }
)

foreach ($file in $files) {
    $target = Join-Path $Destination $file.Name
    if (Test-Path $target) {
        $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $target).Hash.ToUpperInvariant()
        if ($actual -eq $file.Sha256) {
            Write-Host "已存在且校验通过: $target"
            continue
        }
        Write-Warning "已存在的文件校验不通过，将重新下载: $target"
    }
    Write-Host "下载 $($file.Url)"
    Invoke-WebRequest -Uri $file.Url -OutFile $target
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $target).Hash.ToUpperInvariant()
    if ($actual -ne $file.Sha256) {
        Remove-Item -LiteralPath $target -Force
        throw "SHA-256 校验失败: $target (got $actual)"
    }
    Write-Host "校验通过: $target"
}

Write-Host "模型位于 $Destination。注意：上游模型与 G2P 当前未声明许可证，再分发或商用前请确认授权。"
