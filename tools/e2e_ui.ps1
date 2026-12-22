param([string]$Exe = (Join-Path $PSScriptRoot '..\target\debug\gk-shot.exe'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class ShotTest {
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern short GetAsyncKeyState(int key);
 [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L,T,R,B; }
 public delegate bool EnumProc(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb,IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h,StringBuilder b,int n);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out RECT r);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint f,uint x,uint y,uint d,UIntPtr e);
 [DllImport("user32.dll")] public static extern void keybd_event(byte k,byte s,uint f,UIntPtr e);
 [DllImport("user32.dll")] public static extern bool RegisterHotKey(IntPtr h,int id,uint m,uint k);
 [DllImport("user32.dll")] public static extern bool UnregisterHotKey(IntPtr h,int id);
 [DllImport("user32.dll",EntryPoint="GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtr(IntPtr h,int n);
 public static Dictionary<string,IntPtr> Windows(uint target) {
  var result=new Dictionary<string,IntPtr>();
  EnumWindows((h,l)=>{ uint p; GetWindowThreadProcessId(h,out p); if(p==target){var b=new StringBuilder(512);GetWindowText(h,b,512);if(b.Length>0)result[b.ToString()]=h;} return true;},IntPtr.Zero);
  return result;
 }
}
"@
[ShotTest]::SetProcessDPIAware() | Out-Null
$projectRoot = Split-Path $PSScriptRoot -Parent
$outputDir = Join-Path $projectRoot 'target\ui-validation'
New-Item -ItemType Directory -Path $outputDir -Force | Out-Null
$cfgPath = Join-Path $env:APPDATA 'GK-Shot\config.json'
$configBefore = if (Test-Path -LiteralPath $cfgPath) { [IO.File]::ReadAllBytes($cfgPath) } else { $null }
$script:proc = $null
$script:mainHandle = [IntPtr]::Zero
function Assert($condition, [string]$message) { if (-not $condition) { Names | Write-Output; Snapshot "failure"; throw $message }; Write-Output "PASS $message" }
function Names {
 $root=[System.Windows.Automation.AutomationElement]::FromHandle($script:mainHandle)
 @($root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name } | Where-Object { $_ })
}
function ClickName([string]$name) {
 $root=[System.Windows.Automation.AutomationElement]::FromHandle($script:mainHandle)
 $condition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,$name)
 $nodes=$root.FindAll([System.Windows.Automation.TreeScope]::Descendants,$condition)
 foreach($node in $nodes) {
  $pattern=$null
  if($node.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$pattern)) {
   $pattern.Invoke(); Start-Sleep -Milliseconds 300; return
  }
 }
 throw "Cannot invoke: $name"
}
function Key([byte]$key, [bool]$up=$false) { [ShotTest]::keybd_event($key,0,$(if($up){2}else{0}),[UIntPtr]::Zero); Start-Sleep -Milliseconds 50 }
function RequireForeground {
 $foregroundId=[uint32]0
 [ShotTest]::GetWindowThreadProcessId([ShotTest]::GetForegroundWindow(),[ref]$foregroundId) | Out-Null
 if($foregroundId -ne $script:proc.Id) { throw 'GK-Shot is not foreground; stopped before sending keyboard or mouse input.' }
}
function Hot([byte]$key) { RequireForeground; Key 0x11; Key 0x12; Key $key; Key $key $true; Key 0x12 $true; Key 0x11 $true; Start-Sleep -Milliseconds 450 }
function Snapshot([string]$name) {
 $r=New-Object ShotTest+RECT
 [ShotTest]::GetWindowRect($script:mainHandle,[ref]$r) | Out-Null
 $bmp=New-Object System.Drawing.Bitmap(($r.R-$r.L),($r.B-$r.T))
 $g=[System.Drawing.Graphics]::FromImage($bmp)
 try { $g.CopyFromScreen($r.L,$r.T,0,0,$bmp.Size); $bmp.Save((Join-Path $outputDir "$name.png")) } finally { $g.Dispose(); $bmp.Dispose() }
}
try {
 $script:proc=Start-Process -FilePath (Resolve-Path $Exe) -PassThru
 Start-Sleep -Seconds 3
 $script:proc.Refresh()
 Assert (-not $script:proc.HasExited) 'Application started'
 $script:mainHandle=$script:proc.MainWindowHandle
 [ShotTest]::SetForegroundWindow($script:mainHandle) | Out-Null
 $names=Names
 Assert ([bool]($names -match 'v0\.3\.0.*GuoKe')) 'Version and developer are visible'
 RequireForeground
 Snapshot 'main'
 ClickName '快捷键'
 ClickName 'Ctrl+Alt+A'
 Hot 0x56
 Assert ((Names) -contains '新组合键已录入，点击保存生效') 'Registered shortcut can be recorded without firing it'
 ClickName '保存'
 $config=Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8 | ConvertFrom-Json
 Assert ($config.hotkeys.screenshot -eq 'Ctrl+Alt+A') 'Duplicate shortcut preserves the saved binding'
 ClickName '取消'
 ClickName 'Ctrl+Alt+A'
 Hot 0x47
 Assert ([ShotTest]::RegisterHotKey([IntPtr]::Zero,9031,3,0x47)) 'Reserved test shortcut externally'
 ClickName '保存'
 $config=Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8 | ConvertFrom-Json
 Assert ($config.hotkeys.screenshot -eq 'Ctrl+Alt+A') 'OS conflict preserves the saved binding'
 Assert ([bool]((Names) -match '注册失败')) 'OS conflict is explained in the UI'
 [ShotTest]::UnregisterHotKey([IntPtr]::Zero,9031) | Out-Null
 ClickName '保存'
 $config=Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8 | ConvertFrom-Json
 Assert ($config.hotkeys.screenshot -eq 'Ctrl+Alt+G') 'Valid shortcut is saved'
 Hot 0x47
 Assert ([bool]([ShotTest]::Windows([uint32]$script:proc.Id).Keys -match 'Overlay')) 'New global shortcut works immediately'
 Key 0x1B; Key 0x1B $true
 Start-Sleep -Milliseconds 300
 [ShotTest]::SetForegroundWindow($script:mainHandle) | Out-Null
 ClickName '恢复默认'
 ClickName 'Ctrl+Alt+A'
 Key 0x1B; Key 0x1B $true
 Assert (-not ((Names) -contains '请按组合键…')) 'Escape cancels shortcut recording'
 Snapshot 'hotkeys'
 $settingsBefore=Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8 | ConvertFrom-Json
 ClickName '设置'
 $names=Names
 $values=@("$($settingsBefore.jpeg_quality)%","$($settingsBefore.record_fps) fps","$($settingsBefore.record_max_seconds) s","$($settingsBefore.gif_max_width) px","$($settingsBefore.longshot_interval_ms) ms","$($settingsBefore.autoscroll_step) px","$([Math]::Round($settingsBefore.pin_opacity*100))%")
 foreach($value in $values) {
  Assert ($names -contains $value) "Slider value visible: $value"
 }
 $root=[System.Windows.Automation.AutomationElement]::FromHandle($script:mainHandle)
 $sliderCondition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::ControlTypeProperty,[System.Windows.Automation.ControlType]::Slider)
 $slider=$root.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$sliderCondition)
 $range=$slider.GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern)
 $range.SetValue(75)
 Start-Sleep -Milliseconds 300
 Assert ((Names) -contains '75%') 'Slider readout updates after changing its value'
 $saved=Get-Content -LiteralPath $cfgPath -Raw -Encoding UTF8 | ConvertFrom-Json
 Assert ($saved.jpeg_quality -eq 75) 'Slider value is saved'
 $range.SetValue($settingsBefore.jpeg_quality)
 Start-Sleep -Milliseconds 200
 Snapshot 'settings'
 ClickName '截图'
 ClickName '开始截图'
 Start-Sleep -Milliseconds 600
 RequireForeground
 [ShotTest]::SetCursorPos(300,250) | Out-Null
 [ShotTest]::mouse_event(2,0,0,0,[UIntPtr]::Zero)
 for($i=1;$i -le 12;$i++) { [ShotTest]::SetCursorPos((300+[int](440*$i/12)),(250+[int](240*$i/12))) | Out-Null; Start-Sleep -Milliseconds 25 }
 [ShotTest]::mouse_event(4,0,0,0,[UIntPtr]::Zero)
 Start-Sleep -Milliseconds 500
 Key 0x10; Key 0x0D; Key 0x0D $true; Key 0x10 $true
 Start-Sleep -Milliseconds 700
 $windows=[ShotTest]::Windows([uint32]$script:proc.Id)
 $pinName=@($windows.Keys | Where-Object { $_ -like 'GK-Shot Pin*' })[0]
 Assert ([bool]$pinName) 'Shift+Enter pins the selected screenshot'
 Assert (-not [bool]($windows.Keys -match 'Overlay')) 'Capture overlay closes after pinning'
 $pin=$windows[$pinName]
 Assert (([ShotTest]::GetWindowLongPtr($pin,-20).ToInt64() -band 8) -ne 0) 'Screenshot pin stays on top'
 $r=New-Object ShotTest+RECT
 [ShotTest]::GetWindowRect($pin,[ref]$r) | Out-Null
 Assert (($r.R-$r.L) -eq 440 -and ($r.B-$r.T) -eq 240) 'Pin keeps the selected pixel dimensions'
 Write-Output 'UI regression tests passed.'
} finally {
 [ShotTest]::UnregisterHotKey([IntPtr]::Zero,9031) | Out-Null
 if($null -ne $script:proc -and -not $script:proc.HasExited) { Stop-Process -Id $script:proc.Id -Force; $script:proc.WaitForExit() }
 if($null -ne $configBefore) { [IO.File]::WriteAllBytes($cfgPath,$configBefore) }
}
