param()
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
Push-Location $projectRoot
try {
    foreach ($file in 'dist\GK-Shot.exe','dist\ocr\RapidOCR-json.exe','dist\studio\GK-Shot Studio.exe') {
        if (-not (Test-Path -LiteralPath $file)) { throw "Missing package component: $file" }
    }
    $version = ((Get-Content Cargo.toml | Select-String '^version = "([^"]+)"').Matches.Groups[1].Value)
    $output = Join-Path $projectRoot 'target\packages'
    New-Item -ItemType Directory -Path $output -Force | Out-Null
    $archive = Join-Path $output "GK-Shot-$version-windows-x64.zip"
    Compress-Archive -Path 'dist\*' -DestinationPath $archive -CompressionLevel Optimal -Force
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText((Join-Path $output 'SHA256SUMS.txt'), "$hash  $([IO.Path]::GetFileName($archive))`n", [Text.UTF8Encoding]::new($false))
    Write-Output $archive
} finally { Pop-Location }
