# E2E for pin-clipboard, OCR-overlay and long-screenshot modes.
param([string]$Exe = (Join-Path $PSScriptRoot '..\target\debug\gk-shot.exe'))

Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Native2 {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT { public int dx; public int dy; public uint mouseData; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT { public ushort wVk; public ushort wScan; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Explicit)] public struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public MOUSEINPUT mi; [FieldOffset(8)] public KEYBDINPUT ki; }
    [DllImport("user32.dll", SetLastError=true)] public static extern uint SendInput(uint n, INPUT[] inputs, int size);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lparam);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder sb, int max);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint uCode, uint uMapType);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
    public delegate bool EnumProc(IntPtr h, IntPtr lparam);
    static INPUT KeyIn(ushort vk, bool up) {
        var i = new INPUT(); i.type = 1;
        i.ki = new KEYBDINPUT { wVk = vk, wScan = (ushort)MapVirtualKey(vk, 0), dwFlags = up ? 2u : 0u, time = 0, dwExtraInfo = IntPtr.Zero };
        return i;
    }
    public static void Key(ushort vk, bool up) { var a = new INPUT[] { KeyIn(vk, up) }; SendInput(1, a, Marshal.SizeOf(typeof(INPUT))); }
    public static void Mouse(uint flags, int x, int y, uint data) {
        var i = new INPUT(); i.type = 0;
        i.mi = new MOUSEINPUT { dx = x, dy = y, mouseData = data, dwFlags = flags, time = 0, dwExtraInfo = IntPtr.Zero };
        var a = new INPUT[] { i }; SendInput(1, a, Marshal.SizeOf(typeof(INPUT)));
    }
    public static List<string> ProcessWindows(uint pid) {
        var res = new List<string>();
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p != pid || !IsWindowVisible(h)) return true;
            var sb = new StringBuilder(512); GetWindowText(h, sb, 512);
            if (sb.Length > 0) res.Add(sb.ToString());
            return true;
        }, IntPtr.Zero);
        return res;
    }
}
"@

$ErrorActionPreference = 'Stop'
function Hot([int]$mod1, [int]$mod2, [int]$key) {
    [Native2]::Key($mod1, $false); Start-Sleep -Milliseconds 40
    [Native2]::Key($mod2, $false); Start-Sleep -Milliseconds 40
    [Native2]::Key($key, $false); Start-Sleep -Milliseconds 40
    [Native2]::Key($key, $true); Start-Sleep -Milliseconds 40
    [Native2]::Key($mod2, $true); Start-Sleep -Milliseconds 40
    [Native2]::Key($mod1, $true)
}
function Drag([int]$x1, [int]$y1, [int]$x2, [int]$y2) {
    $sw = [Native2]::GetSystemMetrics(0); $sh = [Native2]::GetSystemMetrics(1)
    $abs = 0x8000
    $ax = { param($v) [int](($v * 65535) / ($sw - 1)) }
    $ay = { param($v) [int](($v * 65535) / ($sh - 1)) }
    [Native2]::Mouse(0x0001 -bor $abs, (& $ax $x1), (& $ay $y1), 0); Start-Sleep -Milliseconds 80
    [Native2]::Mouse(0x0002, 0, 0, 0); Start-Sleep -Milliseconds 80
    for ($i = 1; $i -le 8; $i++) {
        $x = $x1 + [int](($x2 - $x1) * $i / 8); $y = $y1 + [int](($y2 - $y1) * $i / 8)
        [Native2]::Mouse(0x0001 -bor $abs, (& $ax $x), (& $ay $y), 0); Start-Sleep -Milliseconds 30
    }
    [Native2]::Mouse(0x0004, 0, 0, 0); Start-Sleep -Milliseconds 400
}

[Native2]::SetProcessDPIAware() | Out-Null
$env:GK_SHOT_DEBUG = '1'
$log = Join-Path $env:TEMP 'gk_shot_debug.log'
Remove-Item $log -ErrorAction SilentlyContinue
$proc = Start-Process -FilePath $Exe -PassThru
Start-Sleep -Seconds 5
$pidU = [uint32]$proc.Id
$pass = @{ Pin = $false; Ocr = $false; LongShot = $false }

