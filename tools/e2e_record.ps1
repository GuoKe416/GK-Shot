# E2E for GIF recording: UI action -> drag -> auto-stop after record_max_seconds -> GIF written.
param([string]$Exe = (Join-Path $PSScriptRoot '..\target\debug\gk-shot.exe'))

Add-Type @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Native3 {
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f,uint x,uint y,uint d,UIntPtr e);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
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
    [Native3]::Key($mod1, $false); Start-Sleep -Milliseconds 40
    [Native3]::Key($mod2, $false); Start-Sleep -Milliseconds 40
    [Native3]::Key($key, $false); Start-Sleep -Milliseconds 40
    [Native3]::Key($key, $true); Start-Sleep -Milliseconds 40
    [Native3]::Key($mod2, $true); Start-Sleep -Milliseconds 40
    [Native3]::Key($mod1, $true)
}
function Drag([int]$x1, [int]$y1, [int]$x2, [int]$y2) {
    [Native3]::SetCursorPos($x1,$y1) | Out-Null
    Start-Sleep -Milliseconds 150
    [Native3]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
    Start-Sleep -Milliseconds 150
    for ($i=1; $i -le 12; $i++) {
        [Native3]::SetCursorPos(($x1+[int](($x2-$x1)*$i/12)),($y1+[int](($y2-$y1)*$i/12))) | Out-Null
        Start-Sleep -Milliseconds 60
    }
    [Native3]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
    Start-Sleep -Milliseconds 500
}

[Native3]::SetProcessDPIAware() | Out-Null
$saveDir = Join-Path ([Environment]::GetFolderPath('MyPictures')) 'GK-Shot'
$cfgPath = Join-Path $env:APPDATA 'GK-Shot\config.json'
New-Item -ItemType Directory -Force -Path (Split-Path $cfgPath) | Out-Null
if (-not (Test-Path $cfgPath)) { '{}' | Set-Content $cfgPath -Encoding UTF8 }
$configBefore = [IO.File]::ReadAllBytes($cfgPath)
$cfg = Get-Content $cfgPath -Raw | ConvertFrom-Json
$cfg.record_fps = 8
$cfg.record_max_seconds = 3
$cfg.record_cursor = $false
[IO.File]::WriteAllText($cfgPath, ($cfg | ConvertTo-Json -Depth 8), (New-Object System.Text.UTF8Encoding($false)))

$before = @(Get-ChildItem $saveDir -File -Filter '*.gif' -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Name)
$env:GK_SHOT_DEBUG = '1'
$proc = Start-Process -FilePath $Exe -PassThru
Start-Sleep -Seconds 5
$pidU = [uint32]$proc.Id
$proc.Refresh()
[Native3]::SetForegroundWindow($proc.MainWindowHandle) | Out-Null
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root=[System.Windows.Automation.AutomationElement]::FromHandle($proc.MainWindowHandle)
$condition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,'录屏 GIF')
$nodes=$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
foreach($node in $nodes) {
    $pattern=$null
    if($node.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$pattern)) { $pattern.Invoke(); break }
}
Start-Sleep -Milliseconds 1800
$wins = [Native3]::ProcessWindows($pidU)
Write-Output ("[rec] after starting recording: " + ($wins -join ' | '))
Drag 300 300 900 640
for($attempt=0; $attempt -lt 24; $attempt++) {
    Start-Sleep -Milliseconds 250
    $wins=[Native3]::ProcessWindows($pidU)
    if($wins | Where-Object { $_ -like '*GK-Shot Record*' }) { break }
}
$wins = [Native3]::ProcessWindows($pidU)
Write-Output ("[rec] after drag: " + ($wins -join ' | '))
$bar = [bool]($wins | Where-Object { $_ -like '*GK-Shot Record*' })
Start-Sleep -Seconds 9
$after = @(Get-ChildItem $saveDir -File -Filter '*.gif' -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Name)
$new = $after | Where-Object { $before -notcontains $_ }
$wins = [Native3]::ProcessWindows($pidU)
Write-Output ("[rec] after wait: " + ($wins -join ' | '))
Write-Output ("[rec] new gif: " + ($new -join ', '))
$log = Join-Path $env:TEMP 'gk_shot_debug.log'
if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log | Select-Object -Last 15 }
Stop-Process -Id $proc.Id -Force
$proc.WaitForExit()
[IO.File]::WriteAllBytes($cfgPath, $configBefore)
if ($bar -and $new.Count -ge 1) { Write-Output '[e2e-record] PASS'; exit 0 } else { Write-Output '[e2e-record] FAIL'; exit 1 }
