param([int]$LifetimeSeconds = 120)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form = New-Object Windows.Forms.Form
$form.Text = 'GK-Capture-Validation'
$form.ClientSize = New-Object Drawing.Size(960,540)
$form.BackColor = [Drawing.Color]::FromArgb(15,31,45)
$form.StartPosition = 'CenterScreen'
$label = New-Object Windows.Forms.Label
$label.Text = 'GK-Shot 0.2.0'
$label.ForeColor = [Drawing.Color]::FromArgb(130,245,206)
$label.Font = New-Object Drawing.Font('Segoe UI',40,[Drawing.FontStyle]::Bold)
$label.AutoSize = $true
$label.Location = New-Object Drawing.Point(70,90)
$form.Controls.Add($label)
$block = New-Object Windows.Forms.Panel
$block.BackColor = [Drawing.Color]::FromArgb(255,205,102)
$block.Size = New-Object Drawing.Size(90,90)
$block.Location = New-Object Drawing.Point(80,300)
$form.Controls.Add($block)
$timer = New-Object Windows.Forms.Timer
$timer.Interval = 60
$timer.Add_Tick({$block.Left=80+(($block.Left-80+7)%650)})
$timer.Start()
$end = New-Object Windows.Forms.Timer
$end.Interval = $LifetimeSeconds * 1000
$end.Add_Tick({$form.Close()})
$end.Start()
[Windows.Forms.Application]::Run($form)