# --- Pin clipboard: seed clipboard with an image, then Ctrl+Alt+V ---
$png = Get-Item -LiteralPath (Join-Path $PSScriptRoot 'fixtures\ocr\mixed-dark.png')
if ($png) {
    powershell.exe -NoProfile -Sta -Command "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; `$img=[System.Drawing.Image]::FromFile('$($png.FullName)'); [System.Windows.Forms.Clipboard]::SetImage(`$img)" | Out-Null
    Start-Sleep -Milliseconds 400
}
Hot 0x11 0x12 0x56
Start-Sleep -Milliseconds 1500
$wins = [Native2]::ProcessWindows($pidU)
Write-Output ("[pin] windows: " + ($wins -join ' | '))
$pass.Pin = [bool]($wins | Where-Object { $_ -like '*GK-Shot Pin*' })

# --- Display a deterministic OCR fixture, then recognize its client area. ---
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form = New-Object System.Windows.Forms.Form
$form.Text = 'GK-Shot OCR fixture'
$form.StartPosition = 'Manual'
$form.Location = New-Object System.Drawing.Point(250,250)
$form.ClientSize = New-Object System.Drawing.Size(720,200)
$form.AutoScaleMode = 'None'
$form.TopMost = $true
$picture = New-Object System.Windows.Forms.PictureBox
$picture.Dock = 'Fill'
$picture.SizeMode = 'StretchImage'
$picture.Image = [System.Drawing.Image]::FromFile($png.FullName)
$form.Controls.Add($picture)
$form.Show()
[System.Windows.Forms.Application]::DoEvents()
Start-Sleep -Milliseconds 300
$fixtureOrigin = $form.PointToScreen((New-Object System.Drawing.Point(0,0)))
Hot 0x11 0x12 0x4F
Start-Sleep -Milliseconds 1200
$wins = [Native2]::ProcessWindows($pidU)
if ($wins | Where-Object { $_ -like '*Overlay*' }) {
    Drag ($fixtureOrigin.X+4) ($fixtureOrigin.Y+4) ($fixtureOrigin.X+716) ($fixtureOrigin.Y+196)
    for ($attempt=0; $attempt -lt 40; $attempt++) {
        Start-Sleep -Milliseconds 250
        $ocrWindows = [Native2]::ProcessWindows($pidU)
        if ($ocrWindows | Where-Object { $_ -like '*OCR*' -or $_ -like '*文字识别*' }) { break }
    }
}
$wins = [Native2]::ProcessWindows($pidU)
Write-Output ("[ocr] windows: " + ($wins -join ' | '))
$pass.Ocr = [bool]($wins | Where-Object { $_ -like '*OCR*' -or $_ -like '*文字识别*' })

$form.Close()
$picture.Image.Dispose()
$form.Dispose()

# --- Long screenshot: Ctrl+Alt+S, drag, check the control bar window ---
Hot 0x11 0x12 0x53
Start-Sleep -Milliseconds 1200
$wins = [Native2]::ProcessWindows($pidU)
if ($wins | Where-Object { $_ -like '*Overlay*' }) {
    Drag 320 320 1000 760
    Start-Sleep -Milliseconds 1200
}
$wins = [Native2]::ProcessWindows($pidU)
Write-Output ("[longshot] windows: " + ($wins -join ' | '))
$pass.LongShot = [bool]($wins | Where-Object { $_ -like '*Long Shot*' })

Stop-Process -Id $proc.Id -Force
if (Test-Path $log) { Write-Output '[debug log]'; Get-Content $log | Select-Object -Last 25 | ForEach-Object { Write-Output "   $_" } }
Write-Output ("[result] pin={0} ocr={1} longshot={2}" -f $pass.Pin, $pass.Ocr, $pass.LongShot)
if ($pass.Pin -and $pass.Ocr -and $pass.LongShot) { Write-Output '[e2e2] PASS'; exit 0 } else { Write-Output '[e2e2] FAIL'; exit 1 }
