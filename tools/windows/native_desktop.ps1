# Fixed WinForms renderer; Rust owns the local server session.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$root = $env:SPACE_OFFLINE_DESKTOP_ROOT
$binary = $env:SPACE_OFFLINE_DESKTOP_BINARY
$smoke = $env:SPACE_OFFLINE_DESKTOP_SMOKE -eq '1'
if (-not [IO.Path]::IsPathRooted($root) -or -not [IO.File]::Exists($binary)) { throw 'Invalid desktop environment' }
$bg = [Drawing.Color]::FromArgb(8,16,25)
$panel = [Drawing.Color]::FromArgb(15,29,42)
$fg = [Drawing.Color]::FromArgb(229,238,245)
$cyan = [Drawing.Color]::FromArgb(69,209,235)
$amber = [Drawing.Color]::FromArgb(245,166,76)
$muted = [Drawing.Color]::FromArgb(162,185,203)
$edge = [Drawing.Color]::FromArgb(47,78,98)
$tile = [Drawing.Color]::FromArgb(24,43,57)
$boldFont = New-Object Drawing.Font('Segoe UI Semibold',10)
$tip = New-Object Windows.Forms.ToolTip
$tip.AutoPopDelay = 10000
$nl=[Environment]::NewLine
$form = New-Object Windows.Forms.Form
$form.Text = 'SPACE OFFLINE // IN RUST WE TRUST | L7.21 preview'
$form.Size = New-Object Drawing.Size(1320,870)
$form.MinimumSize = New-Object Drawing.Size(1030,700)
$form.AutoScaleMode = 'Dpi'
$form.StartPosition = 'CenterScreen'
$form.BackColor = $bg
$form.ForeColor = $fg
$form.Font = New-Object Drawing.Font('Segoe UI',10)
$layout = New-Object Windows.Forms.TableLayoutPanel
$layout.Dock = 'Fill'
$layout.Padding = New-Object Windows.Forms.Padding(16)
$layout.ColumnCount = 1
$layout.RowCount = 4
$layout.RowStyles.Add((New-Object Windows.Forms.RowStyle('Absolute',82))) | Out-Null
$layout.RowStyles.Add((New-Object Windows.Forms.RowStyle('Percent',76))) | Out-Null
$layout.RowStyles.Add((New-Object Windows.Forms.RowStyle('Percent',24))) | Out-Null
$layout.RowStyles.Add((New-Object Windows.Forms.RowStyle('Absolute',44))) | Out-Null
$form.Controls.Add($layout)
$brandIcon = New-Object Drawing.Icon((Join-Path $root 'tools/windows/space-offline.ico'))
$form.Icon = $brandIcon
$brandBitmap = $brandIcon.ToBitmap()
$header = New-Object Windows.Forms.Panel
$header.Dock = 'Fill'
$header.BackColor = $panel
$header.Margin = New-Object Windows.Forms.Padding(0,0,0,10)
$brand = New-Object Windows.Forms.PictureBox
$brand.Image = $brandBitmap
$brand.SizeMode = 'Zoom'
$brand.Size = New-Object Drawing.Size(62,62)
$brand.Location = New-Object Drawing.Point(9,5)
$header.Controls.Add($brand)
$word = New-Object Windows.Forms.Label
$word.Text = 'SPACE OFFLINE'
$word.ForeColor = $cyan
$word.Font = New-Object Drawing.Font('Segoe UI Semibold',22)
$word.AutoSize = $true
$word.Location = New-Object Drawing.Point(82,3)
$header.Controls.Add($word)
$tagline = New-Object Windows.Forms.Label
$tagline.Text = '///  IN RUST WE TRUST    |    L7.21  /  WINDOWS PREVIEW'
$tagline.ForeColor = $amber
$tagline.AutoSize = $true
$tagline.Location = New-Object Drawing.Point(85,43)
$header.Controls.Add($tagline)
$layout.Controls.Add($header,0,0)
$workspace = New-Object Windows.Forms.TableLayoutPanel
$workspace.Dock = 'Fill'
$workspace.ColumnCount=2
$workspace.RowCount=1
[void]$workspace.ColumnStyles.Add((New-Object Windows.Forms.ColumnStyle('Percent',69)))
[void]$workspace.ColumnStyles.Add((New-Object Windows.Forms.ColumnStyle('Percent',31)))
$layout.Controls.Add($workspace,0,1)
# Use an ordinary dark panel deck instead of the native TabControl, whose
# non-client border and inactive pages retain the light system theme.
$deck = New-Object Windows.Forms.TableLayoutPanel
$deck.Dock='Fill'
$deck.BackColor=$bg
$deck.ColumnCount=1
$deck.RowCount=2
[void]$deck.RowStyles.Add((New-Object Windows.Forms.RowStyle('Absolute',76)))
[void]$deck.RowStyles.Add((New-Object Windows.Forms.RowStyle('Percent',100)))
$workspace.Controls.Add($deck,0,0)
$navigation=New-Object Windows.Forms.TableLayoutPanel
$navigation.Dock='Fill'
$navigation.BackColor=$bg
$navigation.ColumnCount=3
$navigation.RowCount=2
for($i=0;$i -lt 3;$i++){[void]$navigation.ColumnStyles.Add((New-Object Windows.Forms.ColumnStyle('Percent',33.3333)))}
for($i=0;$i -lt 2;$i++){[void]$navigation.RowStyles.Add((New-Object Windows.Forms.RowStyle('Percent',50)))}
$deck.Controls.Add($navigation,0,0)
$pageHost=New-Object Windows.Forms.Panel
$pageHost.Dock='Fill'
$pageHost.BackColor=$panel
$deck.Controls.Add($pageHost,0,1)
$script:pages=New-Object 'System.Collections.Generic.List[Windows.Forms.FlowLayoutPanel]'
$script:navButtons=New-Object 'System.Collections.Generic.List[Windows.Forms.Button]'
$script:selectedPage=-1
function Select-Page([int]$index) {
    if($index -lt 0 -or $index -ge $script:pages.Count){return}
    $pageHost.SuspendLayout()
    try {
        for($j=0;$j -lt $script:pages.Count;$j++){
            $selected=$j -eq $index
            $script:pages[$j].Visible=$selected
            $nav=$script:navButtons[$j]
            $nav.BackColor=if($selected){$tile}else{$bg}
            $nav.ForeColor=if($selected){$cyan}else{$muted}
            $nav.FlatAppearance.BorderColor=if($selected){$cyan}else{$edge}
            $nav.AccessibleDescription=if($selected){'Selected section'}else{'Open section'}
        }
        $script:selectedPage=$index
        $script:pages[$index].BringToFront()
        Reflow-Page $script:pages[$index]
    } finally {$pageHost.ResumeLayout()}
}
$inspector = New-Object Windows.Forms.TableLayoutPanel
$inspector.Dock='Fill'
$inspector.ColumnCount=1
$inspector.RowCount=5
$inspector.Padding=New-Object Windows.Forms.Padding(12)
$inspector.BackColor=$panel
[void]$inspector.RowStyles.Add((New-Object Windows.Forms.RowStyle('Absolute',28)))
[void]$inspector.RowStyles.Add((New-Object Windows.Forms.RowStyle('Absolute',58)))
[void]$inspector.RowStyles.Add((New-Object Windows.Forms.RowStyle('Absolute',27)))
[void]$inspector.RowStyles.Add((New-Object Windows.Forms.RowStyle('Percent',100)))
[void]$inspector.RowStyles.Add((New-Object Windows.Forms.RowStyle('Absolute',42)))
$workspace.Controls.Add($inspector,1,0)
$contextHeader=New-Object Windows.Forms.Label
$contextHeader.Text='LOCAL FLIGHT CONTROL'
$contextHeader.ForeColor=$cyan
$contextHeader.Font=$boldFont
$contextHeader.Dock='Fill'
$inspector.Controls.Add($contextHeader,0,0)
$sessionIndicator=New-Object Windows.Forms.Label
$sessionIndicator.Text='SERVER  /  STOPPED'+$nl+'Pinned client build 3720952'
$sessionIndicator.Dock='Fill'
$sessionIndicator.ForeColor=$muted
$inspector.Controls.Add($sessionIndicator,0,1)
$issueTitle=New-Object Windows.Forms.Label
$issueTitle.Text='PREFLIGHT & RECOVERY'
$issueTitle.Font=$boldFont
$issueTitle.ForeColor=$cyan
$issueTitle.Dock='Fill'
$inspector.Controls.Add($issueTitle,0,2)
$issueText=New-Object Windows.Forms.TextBox
$issueText.Multiline=$true
$issueText.ReadOnly=$true
$issueText.ScrollBars='Vertical'
$issueText.BackColor=$bg
$issueText.ForeColor=$fg
$issueText.BorderStyle='None'
$issueText.Dock='Fill'
$issueText.Text='Select an action. Results and recovery guidance appear here.'+$nl+$nl+'Legacy restoration, protected paired snapshots, log retention, taxonomy, dogma, English localization and runtime benchmark.'+$nl+$nl+'Full semantic extraction and live client qualification remain outstanding.'
$inspector.Controls.Add($issueText,0,3)
$inspectPorts=New-Object Windows.Forms.Button
$inspectPorts.Text='Check maintenance ports'
$inspectPorts.FlatStyle='Flat'
$inspectPorts.FlatAppearance.BorderColor=$edge
$inspectPorts.UseVisualStyleBackColor=$false
$inspectPorts.BackColor=$tile
$inspectPorts.ForeColor=$cyan
$inspectPorts.Dock='Fill'
$inspectPorts.Add_Click({ Try-UI { Queue-Run @((Job 'Check maintenance ports' @('maintenance-ports') 'ports')) } })
$inspector.Controls.Add($inspectPorts,0,4)
$log = New-Object Windows.Forms.TextBox
$log.Multiline = $true
$log.ReadOnly = $true
$log.ScrollBars = 'Vertical'
$log.WordWrap = $true
$log.BorderStyle = 'None'
$log.BackColor = $panel
$log.ForeColor = $fg
$log.Font = New-Object Drawing.Font('Consolas',10)
$log.Dock = 'Fill'
$layout.Controls.Add($log,0,2)
$status = New-Object Windows.Forms.Label
$status.Text = 'READY  /  Select your offline client or start a verified local session.'
$status.ForeColor = $muted
$status.BackColor = $panel
$status.Padding = New-Object Windows.Forms.Padding(10,5,10,0)
$status.Dock = 'Fill'
$layout.Controls.Add($status,0,3)
$script:buttons = New-Object 'System.Collections.Generic.List[Windows.Forms.Button]'
$script:active = $null
$script:queue = New-Object 'System.Collections.Generic.Queue[object]'
$script:current = $null
$script:session = $null
$script:serverPid = 0
$script:clientPid = 0
$script:clientPending = $false
$script:botPid = 0
$script:botPending = $false
$script:mode = 'solo'
$script:nextStats = [DateTime]::MinValue
$script:nextOwnership = [DateTime]::MinValue
$script:nextPortraitHealth = [DateTime]::MinValue
$script:portraitPid = 0
$script:cpuLast = @{}
$script:botLogPath = ''
$script:serverLogPath = ''
$script:logChoice = 'server'
$script:uptime = $null
$script:ready = $false
$script:stopping = $false
$script:recovery = $false
$script:nextProbe = [DateTime]::MinValue
$script:logSignature = ''
function New-Page([string]$title) {
    $index=$script:pages.Count
    $flow=New-Object Windows.Forms.FlowLayoutPanel
    $flow.Dock='Fill'
    $flow.BackColor=$panel
    $flow.ForeColor=$fg
    $flow.FlowDirection='LeftToRight'
    $flow.WrapContents=$true
    $flow.AutoScroll=$true
    $flow.Padding=New-Object Windows.Forms.Padding(14)
    $flow.Visible=$false
    $pageHost.Controls.Add($flow)
    $script:pages.Add($flow)
    $nav=New-Object Windows.Forms.Button
    $nav.Text=$title
    $nav.Tag=$index
    $nav.AccessibleName=$title
    $nav.Dock='Fill'
    $nav.Margin=New-Object Windows.Forms.Padding(2)
    $nav.FlatStyle='Flat'
    $nav.UseVisualStyleBackColor=$false
    $nav.FlatAppearance.BorderColor=$edge
    $nav.FlatAppearance.MouseOverBackColor=$tile
    $nav.BackColor=$bg
    $nav.ForeColor=$muted
    $nav.Font=$boldFont
    $nav.Add_Click({param($sender,$eventArgs) Select-Page ([int]$sender.Tag)})
    $navigation.Controls.Add($nav,($index%3),([int][Math]::Floor($index/3)))
    $script:navButtons.Add($nav)
    return ,$flow
}
function New-Label($parent,[string]$text) {
    $label = New-Object Windows.Forms.Label
    $label.Text = $text
    $label.AutoSize = $true
    $label.MaximumSize = New-Object Drawing.Size(850,0)
    $parent.Controls.Add($label)
}
function New-Button($parent,[string]$name,[string]$text,[scriptblock]$action) {
    $b = New-Object Windows.Forms.Button
    $b.Name = $name
    $b.Text = $text
    $b.Size = New-Object Drawing.Size(300,52)
    $b.FlatStyle = 'Flat'
    $b.UseVisualStyleBackColor = $false
    $b.FlatAppearance.BorderColor = $edge
    $b.FlatAppearance.MouseOverBackColor = [Drawing.Color]::FromArgb(30,64,80)
    $b.FlatAppearance.MouseDownBackColor = [Drawing.Color]::FromArgb(22,82,100)
    $b.BackColor = $tile
    $b.ForeColor = $fg
    $b.Font = $boldFont
    $b.TextAlign = 'MiddleLeft'
    $b.Padding = New-Object Windows.Forms.Padding(12,0,8,0)
    $b.Margin = New-Object Windows.Forms.Padding(3,4,6,4)
    if ($name -match '^(startServer|login|prepareNative|verifyClient)$') { $b.ForeColor=$cyan; $b.FlatAppearance.BorderColor=$cyan }
    elseif ($name -match '^(restore|despawn|archiveLog|retentionApply|stopServer)') { $b.ForeColor=$amber }
    $tip.SetToolTip($b,$text)
    $b.Add_Click($action)
    $parent.Controls.Add($b)
    $script:buttons.Add($b)
}
function New-PathBox($parent,[string]$name) {
    $box = New-Object Windows.Forms.TextBox
    $box.Name = $name
    $box.Width = 780
    $box.BackColor = $bg
    $box.BorderStyle = 'FixedSingle'
    $box.ForeColor = $fg
    $parent.Controls.Add($box)
    return ,$box
}
# Standard Windows argument quoting; never use a shell for user input.
function Quote-Arg([string]$value) {
    $builder = New-Object Text.StringBuilder
    [void]$builder.Append('"')
    $slashes = 0
    foreach ($ch in $value.ToCharArray()) {
        if ($ch -eq '\') { $slashes++; continue }
        if ($ch -eq '"') { [void]$builder.Append([char]92,2*$slashes+1) }
        else { [void]$builder.Append([char]92,$slashes) }
        [void]$builder.Append($ch)
        $slashes = 0
    }
    [void]$builder.Append([char]92,2*$slashes)
    [void]$builder.Append('"')
    return $builder.ToString()
}
function Add-Log([string]$text) {
    if ($text.Length -gt 20000) { $text = $text.Substring(0,20000) + ' [output truncated]' }
    if ($log.TextLength -gt 50000) { $log.Clear() }
    # WinForms expects CRLF; the native helpers use LF.
    $normalized = $text -replace '\r?\n', [Environment]::NewLine
    $log.AppendText($normalized.TrimEnd([char]13,[char]10) + $nl + $nl)
}
function Show-Recovery([string]$message,[string]$action) {
    $issueTitle.Text='ACTION NEEDS ATTENTION'
    $issueTitle.ForeColor=$amber
    $status.ForeColor=$amber
    $guidance = 'Review the diagnostic output. Preserve receipts, original backups and staging files. Earlier successful steps may already have changed files.'
    if ($message -match '(?:port|Port) (\d+).*(?:occupied|in use|closed|free|listener)') {
        $port=$Matches[1]
        $issueTitle.Text="MAINTENANCE PORT $port"
        $guidance='Maintenance needs all local game listeners stopped. Use Check maintenance ports to identify active ports. Save and stop the owning server normally, close the game client, then retry. Inspect Get-NetTCPConnection -State Listen for OwningProcess. Do not start the server or change firewall rules for maintenance.'
    } elseif ($message -match 'maintenance ports|listener table query|Cannot query Windows maintenance') {
        $issueTitle.Text='PORT STATUS UNKNOWN'
        $guidance='Windows could not confirm that maintenance ports are free. Inspect Get-NetTCPConnection -State Listen. Leave the game and server stopped; retry after the query works.'
    } elseif ($message -match 'receipt|changed externally|mixed native|legacy-owned') {
        $issueTitle.Text='SETTINGS / RECOVERY CONFLICT'
        $guidance='A recorded prior state or external change needs review. Keep all receipts. Do not overwrite unrelated preferences or the shared CACHEFOLDER. Retry only the matching recovery operation.'
    } elseif ($message -match 'content|extractor|bundle') {
        $issueTitle.Text='CONTENT VERIFICATION'
        $guidance='The full extracted bundle must match the selected client and authored inputs. The taxonomy preview is not a complete content bundle. Use established content preparation when required.'
    } elseif ($message -match 'hash|pinned|unknown .*state|stage|archive') {
        $issueTitle.Text='FILE INTEGRITY / STAGING'
        $guidance='A pinned file, backup or staging file needs verification. Run Plan client preparation and the dry run. Preserve original backups and unknown stages; do not replace or delete them blindly.'
    } elseif ($message -match 'Select your separate|Invalid client|Missing client') {
        $issueTitle.Text='SELECT OFFLINE CLIENT'
        $guidance='In Play & server, browse to the separate tq-offline folder for build 3720952. Do not select the live Tranquility installation.'
    }
    $detail=if ($message.Length -gt 2400) { $message.Substring(0,2400)+' [truncated]' } else { $message }
    $issueText.Text=($action+$nl+$nl+$detail+$nl+$nl+'RECOVERY'+$nl+$guidance) -replace '\r?\n',$nl
    $status.Text='ACTION STOPPED  /  Remaining queued steps were skipped. Review recovery guidance.'
}
function Reflow-Page($flow) {
    if ($flow.ClientSize.Width -lt 100) { return }
    $width=[Math]::Max(180,$flow.ClientSize.Width-$flow.Padding.Horizontal-25)
    $half=[Math]::Max(180,[int][Math]::Floor(($width-18)/2))
    $flow.SuspendLayout()
    try {
        foreach ($control in $flow.Controls) {
            if ($control -is [Windows.Forms.Button]) {
                $control.Width=if ($width -ge 450) { $half } else { $width-10 }
                $flow.SetFlowBreak($control,$false)
            } else {
                if ($control -is [Windows.Forms.Label]) { $control.MaximumSize=New-Object Drawing.Size(($width-10),0) }
                elseif ($control -is [Windows.Forms.TextBox]) { $control.Width=$width-10 }
                elseif ($control -is [Windows.Forms.FlowLayoutPanel]) { $control.Width=$width-10 }
                elseif ($control -is [Windows.Forms.ComboBox]) { $control.Width=[Math]::Min($width-10,420) }
                $flow.SetFlowBreak($control,$true)
            }
        }
    } finally { $flow.ResumeLayout() }
}
function Set-Busy([bool]$busy) {
    $idle = -not $busy -and $null -eq $script:session -and -not $script:recovery
    foreach ($button in $script:buttons) { $button.Enabled = $idle }
    $inspectPorts.Enabled = -not $busy -and $null -eq $script:session
    $sessionIndicator.Text = if ($null -eq $script:session) { 'SERVER  /  STOPPED'+$nl+'Pinned client build 3720952' } elseif ($script:ready) { 'SERVER  /  VERIFIED'+$nl+"Owned PID $script:serverPid" } else { 'SERVER  /  STARTING OR STOPPING'+$nl+'Awaiting ownership verification' }
    $clientPath.ReadOnly = -not $idle
    $portraitPath.ReadOnly = -not $idle
    $logPath.ReadOnly = -not $idle
    $portraitEnabled.Enabled = $idle
    $signup.Enabled = $idle
    $modeBox.Enabled = $idle
    $adminReady = $null -ne $script:session -and $script:mode -ne 'solo' -and $script:ready -and -not $script:stopping -and -not $busy
    $botStart.Enabled = $adminReady -and $script:botPid -eq 0 -and -not $script:botPending
    $botStop.Enabled = $adminReady -and $script:botPid -ne 0 -and -not $script:botPending
    $dashboard.Enabled = $adminReady
    foreach ($b in $adminButtons) { $b.Enabled = $adminReady }
    foreach ($b in $botActionButtons) { $b.Enabled = $adminReady -and $script:botPid -ne 0 -and -not $script:botPending }
    $restartGroup.Enabled = $adminReady -and $script:mode -eq 'admin' -and $script:botPid -ne 0 -and -not $script:botPending
    foreach ($field in $devFields) { $field.Enabled = $adminReady -and $script:mode -eq 'dev' }
    $groupBox.Enabled = $adminReady -or $idle
    $presetMode.Enabled = $idle
    foreach ($b in $presetButtons) { $b.Enabled = $idle }
    if ($idle) { foreach ($field in $devFields) { $field.Enabled = $presetMode.SelectedIndex -eq 1 } }
    $portraitHealth.Enabled = $null -ne $script:session -and $script:portraitPid -ne 0 -and -not $busy -and -not $script:stopping
    $portraitPreview.Enabled = $portraitHealth.Enabled
    $portraitId.Enabled = $portraitHealth.Enabled
    $serverLogButton.Enabled = -not [string]::IsNullOrEmpty($script:serverLogPath)
    $botLogButton.Enabled = -not [string]::IsNullOrEmpty($script:botLogPath)
    $copyLog.Enabled = $log.TextLength -gt 0
    $clearLog.Enabled = $true
    $startServer.Enabled = $idle
    $stopServer.Enabled = $null -ne $script:session -and -not $script:stopping
    $canPlay = $null -ne $script:session -and $script:ready -and -not $script:stopping -and -not $script:clientPending -and $script:clientPid -eq 0 -and -not $busy
    $loginButton.Enabled = $canPlay
    $accountBox.Enabled = $canPlay
    $passwordBox.Enabled = $canPlay
    $closeClient.Enabled = $null -ne $script:session -and $script:clientPid -ne 0 -and -not $script:stopping -and -not $script:clientPending
    if ($null -ne $script:session) { $timer.Interval = 500 }
    elseif ($busy) { $timer.Interval = 200 }
    else { $timer.Stop() }
}
function Start-Next {
    if ($script:queue.Count -eq 0) {
        Set-Busy $false
        if ($null -eq $script:session) { $status.ForeColor=$cyan; $status.Text = 'COMPLETE  /  Selected native commands returned success.' }
        return
    }
    $script:current = $script:queue.Dequeue()
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $binary
    $info.WorkingDirectory = $root
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = New-Object Text.UTF8Encoding($false)
    $info.StandardErrorEncoding = New-Object Text.UTF8Encoding($false)
    $info.Arguments = (($script:current.Argv | ForEach-Object { Quote-Arg ([string]$_) }) -join ' ')
    $p = New-Object Diagnostics.Process
    $p.StartInfo = $info
    if (-not $p.Start()) { throw 'Native command could not start' }
    $script:active = @{Process=$p; Out=$p.StandardOutput.ReadToEndAsync(); Err=$p.StandardError.ReadToEndAsync(); Clock=[Diagnostics.Stopwatch]::StartNew()}
    $status.ForeColor=$cyan
    $status.Text = 'RUNNING  /  ' + $script:current.Label + ' ...'
}
function Queue-Run([object[]]$jobs) {
    if ($null -ne $script:active) { return }
    try {
        $script:queue.Clear()
        foreach ($job in $jobs) { $script:queue.Enqueue($job) }
        Set-Busy $true
        $timer.Start()
        Start-Next
    } catch {
        $script:queue.Clear()
        Set-Busy $false
        Show-Recovery $_.Exception.Message 'Unable to start operation'
        Add-Log $_.Exception.Message
    }
}
function Job([string]$label,[string[]]$argv,[string]$kind='') {
    return @{Label=$label; Argv=$argv; Kind=$kind}
}
function Selected-Client {
    if ([string]::IsNullOrWhiteSpace($clientPath.Text)) { throw 'Select your separate tq-offline client folder first.' }
    return $clientPath.Text
}
function Browse-Folder($target) {
    $dialog = New-Object Windows.Forms.FolderBrowserDialog
    try { if ($dialog.ShowDialog($form) -eq [Windows.Forms.DialogResult]::OK) { $target.Text = $dialog.SelectedPath } }
    finally { $dialog.Dispose() }
}
function Try-UI([scriptblock]$action) {
    try { & $action } catch { Show-Recovery $_.Exception.Message 'Action unavailable'; Add-Log $_.Exception.Message }
}
$play = New-Page 'Play & server'
New-Label $play 'Select your separate pinned 3720952 offline client.'
$clientPath = New-PathBox $play 'clientPath'
New-Button $play 'browseClient' 'Browse client folder' { Browse-Folder $clientPath }
New-Button $play 'readClient' 'Load remembered folder' { Queue-Run @((Job 'Read client preference' @('prefs-read',$root,'client') 'client')) }
New-Button $play 'saveClient' 'Remember client folder' { Try-UI { Queue-Run @((Job 'Save folder preference' @('prefs-write',$root,'client',(Selected-Client),'0'))) } }
New-Button $play 'verifyBundle' 'Verify local content bundle' { Try-UI { Queue-Run @((Job 'Verify bundle and client sources' @('bundle-verify-client',$root,(Selected-Client)))) } }
$signup = New-Object Windows.Forms.CheckBox
$signup.Text = 'Allow new local accounts'
$signup.Checked = $true
$signup.AutoSize = $true
$play.Controls.Add($signup)
New-Label $play 'Session mode (developer world has separate saves)'
$modeBox = New-Object Windows.Forms.ComboBox
$modeBox.DropDownStyle = 'DropDownList'
$modeBox.Width = 420
[void]$modeBox.Items.AddRange([object[]]@('Solo production','Production administration','Developer world'))
$modeBox.SelectedIndex = 0
$play.Controls.Add($modeBox)
$runtimeStats = New-Object Windows.Forms.Label
$runtimeStats.AutoSize = $true
$runtimeStats.Text = 'Server stopped | Bots stopped'
$play.Controls.Add($runtimeStats)
New-Button $play 'startServer' 'Start local server (Rust owner)' { Try-UI { Start-Session } }
$startServer = $script:buttons[$script:buttons.Count-1]
New-Button $play 'stopServer' 'Save and stop server' { Try-UI { Stop-Session } }
$stopServer = $script:buttons[$script:buttons.Count-1]
$stopServer.Enabled = $false
New-Label $play 'Local account name and password (not saved).'
$accountBox = New-PathBox $play 'account'
$accountBox.MaxLength = 24
$passwordBox = New-PathBox $play 'password'
$passwordBox.UseSystemPasswordChar = $true
$passwordBox.MaxLength = 512
New-Button $play 'login' 'Verify and play' { Try-UI { Start-Client } }
$loginButton = $script:buttons[$script:buttons.Count-1]
New-Button $play 'closeClient' 'Close owned game client' { Try-UI { Close-Client } }
$closeClient = $script:buttons[$script:buttons.Count-1]
$loginButton.Enabled = $false
$closeClient.Enabled = $false
$accountBox.Enabled = $false
$passwordBox.Enabled = $false
New-Label $play 'Production and developer modes are isolated. Open Bots & admin for controls.'
$setup = New-Page 'Client setup'
New-Label $setup 'CLIENT PREPARATION  /  Plan and verify before making changes. Close all local game processes for maintenance.'
New-Button $setup 'prepareNative' 'Prepare / resume pinned files (native)' { Try-UI {
    $c=Selected-Client
    if ([Windows.Forms.MessageBox]::Show('Close all clients and servers first. Prepare only the separate tq-offline copy? Verified original backups are retained. Interrupted valid stages can be resumed. Native preferences will be prepared too. The next prompt asks separately for current-user cache registry consent. Semantic content still requires an existing verified bundle.','Confirm native preparation','YesNo','Warning') -eq 'Yes') {
        if ([Windows.Forms.MessageBox]::Show('Set the current-user EVEONLINE CACHEFOLDER to the selected offline client parent? This shared setting can affect other EVE installations. The previous value will be preserved.','Confirm current-user registry change','YesNo','Warning') -ne 'Yes') { return }
        Queue-Run @((Job 'Native file transaction' @('client-apply-files',$root,$c,'confirm-closed-and-copy-write') 'mutation'),(Job 'Verify prepared files and resources' @('client-verify',$root,$c)),(Job 'Prepare selected offline preferences' @('client-prefs-apply',$root,$c,'confirm-closed-and-copy-write') 'mutation'),(Job 'Configure current-user cache' @('client-cache-apply',$root,$c,'confirm-closed-and-cache-write') 'mutation'),(Job 'Check local preferences and registry' @('client-settings-verify',$root,$c)),(Job 'Verify content provenance' @('bundle-verify-client',$root,$c)))
    }
} }
New-Button $setup 'restorePrefs' 'Restore native / legacy preferences' { Try-UI {
    $c=Selected-Client
    if ([Windows.Forms.MessageBox]::Show('Close all clients and servers. Restore preferences from native or supported legacy receipts? External changes to owned values cause refusal.','Confirm preference restore','YesNo','Warning') -eq 'Yes') {
        Queue-Run @((Job 'Restore selected offline preferences' @('client-prefs-restore',$root,$c,'confirm-closed-and-copy-write') 'mutation'))
    }
} }
New-Button $setup 'restoreCache' 'Restore native / legacy cache registry' { Try-UI {
    $c=Selected-Client
    if ([Windows.Forms.MessageBox]::Show('Close all clients and servers. Restore the previous current-user CACHEFOLDER only if it still matches the selected receipt? Other registry values are untouched.','Confirm cache restore','YesNo','Warning') -eq 'Yes') {
        Queue-Run @((Job 'Restore current-user cache registry' @('client-cache-restore',$root,$c,'confirm-closed-and-cache-write') 'mutation'))
    }
} }
New-Button $setup 'semanticTaxonomy' 'Extract native taxonomy preview' { Try-UI {
    $c=Selected-Client
    if ([Windows.Forms.MessageBox]::Show('Read only the pinned group, category and type resources into a separate local out directory? Close all game processes first. This does not replace the existing full content bundle.','Native semantic extraction preview','YesNo','Information') -eq 'Yes') {
        Queue-Run @((Job 'Native group/category/type semantic extraction' @('semantic-taxonomy',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
    }
} }
New-Button $setup 'semanticDogma' 'Extract native dogma / skills preview' { Try-UI {
    $c=Selected-Client
    if ([Windows.Forms.MessageBox]::Show('Extract attributes, effects, modifiers and required skills from pinned local resources into a separate out directory? Close game processes first. This does not replace runtime content.','Native dogma preview','YesNo','Information') -eq 'Yes') {
        Queue-Run @((Job 'Native dogma and skills extraction' @('semantic-dogma',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
    }
} }
New-Button $setup 'semanticLocalization' 'Extract native English localization' { Try-UI {
    $c=Selected-Client
    if ([Windows.Forms.MessageBox]::Show('Decode pinned English message IDs and raw text into a separate local out directory? This is data-only; localization tokens are not evaluated and runtime content is not replaced. Close game processes first.','Native localization preview','YesNo','Information') -eq 'Yes') {
        Queue-Run @((Job 'Native English localization extraction' @('semantic-localization',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
    }
} }
New-Button $setup 'semanticLocalized' 'Extract localized ship & item names' { Try-UI {
    $c=Selected-Client
    if ([Windows.Forms.MessageBox]::Show('Join the pinned category, group and item type data to verified English message IDs? The output is a separate local preview, not runtime content. Keep game processes stopped.','Localized taxonomy preview','YesNo','Information') -eq 'Yes') {
        Queue-Run @((Job 'Native localized taxonomy extraction' @('semantic-localized',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
    }
} }
New-Button $setup 'semanticClassic' 'Extract classic FSD preview' { Try-UI {
    $c=Selected-Client
    if ([Windows.Forms.MessageBox]::Show('Read embedded classic FSD schemas and primary rows for the solar-system and asteroid-count tables? Keep game processes stopped. Outputs are local previews only.','Classic FSD preview','YesNo','Information') -eq 'Yes') {
        Queue-Run @((Job 'Native classic FSD extraction' @('semantic-classic',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
    }
} }
New-Button $setup 'stockPlan' 'Qualify patch generation from original backups' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Stock backup generation (read only)' @('client-stock-plan',$root,$c) 'mutation'))
} }
New-Button $setup 'semanticPipeline' 'Run native semantic previews (all)' { Try-UI {
    $c=Selected-Client
    if ([Windows.Forms.MessageBox]::Show('Run localized taxonomy, dogma and classic FSD previews sequentially? The existing runtime bundle stays unchanged. This is not full runtime generation.','Native semantic preview pipeline','YesNo','Information') -eq 'Yes') {
        $id=[Guid]::NewGuid().ToString('N')
        Queue-Run @((Job 'Localized taxonomy' @('semantic-localized',$root,$c,$id) 'mutation'),(Job 'Dogma and required skills' @('semantic-dogma',$root,$c,$id) 'mutation'),(Job 'Runtime-format types' @('semantic-types',$root,$c,$id) 'mutation'),(Job 'Runtime-format skills' @('semantic-skills',$root,$c,$id) 'mutation'),(Job 'Classic FSD primary rows' @('semantic-classic',$root,$c,$id) 'mutation'),(Job 'Runtime-format universe' @('semantic-universe',$root,$c,$id) 'mutation'),(Job 'Runtime-format belts' @('semantic-belts',$root,$c,$id) 'mutation'),(Job 'Runtime-format PI' @('semantic-planets',$root,$c,$id) 'mutation'))
    }
} }
New-Button $setup 'conversionCheck' 'Check native launcher migration readiness' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Verify prepared installation and full existing runtime bundle' @('native-conversion-check',$root,$c) 'mutation'))
} }
New-Button $setup 'classicMore' 'Extract additional classic sidecars & indexes' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Additional classic sidecars' @('semantic-classic-more',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'runtimeCatalogue' 'Generate market catalogue & agent tables' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native market and foundational agent tables' @('semantic-catalogue',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'nativeCoverage' 'Audit missing native content writers' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Compare native writers with verified runtime manifest' @('native-content-coverage',$root,$c) 'mutation'))
} }
New-Button $setup 'runtimeNpcStations' 'Generate NPC content & station operations' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native NPC and station operation tables' @('semantic-npc-stations',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'runtimeDungeonGeometry' 'Generate dungeon geometry & NPC spawns' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native dungeon geometry and spawn tables' @('semantic-dungeon-geometry',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'runtimeDungeonResources' 'Generate dungeon resources & room rocks' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native dungeon resources and room rocks' @('semantic-dungeon-resources',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'runtimeIndustry' 'Generate fighters, warfare buffs & blueprints' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native fighters, buffs and industry inputs' @('semantic-industry',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'runtimeExtensions' 'Generate wallet, deployables, moon & SKINs' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native registered sections preview' @('semantic-extensions',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'runtimeBuiltins' 'Build and verify native core content stage' { Try-UI {
    $c=Selected-Client
    if ([Windows.Forms.MessageBox]::Show('Generate all four built-in runtime sections, verify their receipts and consolidate ninety files including selected registered sections? Existing out/content will not be replaced. All registered writer implementations are present; full parity and publication are still separate.','Native built-in content stage','YesNo','Information') -eq 'Yes') {
        Queue-Run @((Job 'Assemble verified native built-in content stage' @('semantic-builtins',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
    }
} }
New-Button $setup 'runtimeBelts' 'Generate runtime-format asteroid belts' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native asteroid belt runtime section' @('semantic-belts',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'runtimePlanets' 'Generate runtime-format planetary industry' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native PI runtime section' @('semantic-planets',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'runtimeUniverse' 'Generate runtime-format universe data' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native runtime-format universe preview' @('semantic-universe',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'runtimeTypes' 'Generate runtime-format ship & item data' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native runtime-format type preview' @('semantic-types',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'runtimeSkills' 'Generate runtime-format skills preview' { Try-UI {
    $c=Selected-Client
    Queue-Run @((Job 'Native runtime-format skills preview' @('semantic-skills',$root,$c,[Guid]::NewGuid().ToString('N')) 'mutation'))
} }
New-Button $setup 'patchPlan' 'Generate and verify pinned files (dry run)' { Try-UI { $c=Selected-Client; Queue-Run @((Job 'Native binary generation check' @('client-patch-plan',$root,$c))) } }
New-Button $setup 'planClient' 'Plan client preparation' { Try-UI { $c=Selected-Client; Queue-Run @((Job 'Inspect pinned file states' @('client-maintenance-plan',$root,$c)),(Job 'Inspect client settings' @('client-settings-plan',$root,$c))) } }
New-Button $setup 'verifyClient' 'Verify prepared client' { Try-UI { $c=Selected-Client; Queue-Run @((Job 'Verify client and settings' @('client-launch-verify',$root,$c)),(Job 'Verify content provenance' @('bundle-verify-client',$root,$c))) } }
New-Button $setup 'restoreOriginals' 'Restore original client files (native)' { Try-UI {
    $c = Selected-Client
    $message = "Restore verified original files in this separate offline copy? Close ALL game clients and servers first. Original backups are retained. Preferences and registry are NOT restored by this action."
    if ([Windows.Forms.MessageBox]::Show($message,'Confirm offline copy restore','YesNo','Warning') -eq [Windows.Forms.DialogResult]::Yes) {
        Queue-Run @((Job 'Inspect original backups' @('client-maintenance-plan',$root,$c)),(Job 'Restore pinned original files' @('client-restore-files',$root,$c,'confirm-closed-and-copy-write') 'restore'))
    }
} }
New-Label $setup 'Native files, preferences and registry have separate receipt-backed restore actions. Supported legacy receipts can also be restored. Semantic extraction still requires the established tools.'
$bots = New-Page 'Bots & admin'
New-Label $bots 'Select Production administration or Developer world before starting. Production workers use closed, bounded mode.'
New-Button $bots 'startBots' 'Start owned bot worker' { Try-UI { Start-Bots } }
$botStart = $script:buttons[$script:buttons.Count-1]
New-Button $bots 'stopBots' 'Save and stop bot worker' { Try-UI { Stop-Bots } }
$botStop = $script:buttons[$script:buttons.Count-1]
New-Button $bots 'dashboard' 'Open verified local dashboard' { Try-UI { Open-Dashboard } }
$dashboard = $script:buttons[$script:buttons.Count-1]
$botStart.Enabled = $false
$botStop.Enabled = $false
$dashboard.Enabled = $false
New-Label $bots 'Group name (production: 3-16 letters). Developer-only fields are enabled only for the isolated developer world.'
$groupBox = New-PathBox $bots 'groupName'
$groupBox.Width = 220
$groupBox.MaxLength = 48
$groupBox.Text = 'Miner'
New-Label $bots 'Developer loadout: side, role, count, skills, ship, optional system ID'
$devRow = New-Object Windows.Forms.FlowLayoutPanel
$devRow.AutoSize = $true
$devRow.WrapContents = $true
$devRow.Width = 850
$bots.Controls.Add($devRow)
$devFields = @()
foreach ($spec in @(@('side','red'),@('role','mine'),@('count','3'),@('skills','role'),@('ship','Hulk'),@('system',''))) {
    $field = New-Object Windows.Forms.TextBox
    $field.Name = $spec[0]
    $field.Text = $spec[1]
    $field.Width = 105
    $field.MaxLength = 48
    $field.Enabled = $false
    $devRow.Controls.Add($field)
    $devFields += $field
}
$adminButtons = @()
$botActionButtons = @()
New-Button $bots 'adminStatus' 'Refresh server status' { Try-UI { Queue-Admin 'status' @() } }
$adminButtons += $script:buttons[$script:buttons.Count-1]
New-Button $bots 'saveWorld' 'Save world now' { Try-UI { Queue-Admin 'save' @() } }
$adminButtons += $script:buttons[$script:buttons.Count-1]
New-Button $bots 'listGroups' 'List bot groups' { Try-UI { Queue-Admin 'list' @() } }
$botActionButtons += $script:buttons[$script:buttons.Count-1]
New-Button $bots 'spawnGroup' 'Spawn group / production miner' { Try-UI {
    $fields = @($groupBox.Text.Trim())
    if ($script:mode -eq 'dev') {
        $fields += @($devFields[0..4] | ForEach-Object { $_.Text.Trim() })
        if ($devFields[5].Text.Trim()) { $fields += $devFields[5].Text.Trim() }
    }
    Queue-Admin 'spawn' $fields
} }
$botActionButtons += $script:buttons[$script:buttons.Count-1]
New-Button $bots 'restartGroup' 'Restart existing production miner' { Try-UI {
    if ([Windows.Forms.MessageBox]::Show('Restart an offline existing miner, preserving its character and assets?','Confirm restart','YesNo','Warning') -eq 'Yes') { Queue-Admin 'restart' @($groupBox.Text.Trim()) }
} }
$restartGroup = $script:buttons[$script:buttons.Count-1]
New-Button $bots 'pauseGroup' 'Pause group' { Try-UI { Queue-Admin 'pause' @($groupBox.Text.Trim()) } }
$botActionButtons += $script:buttons[$script:buttons.Count-1]
New-Button $bots 'resumeGroup' 'Resume group' { Try-UI { Queue-Admin 'resume' @($groupBox.Text.Trim()) } }
$botActionButtons += $script:buttons[$script:buttons.Count-1]
New-Button $bots 'despawnGroup' 'Despawn selected group' { Try-UI {
    if ([Windows.Forms.MessageBox]::Show('Despawn this group? Developer units may be removed.','Confirm despawn','YesNo','Warning') -eq 'Yes') { Queue-Admin 'despawn' @($groupBox.Text.Trim()) }
} }
$botActionButtons += $script:buttons[$script:buttons.Count-1]
foreach ($b in ($adminButtons + $botActionButtons + @($restartGroup))) { $b.Enabled = $false }
$groupBox.Enabled = $false
$adminResult = New-Object Windows.Forms.TextBox
$adminResult.Multiline = $true
$adminResult.ReadOnly = $true
$adminResult.ScrollBars = 'Vertical'
$adminResult.Size = New-Object Drawing.Size(780,150)
$bots.Controls.Add($adminResult)
New-Label $bots 'Actions use the server API and its existing permissions/rate limits. No admin token is displayed or stored by the GUI.'
New-Label $bots 'Saved preset (one per world mode; edit while stopped)'
$presetMode = New-Object Windows.Forms.ComboBox
$presetMode.DropDownStyle = 'DropDownList'
[void]$presetMode.Items.AddRange([object[]]@('Production','Developer'))
$presetMode.SelectedIndex = 0
$bots.Controls.Add($presetMode)
$presetMode.Add_SelectedIndexChanged({ if ($null -eq $script:session -and $null -eq $script:active) { foreach ($field in $devFields) { $field.Enabled = $presetMode.SelectedIndex -eq 1 } } })
$presetButtons = @()
New-Button $bots 'presetSave' 'Save current bot preset' { Try-UI {
    $m = @('prod','dev')[$presetMode.SelectedIndex]
    $fields = @($groupBox.Text.Trim())
    if ($m -eq 'dev') { $fields += @($devFields | ForEach-Object { $_.Text.Trim() }) }
    Queue-Run @((Job 'Save bot preset' (@('bot-preset-write',$root,$m)+$fields) 'mutation'))
} }
$presetButtons += $script:buttons[$script:buttons.Count-1]
New-Button $bots 'presetLoad' 'Load saved bot preset' { Try-UI {
    $m = @('prod','dev')[$presetMode.SelectedIndex]
    Queue-Run @((Job 'Read bot preset' @('bot-preset-read',$root,$m) 'preset'))
} }
$presetButtons += $script:buttons[$script:buttons.Count-1]
$portraits = New-Page 'Portraits'
New-Label $portraits 'Remember an existing local portrait library (no images are copied).'
$portraitPath = New-PathBox $portraits 'portraitPath'
$portraitEnabled = New-Object Windows.Forms.CheckBox
$portraitEnabled.Text = 'Start optional local portrait service with server'
$portraitEnabled.AutoSize = $true
$portraits.Controls.Add($portraitEnabled)
New-Button $portraits 'browsePortraits' 'Browse portrait library' { Browse-Folder $portraitPath }
New-Button $portraits 'readPortraits' 'Load portrait preference' { Queue-Run @((Job 'Read portrait preference' @('prefs-read',$root,'portrait') 'portrait')) }
New-Button $portraits 'savePortraits' 'Remember portrait preference' { Queue-Run @((Job 'Save portrait preference' @('prefs-write',$root,'portrait',$portraitPath.Text,([int]$portraitEnabled.Checked).ToString()))) }
New-Button $portraits 'scanPortraits' 'Check local portrait coverage (Rust)' { Try-UI {
    if ([string]::IsNullOrWhiteSpace($portraitPath.Text)) { throw 'Select a local portrait folder first.' }
    $worldFile = if ($modeBox.SelectedIndex -eq 2) { 'var/windows/dev/world.dat' } else { 'var/windows/world.dat' }
    Queue-Run @((Job 'Native portrait coverage scan' @('portrait-summary',$portraitPath.Text,(Join-Path $root 'out/content'),(Join-Path $root $worldFile))))
} }
$portraitStatus = New-Object Windows.Forms.Label
$portraitStatus.AutoSize = $true
$portraitStatus.Text = 'Portrait service stopped'
$portraits.Controls.Add($portraitStatus)
New-Label $portraits 'Optional exclusive 127.0.0.1:8091 service starts with the selected world. Coverage is indexed once before startup; missing images do not prevent normal gameplay.'
New-Label $portraits 'Preview a matched character ID using the verified local listener (opens browser)'
$portraitId = New-PathBox $portraits 'portraitId'
$portraitId.Width = 180
$portraitId.MaxLength = 19
New-Button $portraits 'portraitHealth' 'Check portrait service health' { Try-UI { Queue-Run @((Job 'Verify portrait listener' @('listener-owned','8091',$script:portraitPid.ToString()) 'portrait-health')) } }
$portraitHealth = $script:buttons[$script:buttons.Count-1]
New-Button $portraits 'portraitPreview' 'Preview matched portrait' { Try-UI {
    if ($portraitId.Text -notmatch '^[1-9][0-9]{0,18}$') { throw 'Enter a numeric character ID.' }
    Queue-Run @((Job 'Verify portrait listener' @('listener-owned','8091',$script:portraitPid.ToString()) 'portrait-preview'))
} }
$portraitPreview = $script:buttons[$script:buttons.Count-1]
$portraitHealth.Enabled = $false
$portraitPreview.Enabled = $false
$portraitId.Enabled = $false
$backups = New-Page 'Backups & storage'
New-Label $backups 'Stopped world snapshots. Optional paired private-state snapshots stay in the protected Windows profile. Close all game clients and servers.'
$backupMode = New-Object Windows.Forms.ComboBox
$backupMode.DropDownStyle = 'DropDownList'
[void]$backupMode.Items.AddRange([object[]]@('Production world','Developer world'))
$backupMode.SelectedIndex = 0
$backups.Controls.Add($backupMode)
New-Button $backups 'backupWorld' 'Create verified world snapshot' { Try-UI {
    $m=@('prod','dev')[$backupMode.SelectedIndex]; $id=[Guid]::NewGuid().ToString('N')
    Queue-Run @((Job 'Create stopped-world snapshot' @('world-backup',$root,$m,$id) 'mutation'))
} }
New-Button $backups 'backupPrivate' 'Create world + private-state snapshot' { Try-UI {
    $m=@('prod','dev')[$backupMode.SelectedIndex]; $id=[Guid]::NewGuid().ToString('N')
    if ([Windows.Forms.MessageBox]::Show('Close all clients, bots and servers. Create a world snapshot and separately preserve persistent private controls in the ACL-protected Windows profile?','Confirm paired snapshot','YesNo','Warning') -eq 'Yes') {
        Queue-Run @((Job 'Create stopped-world snapshot' @('world-backup',$root,$m,$id) 'mutation'),(Job 'Create protected private snapshot' @('private-backup',$root,$m,$id,'confirm-stopped-private-snapshot') 'mutation'))
    }
} }
New-Button $backups 'listBackups' 'List world snapshots' { Try-UI { Queue-Run @((Job 'List selected world snapshots' @('world-backups',$root,(@('prod','dev')[$backupMode.SelectedIndex])))) } }
New-Label $backups 'Snapshot ID to restore (current world will be backed up first)'
$backupId = New-PathBox $backups 'snapshotId'
$backupId.MaxLength=32
New-Button $backups 'restoreWorld' 'Restore verified world snapshot' { Try-UI {
    $id=$backupId.Text.Trim()
    if ($id -notmatch '^[0-9a-fA-F]{32}$') { throw 'Enter a snapshot ID from List world snapshots.' }
    if ([Windows.Forms.MessageBox]::Show('Replace selected stopped world with this verified snapshot? The current world will be preserved first.','Confirm restore','YesNo','Warning') -eq 'Yes') {
        Queue-Run @((Job 'Restore stopped-world snapshot' @('world-restore',$root,(@('prod','dev')[$backupMode.SelectedIndex]),$id,[Guid]::NewGuid().ToString('N'),'confirm-stopped-world-restore') 'mutation'))
    }
} }
New-Label $backups 'Private recovery: first restore the matching world snapshot. Enter or retain the safety ID for a retry. Only persistent accounts/bots/admin files are restored.'
$privateSafety = New-PathBox $backups 'privateSafetyId'
$privateSafety.MaxLength=32
New-Button $backups 'restorePrivate' 'Restore matching private-state snapshot' { Try-UI {
    $id=$backupId.Text.Trim().ToLowerInvariant()
    if ($id -notmatch '^[0-9a-f]{32}$') { throw 'Enter the paired world snapshot ID.' }
    if (-not $privateSafety.Text.Trim()) { $privateSafety.Text=[Guid]::NewGuid().ToString('N') }
    $safety=$privateSafety.Text.Trim().ToLowerInvariant()
    if ($safety -notmatch '^[0-9a-f]{32}$' -or $safety -eq $id) { throw 'Distinct valid safety ID required.' }
    if ([Windows.Forms.MessageBox]::Show('Restore only the matching private snapshot after restoring its world? Current private files are saved in a safety snapshot; retain this safety ID for retry. All game processes must be stopped.','Confirm private restoration','YesNo','Warning') -eq 'Yes') {
        Queue-Run @((Job 'Restore verified matching private state' @('private-restore',$root,(@('prod','dev')[$backupMode.SelectedIndex]),$id,$safety,'confirm-matching-world-private-restore') 'mutation'))
    }
} }
New-Button $backups 'logInventory' 'Measure session log storage' { Queue-Run @((Job 'Managed log inventory' @('log-inventory',$root))) }
New-Label $backups 'Archive a named server-<id>.log or bots-<id>.log; no automatic deletion'
$archiveName = New-PathBox $backups 'archiveName'
New-Button $backups 'archiveLog' 'Archive selected stopped session log' { Try-UI {
    Queue-Run @((Job 'Archive managed log without deleting data' @('log-archive',$root,$archiveName.Text.Trim()) 'mutation'))
} }
New-Label $backups 'Stopped-server log retention: archive logs older than the selected days, always retaining the newest N per role. No deletion.'
$retentionDays = New-Object Windows.Forms.NumericUpDown
$retentionDays.Minimum=1; $retentionDays.Maximum=3650; $retentionDays.Value=30
$backups.Controls.Add($retentionDays)
$retentionKeep = New-Object Windows.Forms.NumericUpDown
$retentionKeep.Minimum=1; $retentionKeep.Maximum=1000; $retentionKeep.Value=10
$backups.Controls.Add($retentionKeep)
New-Button $backups 'retentionPlan' 'Preview log retention policy' { Try-UI {
    Queue-Run @((Job 'Preview stopped-log retention' @('log-retention-plan',$root,([int]$retentionDays.Value).ToString(),([int]$retentionKeep.Value).ToString())))
} }
New-Button $backups 'retentionApply' 'Apply log retention (archive only)' { Try-UI {
    if ([Windows.Forms.MessageBox]::Show('Archive eligible managed logs? All clients and servers must be stopped. No log contents will be deleted.','Confirm retention','YesNo','Warning') -eq 'Yes') {
        Queue-Run @((Job 'Apply stopped-log retention' @('log-retention-apply',$root,([int]$retentionDays.Value).ToString(),([int]$retentionKeep.Value).ToString(),'confirm-stopped-log-archive') 'mutation'))
    }
} }
New-Button $backups 'diskSpace' 'Check free space on build drive' { Try-UI {
    $drive = New-Object IO.DriveInfo([IO.Path]::GetPathRoot($root))
    Add-Log ('Free build drive: {0:N2} GiB of {1:N2} GiB' -f ($drive.AvailableFreeSpace/1GB),($drive.TotalSize/1GB))
} }
$diagnostics = New-Page 'Runtime & diagnostics'
New-Label $diagnostics 'Select a log to read its last 12,000 bytes. Output is local and may be sensitive.'
$logPath = New-PathBox $diagnostics 'logPath'
New-Button $diagnostics 'browseLog' 'Browse log file' {
    $dialog = New-Object Windows.Forms.OpenFileDialog
    $dialog.InitialDirectory = $root
    $dialog.Filter = 'Log files (*.log)|*.log'
    try { if ($dialog.ShowDialog($form) -eq [Windows.Forms.DialogResult]::OK) { $logPath.Text = $dialog.FileName } }
    finally { $dialog.Dispose() }
}
New-Button $diagnostics 'tailLog' 'Read bounded log tail' { Queue-Run @((Job 'Read log tail' @('log-tail',$logPath.Text,'12000'))) }
New-Button $diagnostics 'clearLog' 'Clear displayed output' { $log.Clear() }
$clearLog = $script:buttons[$script:buttons.Count-1]
New-Button $diagnostics 'serverLog' 'Show current / last server log' { $script:logChoice = 'server'; $script:logSignature = ''; if ($null -eq $script:session) { Show-SessionLog } }
$serverLogButton = $script:buttons[$script:buttons.Count-1]
New-Button $diagnostics 'botLog' 'Show current / last bot log' { $script:logChoice = 'bot'; $script:logSignature = ''; if ($null -eq $script:session) { Show-SessionLog } }
$botLogButton = $script:buttons[$script:buttons.Count-1]
New-Button $diagnostics 'copyLog' 'Copy displayed log (may contain private data)' { if ($log.TextLength) { [Windows.Forms.Clipboard]::SetText($log.Text) } }
$copyLog = $script:buttons[$script:buttons.Count-1]
$serverLogButton.Enabled = $false
$botLogButton.Enabled = $false
$copyLog.Enabled = $false
# The persistent Rust session owns the server process. Closing the pipe is
# cooperative shutdown; no GUI action force-kills the server or supervisor.
function Start-Session {
    if ($null -ne $script:session -or $null -ne $script:active -or $script:recovery) { return }
    $client = Selected-Client
    $id = [Guid]::NewGuid().ToString('N')
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $binary
    $info.WorkingDirectory = $root
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = New-Object Text.UTF8Encoding($false)
    $info.StandardErrorEncoding = New-Object Text.UTF8Encoding($false)
    $mode = @('solo','admin','dev')[$modeBox.SelectedIndex]
    $portraitFolder = if ($portraitEnabled.Checked) { $portraitPath.Text } else { '' }
    $argv = @('desktop-session',$root,$client,([int]$signup.Checked).ToString(),$id,$mode,$portraitFolder)
    $portraitStatus.Text = if ($portraitEnabled.Checked) { 'Indexing selected stopped world...' } else { 'Disabled' }
    $info.Arguments = (($argv | ForEach-Object { Quote-Arg ([string]$_) }) -join ' ')
    $proc = New-Object Diagnostics.Process
    $proc.StartInfo = $info
    if (-not $proc.Start()) { throw 'Native session could not start' }
    # Force any .NET writer preamble ahead of the first binary frame.
    $proc.StandardInput.Flush()
    $script:session = @{ Process=$proc; Line=$proc.StandardOutput.ReadLineAsync(); Err=$proc.StandardError.ReadToEndAsync(); Log=(Join-Path $root "logs/windows/server-$id.log"); ExitSeen=$false }
    $script:serverPid = 0
    $script:ready = $false
    $script:stopping = $false
    $script:logSignature = ''
    $script:nextProbe = [DateTime]::MinValue
    $script:clientPid = 0
    $script:clientPending = $false
    $script:botPid = 0
    $script:botPending = $false
    $script:mode = $mode
    $script:nextStats = [DateTime]::MinValue
    $script:uptime = [Diagnostics.Stopwatch]::StartNew()
    $script:serverLogPath = $script:session.Log
    $script:botLogPath = ''
    $script:logChoice = 'server'
    $script:cpuLast = @{}
    $script:nextOwnership = [DateTime]::MinValue
    $runtimeStats.Text = 'Checking startup prerequisites...'
    $status.Text = 'Checking pinned client provenance and content before startup...'
    Set-Busy $true
    $timer.Start()
}
# Credentials go only through the bounded private session pipe, not helper
# argv, preferences or logs. The existing game client uses its normal local token.
function Send-SessionFrame([string[]]$fields) {
    if ($null -eq $script:session -or $script:stopping) { throw 'No active session' }
    foreach ($field in $fields) {
        if ($field.IndexOf([char]0) -ge 0) { throw 'Invalid session field' }
    }
    $bytes = [Text.Encoding]::UTF8.GetBytes([string]::Join([string][char]0,$fields))
    if ($bytes.Length -lt 1 -or $bytes.Length -gt 32768) { throw 'Invalid session frame size' }
    $size = [BitConverter]::GetBytes([uint32]$bytes.Length)
    $stream = $script:session.Process.StandardInput.BaseStream
    try {
        $stream.Write($size,0,$size.Length)
        $stream.Write($bytes,0,$bytes.Length)
        $stream.Flush()
    } finally { [Array]::Clear($bytes,0,$bytes.Length) }
}
function Start-Client {
    if (-not $loginButton.Enabled) { return }
    if ([string]::IsNullOrWhiteSpace($accountBox.Text) -or [string]::IsNullOrEmpty($passwordBox.Text)) { throw 'Enter local account credentials first.' }
    $credential = $accountBox.Text + ':' + $passwordBox.Text
    $passwordBox.Clear()
    try {
        Send-SessionFrame @('start-client',(Selected-Client),$credential)
        $script:clientPending = $true
        $status.Text = 'Verifying client and local listener before launch...'
        Set-Busy $false
    } catch {
        Stop-Session
        $status.Text = 'Session command failed; cooperative shutdown requested.'
    } finally { $credential = $null }
}
function Close-Client {
    if (-not $closeClient.Enabled) { return }
    if ([Windows.Forms.MessageBox]::Show('Close the owned game client?','Space Offline','YesNo','Warning') -ne [Windows.Forms.DialogResult]::Yes) { return }
    try {
        Send-SessionFrame @('stop-client')
        $script:clientPending = $true
        Set-Busy $false
    } catch { Stop-Session }
}
function Start-Bots {
    if (-not $botStart.Enabled) { return }
    $id = [Guid]::NewGuid().ToString('N')
    $worldDir = if ($script:mode -eq 'dev') { 'var/windows/dev' } else { 'var/windows' }
    $marker = Join-Path $root "$worldDir/bots-$id.stop"
    $botLog = Join-Path $root "logs/windows/bots-$id.log"
    try {
        Send-SessionFrame @('start-bot',$marker,$botLog)
        $script:botLogPath = $botLog
        $script:botPending = $true
        $status.Text = 'Starting owned bot worker...'
        Set-Busy $false
    } catch { Stop-Session }
}
function Stop-Bots {
    if (-not $botStop.Enabled) { return }
    try {
        Send-SessionFrame @('stop-bot')
        $script:botPending = $true
        $status.Text = 'Waiting for cooperative bot shutdown...'
        Set-Busy $false
    } catch { Stop-Session }
}
function Queue-Admin([string]$verb,[string[]]$fields) {
    if ($null -eq $script:session -or -not $script:ready -or $script:stopping -or $script:mode -eq 'solo' -or $null -ne $script:active) { throw 'Verified administration session required.' }
    $argv = @('desktop-admin',$root,$script:serverPid.ToString(),$script:mode,$verb) + $fields
    Queue-Run @((Job "Admin: $verb" $argv 'admin-action'))
}
function Open-Dashboard {
    if (-not $dashboard.Enabled) { return }
    Queue-Run @((Job 'Checking dashboard ownership' @('listeners-owned',$script:serverPid.ToString(),'1') 'dashboard'))
}
function Stop-Session {
    if ($null -eq $script:session -or $script:stopping) { return }
    $script:stopping = $true
    $script:ready = $false
    try { $script:session.Process.StandardInput.Close() } catch { }
    $passwordBox.Clear()
    Set-Busy ($null -ne $script:active)
    $status.Text = 'Cooperative shutdown requested; waiting for final save.'
}
function Refresh-Session {
    if ($null -eq $script:session) { return }
    $s = $script:session
    # Drain at most 16 bounded protocol events per timer tick.
    for ($i=0; $i -lt 16 -and $null -ne $s.Line -and $s.Line.IsCompleted; $i++) {
        $line = $s.Line.GetAwaiter().GetResult()
        if ($null -eq $line) { $s.Line = $null; break }
        if ($line -match '^PORTRAIT READY ([0-9]+)$') {
            $script:portraitPid = [uint32]$Matches[1]
            $script:nextPortraitHealth = [DateTime]::UtcNow.AddSeconds(30)
            $portraitStatus.Text = 'Local portrait listener ready on 127.0.0.1:8091'
            Set-Busy ($null -ne $script:active)
        } elseif ($line -eq 'PORTRAIT UNAVAILABLE 0') {
            $portraitStatus.Text = 'Portrait service unavailable; normal startup continues.'
        } elseif ($line -match '^START server ([0-9]+)$') {
            $script:serverPid = [uint32]$Matches[1]
            if (-not $script:stopping) { $status.Text = "Server PID $script:serverPid - waiting for owned listener and game greeting." }
        } elseif ($line -match '^EXIT server (-?[0-9]+)$') {
            $s.ExitSeen = $true
            $script:ready = $false
            $script:serverPid = 0
            Add-Log "Server exit code: $($Matches[1])"
            if ($Matches[1] -ne '0') { $script:recovery = $true }
        } elseif ($line -match '^START client ([0-9]+)$') {
            $script:clientPid = [uint32]$Matches[1]
            $script:clientPending = $false
            if (-not $script:stopping) { $status.Text = 'Game client running.' }
            Set-Busy ($null -ne $script:active)
        } elseif ($line -match '^EXIT client (-?[0-9]+)$') {
            $script:clientPid = 0
            $script:clientPending = $false
            if (-not $script:stopping) { $status.Text = 'Game client closed.' }
            Set-Busy ($null -ne $script:active)
        } elseif ($line -match '^FAIL client ' -or $line -match '^ERROR client ') {
            $script:clientPending = $false
            if (-not $script:stopping) { $status.Text = 'Client operation refused. Check pinned client, local account and listener.' }
            Set-Busy ($null -ne $script:active)
        } elseif ($line -match '^START bot ([0-9]+)$') {
            $script:botPid = [uint32]$Matches[1]
            $script:botPending = $false
            if (-not $script:stopping) { $status.Text = 'Bot worker running.' }
            Set-Busy ($null -ne $script:active)
        } elseif ($line -match '^EXIT bot (-?[0-9]+)$') {
            $script:botPid = 0
            $script:botPending = $false
            if (-not $script:stopping) { $status.Text = "Bot worker exited ($($Matches[1]))." }
            Set-Busy ($null -ne $script:active)
        } elseif ($line -match '^FAIL bot ' -or $line -match '^ERROR bot ') {
            $script:botPending = $false
            if (-not $script:stopping) { $status.Text = 'Bot operation refused; check dashboard and worker log.' }
            Set-Busy ($null -ne $script:active)
        } elseif ($line -match '^ERROR server ') {
            $status.Text = 'Cooperative stop error; supervisor will retry. Do not force-close.'
        } elseif ($line -match '^STOP server ') {
            $status.Text = 'Server saving and stopping...'
        }
        $s.Line = $s.Process.StandardOutput.ReadLineAsync()
    }
    if ($s.Process.HasExited -and $null -eq $s.Line -and $s.Err.IsCompleted) {
        $errorText = $s.Err.GetAwaiter().GetResult()
        if ($errorText) { Add-Log $errorText }
        if ($script:serverPid -ne 0 -and -not $s.ExitSeen) { $script:recovery = $true }
        $code = $s.Process.ExitCode
        $s.Process.Dispose()
        $script:session = $null
        $script:clientPid = 0
        $script:clientPending = $false
        $script:botPid = 0
        $script:botPending = $false
        $script:serverPid = 0
        $script:uptime = $null
        $runtimeStats.Text = 'Server stopped | Bots stopped'
        $portraitStatus.Text = 'Portrait service stopped'
        $script:portraitPid = 0
        $script:ready = $false
        Set-Busy ($null -ne $script:active)
        $status.Text = if ($script:recovery) { 'Recovery required - server exit was not clean. Inspect logs before using Launch.cmd.' } elseif ($code -ne 0) { 'Native startup refused. Inspect output.' } else { 'Server stopped.' }
        return
    }
    if (-not $script:stopping -and -not $script:ready -and $script:serverPid -ne 0 -and $null -eq $script:active -and [DateTime]::UtcNow -ge $script:nextProbe) {
        $script:nextProbe = [DateTime]::UtcNow.AddSeconds(5)
        $adminFlag = if ($script:mode -eq 'solo') { '0' } else { '1' }
        Queue-Run @((Job 'Checking server readiness' @('server-ready',$root,$script:serverPid.ToString(),$adminFlag) 'ready'))
    }
    if ($script:ready -and -not $script:stopping -and $null -eq $script:active -and [DateTime]::UtcNow -ge $script:nextOwnership) {
        $script:nextOwnership = [DateTime]::UtcNow.AddSeconds(30)
        $adminFlag = if ($script:mode -eq 'solo') { '0' } else { '1' }
        Queue-Run @((Job 'Rechecking local listener ownership' @('listeners-owned',$script:serverPid.ToString(),$adminFlag) 'ownership'))
    }
    if ($script:portraitPid -ne 0 -and -not $script:stopping -and $null -eq $script:active -and [DateTime]::UtcNow -ge $script:nextPortraitHealth) {
        $script:nextPortraitHealth = [DateTime]::UtcNow.AddSeconds(60)
        Queue-Run @((Job 'Periodic portrait ownership check' @('listener-owned','8091',$script:portraitPid.ToString()) 'portrait-health'))
    }
    if ([DateTime]::UtcNow -ge $script:nextStats) {
        $script:nextStats = [DateTime]::UtcNow.AddSeconds(5)
        $serverStats = Get-ProcessStats $script:serverPid
        $botStats = Get-ProcessStats $script:botPid
        $clientStats = Get-ProcessStats $script:clientPid
        $runtimeStats.Text = "Mode: $script:mode | Elapsed: $($script:uptime.Elapsed.ToString('hh\:mm\:ss')) | Server: $serverStats | Bots: $botStats | Client: $clientStats"
    }
    Show-SessionLog
}
function Get-ProcessStats([uint32]$processId) {
    if ($processId -eq 0) { return 'stopped' }
    try {
        $proc = [Diagnostics.Process]::GetProcessById([int]$processId)
        try {
            $now = $script:uptime.Elapsed.TotalSeconds
            $cpu = $proc.TotalProcessorTime.TotalSeconds
            $key = $processId.ToString()
            $old = $script:cpuLast[$key]
            $pct = '--'
            if ($null -ne $old -and $now -gt $old.Time -and $cpu -ge $old.Cpu) {
                $pct = '{0:N1}%' -f (100 * ($cpu-$old.Cpu) / (($now-$old.Time)*[Environment]::ProcessorCount))
            }
            $script:cpuLast[$key] = @{Time=$now;Cpu=$cpu}
            return ('{0:N0} MiB / {1} CPU' -f ($proc.WorkingSet64/1MB),$pct)
        } finally { $proc.Dispose() }
    } catch { return 'unavailable' }
}
function Show-SessionLog {
    $path = if ($script:logChoice -eq 'bot') { $script:botLogPath } else { $script:serverLogPath }
    if ([string]::IsNullOrEmpty($path) -or -not [IO.File]::Exists($path)) { return }
    try {
        $item = Get-Item -LiteralPath $path
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { return }
        $signature = "$($path):$($item.Length):$($item.LastWriteTimeUtc.Ticks)"
        if ($signature -ne $script:logSignature) {
            $stream = [IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::ReadWrite)
            try {
                [void]$stream.Seek([Math]::Max(0,$stream.Length-12000),[IO.SeekOrigin]::Begin)
                $buffer = New-Object byte[] 12000
                $n = $stream.Read($buffer,0,$buffer.Length)
                $log.Text = [Text.Encoding]::UTF8.GetString($buffer,0,$n)
                $log.SelectionStart = $log.TextLength
                $log.ScrollToCaret()
                $script:logSignature = $signature
                $copyLog.Enabled = $log.TextLength -gt 0
            } finally { $stream.Dispose() }
        }
    } catch { }
}
$timer = New-Object Windows.Forms.Timer
$timer.Interval = 200
$timer.Add_Tick({
    Refresh-Session
    if ($null -eq $script:active) { return }
    $a = $script:active
    if (-not $a.Process.HasExited) {
        if ($script:current.Kind -notin @('restore','mutation') -and $a.Clock.Elapsed.TotalSeconds -gt 320) {
            try { $a.Process.Kill() } catch {}
        }
        return
    }
    if (-not $a.Out.IsCompleted -or -not $a.Err.IsCompleted) { return }
    $code = $a.Process.ExitCode
    try {
        $out = $a.Out.GetAwaiter().GetResult()
        $err = $a.Err.GetAwaiter().GetResult()
        if ($script:current.Kind -eq 'ready') {
            if ($code -eq 0 -and $null -ne $script:session -and -not $script:stopping -and $script:serverPid -ne 0) {
                $script:ready = $true
                $script:nextOwnership = [DateTime]::UtcNow.AddSeconds(30)
                $status.Text = "Server ready (owned PID $script:serverPid)."
            } elseif ($null -ne $script:session -and -not $script:stopping) {
                $status.Text = 'Waiting for local server readiness...'
            }
        } elseif ($script:current.Kind -eq 'ownership') {
            if ($code -ne 0 -and $null -ne $script:session -and -not $script:stopping) {
                $script:ready = $false
                $script:nextProbe = [DateTime]::UtcNow.AddSeconds(5)
                $status.Text = 'Listener ownership check failed; new play and admin actions blocked pending re-verification.'
            }
        } elseif ($script:current.Kind -in @('portrait-health','portrait-preview')) {
            if ($code -eq 0 -and $null -ne $script:session -and -not $script:stopping -and $script:portraitPid -ne 0) {
                $portraitStatus.Text = 'Exclusive local portrait listener verified.'
                if ($script:current.Kind -eq 'portrait-preview' -and $portraitId.Text -match '^[1-9][0-9]{0,18}$') { Start-Process ("http://127.0.0.1:8091/Character/" + $portraitId.Text + "_128.jpg") }
            } else { $portraitStatus.Text = 'Portrait service unavailable; normal gameplay may continue.' }
        } elseif ($code -eq 0 -and $script:current.Kind -eq 'preset') {
            $fields = $out.TrimEnd([char]13,[char]10).Split([char]9)
            $groupBox.Text = $fields[0]
            if ($fields.Count -eq 7) { for ($i=0;$i -lt 6;$i++) { $devFields[$i].Text = $fields[$i+1] } }
        } elseif ($script:current.Kind -eq 'admin-action') {
            $message = if ($code -eq 0) { $out } else { $err }
            if ($message.Length -gt 16000) { $message = $message.Substring(0,16000) }
            $adminResult.Text = $message
            $status.Text = if ($code -eq 0) { 'Administration request completed.' } else { 'Administration request refused. Refresh before retrying.' }
        } elseif ($script:current.Kind -eq 'dashboard') {
            if ($code -eq 0 -and $null -ne $script:session -and $script:ready -and -not $script:stopping -and $script:mode -ne 'solo' -and $script:current.Argv[1] -eq $script:serverPid.ToString()) {
                Start-Process 'http://127.0.0.1:8090/'
                $status.Text = 'Verified local dashboard opened.'
            } else { $status.Text = 'Dashboard ownership not verified.' }
        } elseif ($code -eq 0 -and $script:current.Kind -eq 'client') {
            $clientPath.Text = ($out | ConvertFrom-Json).client_folder
        } elseif ($code -eq 0 -and $script:current.Kind -eq 'portrait') {
            $value = $out | ConvertFrom-Json
            $portraitPath.Text = $value.folder
            $portraitEnabled.Checked = $value.enabled
        } elseif ($out) { Add-Log $out }
        if ($err -and $script:current.Kind -ne 'ready') { Add-Log $err }
    } catch { $code = 1; Add-Log $_.Exception.Message }
    $a.Process.Dispose()
    $script:active = $null
    if ($code -ne 0 -and $script:current.Kind -notin @('ready','ownership','portrait-health','portrait-preview')) {
        $failureDetail=if ($err) { $err } elseif ($out) { $out } else { "Native helper exited with code $code." }
        Show-Recovery $failureDetail $script:current.Label
    } elseif ($code -eq 0 -and $script:current.Kind -eq 'ports') {
        $issueTitle.Text='MAINTENANCE PORTS FREE'
        $issueTitle.ForeColor=$cyan
        $issueText.Text='No listeners found on the required local maintenance ports. Close all clients and keep the server stopped before applying or restoring files.'
    }
    if ($script:current.Kind -eq 'ready' -or $script:current.Kind -eq 'dashboard' -or $script:current.Kind -eq 'ownership' -or $script:current.Kind -eq 'admin-action' -or $script:current.Kind -in @('portrait-health','portrait-preview')) {
        $script:queue.Clear()
        Set-Busy $false
    } elseif ($code -ne 0) {
        $script:queue.Clear()
        Set-Busy $false
        $status.Text = "ACTION STOPPED (exit $code) / Remaining checks skipped. Review recovery guidance."
        if ($script:current.Argv[0] -eq 'client-apply-files') { Add-Log 'Recovery: preserve original backups and staging files. Retry native preparation only with all clients and servers stopped; unknown bytes require inspection.' }
        elseif ($script:current.Argv[0] -like 'client-prefs-*') { Add-Log 'Recovery: retain native and legacy receipts. Do not overwrite external settings changes. Use the same native action to resume valid stages.' }
        elseif ($script:current.Argv[0] -like 'client-cache-*') { Add-Log 'Cache recovery: keep the original receipt. Close all clients and retry the same operation. Legacy receipts or external registry changes require inspection.' }
        elseif ($script:current.Argv[0] -eq 'client-settings-verify') { Add-Log 'Settings check: confirm the current-user CACHEFOLDER points to the selected offline client parent; use the native preparation or appropriate receipt restoration.' }
        elseif ($script:current.Argv[0] -eq 'bundle-verify-client') { Add-Log 'Content check: the local extracted bundle must match the selected client. Use established client preparation to regenerate it.' }
    } else {
        try { Start-Next } catch { $script:queue.Clear(); Set-Busy $false; $status.Text = 'Operation failed.'; Add-Log $_.Exception.Message }
    }
})
$form.Add_FormClosing({
    param($sender,$eventArgs)
    if ($null -ne $script:session) {
        $eventArgs.Cancel = $true
        if (-not $script:stopping) { Stop-Session }
        return
    }
    if ($null -ne $script:active) {
        $eventArgs.Cancel = $true
        $status.Text = 'A native operation is active. Close after it completes.'
    }
})
# Theme every authored input (including nested bot fields); native OS
# scrollbar arrows, disabled controls and system dialogs retain OS rendering.
function Set-DarkInputs($parent) {
    foreach($c in $parent.Controls) {
        if($c -is [Windows.Forms.TextBox]) {
            $c.BackColor=$bg; $c.ForeColor=$fg
            $c.BorderStyle='FixedSingle'
        } elseif($c -is [Windows.Forms.ComboBox]) {
            $c.BackColor=$bg; $c.ForeColor=$fg
            $c.FlatStyle='Flat'; $c.DrawMode='OwnerDrawFixed'
            $c.Add_DrawItem({
                param($sender,$eventArgs)
                if($eventArgs.Index -lt 0){return}
                $selected=($eventArgs.State -band [Windows.Forms.DrawItemState]::Selected) -ne 0
                $brush=New-Object Drawing.SolidBrush($(if($selected){$tile}else{$bg}))
                try{$eventArgs.Graphics.FillRectangle($brush,$eventArgs.Bounds)}finally{$brush.Dispose()}
                [Windows.Forms.TextRenderer]::DrawText($eventArgs.Graphics,[string]$sender.Items[$eventArgs.Index],$sender.Font,$eventArgs.Bounds,$fg,([Windows.Forms.TextFormatFlags]::Left -bor [Windows.Forms.TextFormatFlags]::VerticalCenter))
                $eventArgs.DrawFocusRectangle()
            })
        } elseif($c -is [Windows.Forms.NumericUpDown]) {
            $c.BackColor=$bg; $c.ForeColor=$fg; $c.BorderStyle='FixedSingle'
        } elseif($c -is [Windows.Forms.CheckBox]) {
            $c.BackColor=$panel; $c.ForeColor=$fg; $c.FlatStyle='Flat'
            $c.UseVisualStyleBackColor=$false; $c.FlatAppearance.BorderColor=$edge
            $c.FlatAppearance.CheckedBackColor=$tile
        } elseif($c -is [Windows.Forms.FlowLayoutPanel]) {
            $c.BackColor=$panel; $c.ForeColor=$fg
        } elseif($c -is [Windows.Forms.Label]) {
            $c.BackColor=$panel; $c.ForeColor=$fg
        }
        if($c.HasChildren -and $c -isnot [Windows.Forms.NumericUpDown]){Set-DarkInputs $c}
    }
}
foreach($flow in $script:pages){
    Set-DarkInputs $flow
    $flow.Add_SizeChanged({param($sender,$eventArgs) Reflow-Page $sender})
}
$form.PerformLayout()
Select-Page 0
try {
    if ($smoke) {
        if ($script:pages.Count -ne 6 -or $script:navButtons.Count -ne 6 -or $script:buttons.Count -ne 72) {
            throw "Desktop control inventory mismatch: pages=$($script:pages.Count), navigation=$($script:navButtons.Count), buttons=$($script:buttons.Count); expected 6/6/72"
        }
        $buttonNames = @($script:buttons | ForEach-Object { $_.Name })
        if (@($buttonNames | Sort-Object -Unique).Count -ne $buttonNames.Count) { throw 'Duplicate desktop button name' }
        foreach ($required in @('nativeCoverage','runtimeDungeonResources','runtimeDungeonGeometry','runtimeNpcStations','runtimeBuiltins','runtimeCatalogue')) {
            if ($buttonNames -notcontains $required) { throw "Missing desktop control: $required" }
        }
        if ($loginButton.Enabled -or $closeClient.Enabled -or -not $passwordBox.UseSystemPasswordChar) { throw 'Desktop client controls unsafe at startup' }
        if ($botStart.Enabled -or $botStop.Enabled -or $dashboard.Enabled -or $modeBox.SelectedIndex -ne 0) { throw 'Unsafe initial admin state' }
        if (@($adminButtons + $botActionButtons + @($restartGroup) | Where-Object Enabled).Count -ne 0) { throw 'Admin actions enabled before ownership' }
        if (-not $log.ReadOnly -or $null -ne $script:active) { throw 'Unexpected desktop startup state' }
        if ((Quote-Arg '') -ne '""' -or (Quote-Arg 'a b') -ne '"a b"' -or (Quote-Arg 'C:\a\') -ne '"C:\a\\"') { throw 'Desktop argv encoding mismatch' }
        Select-Page 1
        if ($script:selectedPage -ne 1 -or $script:navButtons[1].ForeColor -ne $cyan -or $modeBox.DrawMode -ne 'OwnerDrawFixed' -or $adminResult.BackColor -ne $bg) { throw 'Dark navigation or field theme failed' }
        Select-Page 0
        if ($null -eq $form.Icon -or $tagline.Text -notmatch 'IN RUST WE TRUST' -or -not $log.WordWrap -or -not $issueText.ReadOnly) { throw 'Desktop theme or diagnostics missing' }
        Show-Recovery 'Cannot confirm local port 26000 is closed' 'Synthetic maintenance check'
        if ($issueTitle.Text -ne 'MAINTENANCE PORT 26000' -or $issueText.Text -notmatch 'keep|stopped|stop') { throw 'Maintenance guidance classification failed' }
        [Console]::WriteLine('PASS: Windows desktop renderer controls and argv policy; branding and diagnostics verified')
    } else {
        # Load remembered paths once; the timer stops completely while idle.
        $form.Add_Shown({ Queue-Run @((Job 'Read client preference' @('prefs-read',$root,'client') 'client'),(Job 'Read portrait preference' @('prefs-read',$root,'portrait') 'portrait')) })
        [void]$form.ShowDialog()
    }
} finally {
    $timer.Stop()
    $timer.Dispose()
    $form.Dispose()
    $brandBitmap.Dispose()
    $brandIcon.Dispose()
    $tip.Dispose()
    $boldFont.Dispose()
}
