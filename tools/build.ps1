param([switch]$SkipStudio)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
Push-Location $projectRoot
try {
    if (-not (Test-Path -LiteralPath 'assets\ocr\RapidOCR-json.exe')) { & "$PSScriptRoot\setup_ocr.ps1" }
    if (-not $SkipStudio) {
        & python "$PSScriptRoot\build_studio.py"
        if ($LASTEXITCODE -ne 0) { throw 'Studio build failed.' }
    }
    & cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    New-Item -ItemType Directory -Path 'dist' -Force | Out-Null
    Copy-Item -LiteralPath 'target\release\gk-shot.exe' -Destination 'dist\GK-Shot.exe'
    Copy-Item -LiteralPath 'README.md','LICENSE' -Destination 'dist'
    Copy-Item -LiteralPath 'assets\ocr' -Destination 'dist' -Recurse -Force
    Copy-Item -LiteralPath 'docs' -Destination 'dist' -Recurse -Force
    if (-not (Test-Path -LiteralPath 'dist\studio\GK-Shot Studio.exe')) {
        Write-Warning 'Studio is not bundled. Run without -SkipStudio to build the complete application.'
    }
    Write-Output 'Built dist\GK-Shot.exe with its offline OCR engine and available Studio package.'
} finally { Pop-Location }
