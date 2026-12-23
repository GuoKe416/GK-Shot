param([string]$OutputDirectory = '', [string]$FileSuffix = '')
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
$sourceTree = Join-Path $projectRoot 'target\windows-x64'
$tree = Join-Path $projectRoot 'target\package-tree'
& python "$PSScriptRoot\stage_package.py" $sourceTree $tree
if ($LASTEXITCODE -ne 0) { throw 'Package staging failed.' }
$seven = Join-Path $projectRoot 'target\studio-build\host-tools\node_modules\7zip-bin\win\x64\7za.exe'
$version = ((Get-Content -LiteralPath (Join-Path $projectRoot 'Cargo.toml') | Select-String '^version = "([^"]+)"').Matches.Groups[1].Value)
$output = if ($OutputDirectory) { [IO.Path]::GetFullPath($OutputDirectory) } else { Join-Path $projectRoot 'target\release-assets' }
New-Item -ItemType Directory -Path $output -Force | Out-Null
$archive = Join-Path $output "GK-Shot-$version-windows-x64$FileSuffix.7z"
$setup = Join-Path $output "GK-Shot-$version-windows-x64$FileSuffix-Setup.exe"
$nsis = (Get-Command makensis.exe -ErrorAction SilentlyContinue).Source
if (-not $nsis) { $nsis = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe' }
if (-not (Test-Path -LiteralPath $nsis)) { throw 'Install NSIS 3 and add makensis.exe to PATH.' }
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
    # Only delete files we actually ship, even when users pick an existing directory.
    $list = Join-Path $projectRoot 'target\uninstall-files.nsh'
    $entries = Get-ChildItem -LiteralPath 'ocr','studio','docs','assets' -Recurse
    $files = Get-Item -LiteralPath 'GK-Shot.exe','README.md','LICENSE'
    $lines = foreach ($file in ($files + @($entries | Where-Object { -not $_.PSIsContainer }))) {
        'Delete "$INSTDIR\' + $file.FullName.Substring($tree.Length + 1).Replace('$','$$') + '"'
    }
    $dirs = Get-Item -LiteralPath 'ocr','studio','docs','assets'
    $lines += foreach ($dir in (($dirs + @($entries | Where-Object PSIsContainer)) | Sort-Object FullName -Descending)) {
        'RMDir "$INSTDIR\' + $dir.FullName.Substring($tree.Length + 1).Replace('$','$$') + '"'
    }
    [IO.File]::WriteAllLines($list, $lines, [Text.UTF8Encoding]::new($true))
    $installer = Start-Job -ScriptBlock {
        & $using:nsis /V2 "/DVERSION=$using:version" "/DTREE=$using:tree" "/DSETUP=$using:setup" "/DUNINSTALL_LIST=$using:list" "$using:projectRoot\tools\installer.nsi"
        if ($LASTEXITCODE -ne 0) { throw 'Installer build failed.' }
    }
    & $seven a -t7z -mx=9 '-m0=LZMA2:d=128m:fb=64' -ms=on -mmt=4 -bsp0 -bb0 $temporary 'GK-Shot.exe' 'ocr' 'studio' 'README.md' 'LICENSE' 'docs' 'assets'
    if ($LASTEXITCODE -ne 0) { throw '7-Zip compression failed.' }
    & $seven t -bsp0 -bb0 $temporary
    if ($LASTEXITCODE -ne 0) { throw 'Archive verification failed.' }
    Move-Item -LiteralPath $temporary -Destination $archive -Force
    Receive-Job $installer -Wait -AutoRemoveJob -ErrorAction Stop
    $sums = foreach ($asset in $archive,$setup) {
        $hash = (Get-FileHash -LiteralPath $asset -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $([IO.Path]::GetFileName($asset))"
    }
    [IO.File]::WriteAllLines((Join-Path $output 'SHA256SUMS.txt'), $sums, [Text.UTF8Encoding]::new($false))
    Write-Output $archive,$setup
} finally { Pop-Location }
