# End-to-end smoke test for GK-Shot: hotkey -> overlay selection -> edit phase -> Ctrl+C -> autosave.
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\debug\gk-shot.exe')
)

Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Native {
    [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT { public int dx; public int dy; public uint mouseData; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT { public ushort wVk; public ushort wScan; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Explicit)] public struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public MOUSEINPUT mi; [FieldOffset(8)] public KEYBDINPUT ki; }
    [DllImport("user32.dll", SetLastError=true)] public static extern uint SendInput(uint n, INPUT[] inputs, int size);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lparam);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder sb, int max);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder sb, int max);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
    [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint uCode, uint uMapType);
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
    public static List<string> Windows() {
        var res = new List<string>();
        EnumWindows((h, l) => {
            if (!IsWindowVisible(h)) return true;
            var sb = new StringBuilder(512); GetWindowText(h, sb, 512);
            var cb = new StringBuilder(256); GetClassName(h, cb, 256);
            if (sb.Length > 0) res.Add(sb.ToString() + " | " + cb.ToString());
            return true;
        }, IntPtr.Zero);
        return res;
    }
    public static List<string> ProcessWindows(uint pid) {
        var res = new List<string>();
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p != pid || !IsWindowVisible(h)) return true;
            var sb = new StringBuilder(512); GetWindowText(h, sb, 512);
            var cb = new StringBuilder(256); GetClassName(h, cb, 256);
            res.Add((sb.Length == 0 ? "(no-title)" : sb.ToString()) + " | " + cb.ToString());
            return true;
        }, IntPtr.Zero);
        return res;
    }
}
"@

$ErrorActionPreference = 'Stop'
$saveDir = Join-Path ([Environment]::GetFolderPath('MyPictures')) 'GK-Shot'
$before = @(Get-ChildItem $saveDir -File -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Name)

Write-Output "[e2e] starting $Exe"
$env:GK_SHOT_DEBUG = '1'
Remove-Item (Join-Path $env:TEMP 'gk_shot_debug.log') -ErrorAction SilentlyContinue
$proc = Start-Process -FilePath $Exe -PassThru
Start-Sleep -Seconds 5
if ($proc.HasExited) { Write-Output "[e2e] FAIL: process exited early code=$($proc.ExitCode)"; exit 1 }
Write-Output "[e2e] windows after launch:"
[Native]::ProcessWindows([uint32]$proc.Id) | ForEach-Object { Write-Output "   $_" }

# Press Ctrl+Alt+A globally.
[Native]::Key(0x11, $false); [Native]::Key(0x12, $false); [Native]::Key(0x41, $false)
[Native]::Key(0x41, $true); [Native]::Key(0x12, $true); [Native]::Key(0x11, $true)
Start-Sleep -Milliseconds 1500
$wins = [Native]::ProcessWindows([uint32]$proc.Id)
Write-Output "[e2e] windows after hotkey:"
$wins | ForEach-Object { Write-Output "   $_" }
$overlay = $wins | Where-Object { $_ -like '*Overlay*' }
if (-not $overlay) { Write-Output "[e2e] FAIL: overlay window not found"; Stop-Process -Id $proc.Id -Force; exit 1 }

# Drag a selection rectangle: (260,240) -> (900,620)
[Native]::SetCursorPos(260, 240); Start-Sleep -Milliseconds 120
$abs = 0x8000
$sw = [Native]::GetSystemMetrics(0); $sh = [Native]::GetSystemMetrics(1)
function AbsX([int]$x) { [int](($x * 65535) / ($sw - 1)) }
function AbsY([int]$y) { [int](($y * 65535) / ($sh - 1)) }
[Native]::Mouse(0x0001 -bor $abs, (AbsX 260), (AbsY 240), 0); Start-Sleep -Milliseconds 100
[Native]::Mouse(0x0002, 0, 0, 0); Start-Sleep -Milliseconds 100
for ($i = 1; $i -le 10; $i++) {
    $x = 260 + [int]((900 - 260) * $i / 10); $y = 240 + [int]((620 - 240) * $i / 10)
    [Native]::Mouse(0x0001 -bor $abs, (AbsX $x), (AbsY $y), 0); Start-Sleep -Milliseconds 30
}
[Native]::Mouse(0x0004, 0, 0, 0); Start-Sleep -Milliseconds 900
Write-Output "[e2e] windows after drag (should be in edit phase, overlay still open):"
[Native]::ProcessWindows([uint32]$proc.Id) | ForEach-Object { Write-Output "   $_" }

# Ctrl+C -> copy + autosave.
[Native]::Key(0x11, $false); Start-Sleep -Milliseconds 60; [Native]::Key(0x43, $false); Start-Sleep -Milliseconds 60
[Native]::Key(0x43, $true); Start-Sleep -Milliseconds 60; [Native]::Key(0x11, $true)
Start-Sleep -Milliseconds 1500
$after = @(Get-ChildItem $saveDir -File -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Name)
$new = $after | Where-Object { $before -notcontains $_ }
Write-Output "[e2e] new files in save dir: $($new -join ', ')"
$wins2 = [Native]::ProcessWindows([uint32]$proc.Id)
Write-Output "[e2e] windows after Ctrl+C:"
$wins2 | ForEach-Object { Write-Output "   $_" }

# Close the app.
Stop-Process -Id $proc.Id -Force
$log = Join-Path $env:TEMP 'gk_shot_debug.log'
if (Test-Path $log) { Write-Output "[e2e] debug log:"; Get-Content $log | Select-Object -Last 40 | ForEach-Object { Write-Output "   $_" } }
if ($new.Count -ge 1) { Write-Output "[e2e] PASS"; exit 0 } else { Write-Output "[e2e] FAIL: no autosaved file"; exit 1 }
