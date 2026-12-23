$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$parent = [IO.Path]::GetFullPath((Join-Path $root 'target'))
$qaRoot = Join-Path $parent ('reveal-qa-' + [Guid]::NewGuid().ToString('N'))
$shell = New-Object -ComObject Shell.Application
$before = @($shell.Windows() | ForEach-Object { $_.HWND })
$unicodeName = -join ([char[]]@(0x622a, 0x5c4f, 0x6f14, 0x793a))
$folder = Join-Path $qaRoot ('history, space ' + $unicodeName)
$target = Join-Path $folder ('screen, ' + $unicodeName + ' 2026.mp4')
New-Item -ItemType Directory -Path $folder -Force | Out-Null
[IO.File]::WriteAllText($target, 'GK-Shot synthetic file selection fixture')
[IO.File]::WriteAllText((Join-Path $folder 'another.mp4'), 'Must not be selected')
try {
    Push-Location $root
    try {
        & cargo run --locked --example reveal_file -- $target
        if ($LASTEXITCODE -ne 0) { throw 'Native reveal failed' }
    } finally { Pop-Location }
    $selected = $false
    $deadline = [DateTime]::UtcNow.AddSeconds(12)
    while (-not $selected -and [DateTime]::UtcNow -lt $deadline) {
        foreach ($window in $shell.Windows()) {
            try {
                $items = @($window.Document.SelectedItems() | ForEach-Object { $_.Path })
                if ($items.Count -eq 1 -and $items[0] -eq $target) { $selected = $true }
            } catch { }
        }
        if (-not $selected) { Start-Sleep -Milliseconds 150 }
    }
    if (-not $selected) { throw 'Explorer did not select the exact MP4' }
    Write-Output 'PASS: Explorer selected the exact MP4 with spaces, commas and Chinese in its path.'
} finally {
    # Only close a window this test opened; never close a pre-existing user window.
    foreach ($window in $shell.Windows()) {
        try {
            if ($before -notcontains $window.HWND -and $window.Document.Folder.Self.Path -eq $folder) { $window.Quit() }
        } catch { }
    }
    $resolved = [IO.Path]::GetFullPath($qaRoot)
    if ($resolved.StartsWith($parent + [IO.Path]::DirectorySeparatorChar) -and (Split-Path $resolved -Leaf).StartsWith('reveal-qa-')) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
