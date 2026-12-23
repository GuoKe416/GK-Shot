param([switch]$SkipStudio)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
Push-Location $projectRoot
try {
    $ocrReady = Test-Path -LiteralPath 'assets\ocr\RapidOCR-json.exe'
    foreach ($entry in (Get-Content -LiteralPath 'tools\ocr-extra-models.json' -Raw | ConvertFrom-Json)) {
        $modelPath = Join-Path 'assets\ocr\models' $entry.file
        $ocrReady = $ocrReady -and (Test-Path -LiteralPath $modelPath)
        if ($ocrReady) { $ocrReady = (Get-FileHash -LiteralPath $modelPath -Algorithm SHA256).Hash.ToLowerInvariant() -eq $entry.sha256 }
    }
    if (-not $ocrReady) { & "$PSScriptRoot\setup_ocr.ps1" }

    if (-not $SkipStudio) {
        & python "$PSScriptRoot\build_studio.py"
        if ($LASTEXITCODE -ne 0) { throw 'Studio build failed.' }
    }
    & cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    New-Item -ItemType Directory -Path 'target\windows-x64' -Force | Out-Null
    Copy-Item -LiteralPath 'target\release\gk-shot.exe' -Destination 'target\windows-x64\GK-Shot.exe'
    Copy-Item -LiteralPath 'README.md','LICENSE' -Destination 'target\windows-x64'
    New-Item -ItemType Directory -Path 'target\windows-x64\assets' -Force | Out-Null
    Copy-Item -LiteralPath 'assets\support-alipay.jpg','assets\support-wechat.jpg' -Destination 'target\windows-x64\assets'
    Copy-Item -LiteralPath 'assets\ocr' -Destination 'target\windows-x64' -Recurse -Force
    # The output directory is generated; drop obsolete OCR models when upgrading the bundle.
    Get-ChildItem -LiteralPath 'target\windows-x64\ocr\models' -File | ForEach-Object {
        if (-not (Test-Path -LiteralPath (Join-Path 'assets\ocr\models' $_.Name))) { Remove-Item -LiteralPath $_.FullName }
    }

    Copy-Item -LiteralPath 'docs' -Destination 'target\windows-x64' -Recurse -Force
    if (-not (Test-Path -LiteralPath 'target\windows-x64\studio\GK-Shot Studio.exe')) {
        Write-Warning 'Studio has not been built. Run the full build before packaging.'
    }
    Write-Output 'Built target\windows-x64\GK-Shot.exe with its offline OCR engine and Rust Studio.'
} finally { Pop-Location }
