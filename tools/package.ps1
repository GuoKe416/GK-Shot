param()
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
$tree = Join-Path $projectRoot 'target\windows-x64'
$seven = Join-Path $projectRoot 'target\studio-build\host-tools\node_modules\7zip-bin\win\x64\7za.exe'
$version = ((Get-Content -LiteralPath (Join-Path $projectRoot 'Cargo.toml') | Select-String '^version = "([^"]+)"').Matches.Groups[1].Value)
$output = Join-Path $projectRoot 'target\release-assets'
New-Item -ItemType Directory -Path $output -Force | Out-Null
$archive = Join-Path $output "GK-Shot-$version-windows-x64.7z"
$temporary = Join-Path $output ('.build-' + [guid]::NewGuid().ToString('N') + '.7z')
Push-Location -LiteralPath $tree
try {
    foreach ($file in 'GK-Shot.exe','ocr\RapidOCR-json.exe','studio\GK-Shot Studio.exe','studio\runtime\node.exe',
             'studio\service\service.mjs','studio\service\init.js','studio\dist\index.html',
             'studio\resources\electron\native\bin\win32-x64\wgc-capture.exe',
             'studio\resources\electron\native\bin\win32-x64\whisper-stt-server.exe',
             'studio\resources\electron\native\bin\win32-x64\compositor_view.node') {
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing package component: $file" }
    }
    $unexpected = Get-ChildItem -LiteralPath 'studio' -Recurse -File | Where-Object { $_.Name -in @('app.asar','resources.pak','chrome_100_percent.pak','electron.exe','chrome.dll','icudtl.dat') }
    if ($unexpected) { throw 'The output contains a legacy desktop runtime. Use a clean build directory.' }
    & $seven a -t7z -mx=9 '-m0=LZMA2:d=128m:fb=64' -ms=on -mmt=4 -bsp0 -bb0 $temporary 'GK-Shot.exe' 'ocr' 'studio' 'README.md' 'LICENSE' 'docs'
    if ($LASTEXITCODE -ne 0) { throw '7-Zip compression failed.' }
    & $seven t -bsp0 -bb0 $temporary
    if ($LASTEXITCODE -ne 0) { throw 'Archive verification failed.' }
    Move-Item -LiteralPath $temporary -Destination $archive -Force
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText((Join-Path $output 'SHA256SUMS.txt'), "$hash  $([IO.Path]::GetFileName($archive))`n", [Text.UTF8Encoding]::new($false))
    Write-Output $archive
} finally { Pop-Location }
