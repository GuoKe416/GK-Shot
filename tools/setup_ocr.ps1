param()
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
$archive = Join-Path $projectRoot 'target\RapidOCR-json_v0.2.0.7z'
$expected = '7ad9b283d03436c6cd0296723188699299cb4e5cf9140b410c59543aa5793c40'
New-Item -ItemType Directory -Path (Split-Path $archive -Parent) -Force | Out-Null
if (-not (Test-Path -LiteralPath $archive)) {
    $ProgressPreference = 'SilentlyContinue'
    Invoke-WebRequest -Uri 'https://github.com/hiroi-sora/RapidOCR-json/releases/download/v0.2.0/RapidOCR-json_v0.2.0.7z' -OutFile $archive
}
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant() -ne $expected) {
    throw 'OCR archive checksum mismatch. The downloaded file was not installed.'
}
$staging = Join-Path $projectRoot 'target\ocr-package'
New-Item -ItemType Directory -Path $staging -Force | Out-Null
$members = @('RapidOCR-json_v0.2.0/RapidOCR-json.exe')
$models = @('ch_PP-OCRv4_det_infer.onnx','ch_ppocr_mobile_v2.0_cls_infer.onnx')
$members += $models | ForEach-Object { "RapidOCR-json_v0.2.0/models/$_" }
& tar -xf $archive -C $staging @members
if ($LASTEXITCODE -ne 0) { throw 'Cannot extract the OCR archive.' }
$destination = Join-Path $projectRoot 'assets\ocr'
New-Item -ItemType Directory -Path (Join-Path $destination 'models') -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $staging 'RapidOCR-json_v0.2.0\RapidOCR-json.exe') -Destination $destination
foreach ($model in $models) {
    Copy-Item -LiteralPath (Join-Path $staging "RapidOCR-json_v0.2.0\models\$model") -Destination (Join-Path $destination 'models')
}
foreach ($entry in (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'ocr-extra-models.json') -Raw | ConvertFrom-Json)) {
    $modelPath = Join-Path $destination ("models\" + $entry.file)
    if (-not (Test-Path -LiteralPath $modelPath) -or (Get-FileHash -LiteralPath $modelPath -Algorithm SHA256).Hash.ToLowerInvariant() -ne $entry.sha256) {
        $downloadPath = Join-Path $staging $entry.file
        Invoke-WebRequest -Uri $entry.url -OutFile $downloadPath
        if ((Get-FileHash -LiteralPath $downloadPath -Algorithm SHA256).Hash.ToLowerInvariant() -ne $entry.source_sha256) { throw "OCR source checksum mismatch: $($entry.file)" }
        if ($entry.onnx_ir -eq 8) {
            $modelBytes = [System.IO.File]::ReadAllBytes($downloadPath)
            if ($modelBytes[0] -ne 8 -or $modelBytes[1] -ne 10) { throw "Unexpected ONNX header: $($entry.file)" }
            $modelBytes[1] = 8
            [System.IO.File]::WriteAllBytes($downloadPath, $modelBytes)
        }
        if ((Get-FileHash -LiteralPath $downloadPath -Algorithm SHA256).Hash.ToLowerInvariant() -ne $entry.sha256) { throw "OCR model checksum mismatch: $($entry.file)" }
        Copy-Item -LiteralPath $downloadPath -Destination $modelPath
    }
}
Write-Output 'Installed the verified offline OCR engine and all eleven recognition languages.'
