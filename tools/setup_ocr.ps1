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
$models = @('ch_PP-OCRv4_det_infer.onnx','rec_ch_PP-OCRv4_infer.onnx','ch_ppocr_mobile_v2.0_cls_infer.onnx','dict_chinese.txt')
$members += $models | ForEach-Object { "RapidOCR-json_v0.2.0/models/$_" }
& tar -xf $archive -C $staging @members
if ($LASTEXITCODE -ne 0) { throw 'Cannot extract the OCR archive.' }
$destination = Join-Path $projectRoot 'assets\ocr'
New-Item -ItemType Directory -Path (Join-Path $destination 'models') -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $staging 'RapidOCR-json_v0.2.0\RapidOCR-json.exe') -Destination $destination
foreach ($model in $models) {
    Copy-Item -LiteralPath (Join-Path $staging "RapidOCR-json_v0.2.0\models\$model") -Destination (Join-Path $destination 'models')
}
Write-Output 'Installed the verified offline OCR engine and Chinese/English models.'
