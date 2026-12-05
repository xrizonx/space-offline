# Fixed WinForms renderer; Rust owns the local server session.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$root = $env:SPACE_OFFLINE_DESKTOP_ROOT
$binary = $env:SPACE_OFFLINE_DESKTOP_BINARY
$smoke = $env:SPACE_OFFLINE_DESKTOP_SMOKE -eq '1'
if (-not [IO.Path]::IsPathRooted($root) -or -not [IO.File]::Exists($binary)) { throw 'Invalid desktop environment' }
$bg = [Drawing.Color]::FromArgb(20,24,32)
$panel = [Drawing.Color]::FromArgb(31,38,49)
$fg = [Drawing.Color]::FromArgb(228,234,242)
$form = New-Object Windows.Forms.Form
$form.Text = 'SPACE OFFLINE | Windows desktop preview'
$form.Size = New-Object Drawing.Size(1120,800)
$form.MinimumSize = New-Object Drawing.Size(960,690)
$form.StartPosition = 'CenterScreen'
$form.BackColor = $bg
$form.ForeColor = $fg
$form.Font = New-Object Drawing.Font('Segoe UI',10)
$layout = New-Object Windows.Forms.TableLayoutPanel
$layout.Dock = 'Fill'
$layout.Padding = New-Object Windows.Forms.Padding(16)
$layout.ColumnCount = 1
$layout.RowCount = 4
$layout.RowStyles.Add((New-Object Windows.Forms.RowStyle('Absolute',52))) | Out-Null
$layout.RowStyles.Add((New-Object Windows.Forms.RowStyle('Percent',62))) | Out-Null
$layout.RowStyles.Add((New-Object Windows.Forms.RowStyle('Percent',38))) | Out-Null
$layout.RowStyles.Add((New-Object Windows.Forms.RowStyle('Absolute',32))) | Out-Null
$form.Controls.Add($layout)
$header = New-Object Windows.Forms.Label
$header.Text = 'SPACE OFFLINE  /  WINDOWS DESKTOP PREVIEW'
$header.Font = New-Object Drawing.Font('Segoe UI',19,[Drawing.FontStyle]::Bold)
$header.Dock = 'Fill'
$layout.Controls.Add($header,0,0)
$tabs = New-Object Windows.Forms.TabControl
$tabs.Dock = 'Fill'
$layout.Controls.Add($tabs,0,1)
$log = New-Object Windows.Forms.TextBox
$log.Multiline = $true
$log.ReadOnly = $true
$log.ScrollBars = 'Both'
$log.WordWrap = $false
$log.BackColor = $panel
$log.ForeColor = $fg
$log.Font = New-Object Drawing.Font('Consolas',10)
$log.Dock = 'Fill'
$layout.Controls.Add($log,0,2)
$status = New-Object Windows.Forms.Label
$status.Text = 'Idle - local server preview; client login and patch writes remain in Launch.cmd.'
$status.Dock = 'Fill'
$layout.Controls.Add($status,0,3)
$script:buttons = New-Object 'System.Collections.Generic.List[Windows.Forms.Button]'
$script:active = $null
$script:queue = New-Object 'System.Collections.Generic.Queue[object]'
$script:current = $null
$script:session = $null
$script:serverPid = 0
$script:ready = $false
$script:stopping = $false
$script:recovery = $false
$script:nextProbe = [DateTime]::MinValue
$script:logSignature = ''
function New-Page([string]$title) {
    $page = New-Object Windows.Forms.TabPage
    $page.Text = $title
    $page.BackColor = $panel
    $page.ForeColor = $fg
    $flow = New-Object Windows.Forms.FlowLayoutPanel
    $flow.Dock = 'Fill'
    $flow.FlowDirection = 'TopDown'
    $flow.WrapContents = $false
    $flow.AutoScroll = $true
    $flow.Padding = New-Object Windows.Forms.Padding(14)
    $page.Controls.Add($flow)
    $tabs.TabPages.Add($page)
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
    $b.Size = New-Object Drawing.Size(300,36)
    $b.FlatStyle = 'Flat'
    $b.BackColor = $bg
    $b.ForeColor = $fg
    $b.Add_Click($action)
    $parent.Controls.Add($b)
    $script:buttons.Add($b)
}
function New-PathBox($parent,[string]$name) {
    $box = New-Object Windows.Forms.TextBox
    $box.Name = $name
    $box.Width = 780
    $box.BackColor = $bg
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
    $log.AppendText($text + [Environment]::NewLine)
}
function Set-Busy([bool]$busy) {
    $idle = -not $busy -and $null -eq $script:session -and -not $script:recovery
    foreach ($button in $script:buttons) { $button.Enabled = $idle }
    $clientPath.ReadOnly = -not $idle
    $portraitPath.ReadOnly = -not $idle
    $logPath.ReadOnly = -not $idle
    $portraitEnabled.Enabled = $idle
    $signup.Enabled = $idle
    $startServer.Enabled = $idle
    $stopServer.Enabled = $null -ne $script:session -and -not $script:stopping
    if ($null -ne $script:session) { $timer.Interval = 500 }
    elseif ($busy) { $timer.Interval = 200 }
    else { $timer.Stop() }
}
function Start-Next {
    if ($script:queue.Count -eq 0) {
        Set-Busy $false
        if ($null -eq $script:session) { $status.Text = 'Completed - native commands returned success.' }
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
    $status.Text = $script:current.Label + ' ...'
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
        $status.Text = 'Operation refused.'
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
    try { & $action } catch { $status.Text = 'Operation refused.'; Add-Log $_.Exception.Message }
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
New-Button $play 'startServer' 'Start local server (Rust owner)' { Try-UI { Start-Session } }
$startServer = $script:buttons[$script:buttons.Count-1]
New-Button $play 'stopServer' 'Save and stop server' { Try-UI { Stop-Session } }
$stopServer = $script:buttons[$script:buttons.Count-1]
$stopServer.Enabled = $false
New-Label $play 'Solo production world only. Login, developer world and bot controls remain in Launch.cmd.'
$setup = New-Page 'Client setup'
New-Label $setup 'Read-only Plan and Verify use the existing pinned Rust gates.'
New-Button $setup 'planClient' 'Plan client preparation' { Try-UI { $c=Selected-Client; Queue-Run @((Job 'Inspect pinned file states' @('client-maintenance-plan',$root,$c)),(Job 'Inspect client settings' @('client-settings-plan',$root,$c))) } }
New-Button $setup 'verifyClient' 'Verify prepared client' { Try-UI { $c=Selected-Client; Queue-Run @((Job 'Verify client and settings' @('client-launch-verify',$root,$c)),(Job 'Verify content provenance' @('bundle-verify-client',$root,$c))) } }
New-Label $setup 'Prepare / repair, Restore and semantic extraction recovery still use the established setup tools.'
$bots = New-Page 'Bots & admin'
New-Label $bots 'Bot control and dashboard require an owned verified server session. Use Launch.cmd until integration.'
$portraits = New-Page 'Portraits'
New-Label $portraits 'Remember an existing local portrait library (no images are copied).'
$portraitPath = New-PathBox $portraits 'portraitPath'
$portraitEnabled = New-Object Windows.Forms.CheckBox
$portraitEnabled.Text = 'Enable remembered portrait preference'
$portraitEnabled.AutoSize = $true
$portraits.Controls.Add($portraitEnabled)
New-Button $portraits 'browsePortraits' 'Browse portrait library' { Browse-Folder $portraitPath }
New-Button $portraits 'readPortraits' 'Load portrait preference' { Queue-Run @((Job 'Read portrait preference' @('prefs-read',$root,'portrait') 'portrait')) }
New-Button $portraits 'savePortraits' 'Remember portrait preference' { Queue-Run @((Job 'Save portrait preference' @('prefs-write',$root,'portrait',$portraitPath.Text,([int]$portraitEnabled.Checked).ToString()))) }
New-Label $portraits 'Exclusive portrait listener and preview remain in Launch.cmd.'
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
    $argv = @('desktop-session',$root,$client,([int]$signup.Checked).ToString(),$id)
    $info.Arguments = (($argv | ForEach-Object { Quote-Arg ([string]$_) }) -join ' ')
    $proc = New-Object Diagnostics.Process
    $proc.StartInfo = $info
    if (-not $proc.Start()) { throw 'Native session could not start' }
    $script:session = @{ Process=$proc; Line=$proc.StandardOutput.ReadLineAsync(); Err=$proc.StandardError.ReadToEndAsync(); Log=(Join-Path $root "logs/windows/server-$id.log"); ExitSeen=$false }
    $script:serverPid = 0
    $script:ready = $false
    $script:stopping = $false
    $script:logSignature = ''
    $script:nextProbe = [DateTime]::MinValue
    $status.Text = 'Checking pinned client provenance and content before startup...'
    Set-Busy $true
    $timer.Start()
}
function Stop-Session {
    if ($null -eq $script:session -or $script:stopping) { return }
    $script:stopping = $true
    $script:ready = $false
    $script:session.Process.StandardInput.Close()
    $stopServer.Enabled = $false
    $status.Text = 'Cooperative shutdown requested; waiting for final save.'
}
function Refresh-Session {
    if ($null -eq $script:session) { return }
    $s = $script:session
    # Drain at most 16 bounded protocol events per timer tick.
    for ($i=0; $i -lt 16 -and $null -ne $s.Line -and $s.Line.IsCompleted; $i++) {
        $line = $s.Line.GetAwaiter().GetResult()
        if ($null -eq $line) { $s.Line = $null; break }
        if ($line -match '^START server ([0-9]+)
    $a = $script:active
    if (-not $a.Process.HasExited) {
        if ($a.Clock.Elapsed.TotalSeconds -gt 320) {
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
                $status.Text = "Server ready (owned PID $script:serverPid)."
            } elseif ($null -ne $script:session -and -not $script:stopping) {
                $status.Text = 'Waiting for local server readiness...'
            }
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
    if ($script:current.Kind -eq 'ready') {
        $script:queue.Clear()
        Set-Busy $false
    } elseif ($code -ne 0) {
        $script:queue.Clear()
        Set-Busy $false
        $status.Text = "Native command refused (exit $code); subsequent checks were not run."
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
try {
    if ($smoke) {
        if ($tabs.TabPages.Count -ne 5 -or $script:buttons.Count -ne 14) { throw 'Desktop control inventory mismatch' }
        if (-not $log.ReadOnly -or $null -ne $script:active) { throw 'Unexpected desktop startup state' }
        if ((Quote-Arg '') -ne '""' -or (Quote-Arg 'a b') -ne '"a b"' -or (Quote-Arg 'C:\a\') -ne '"C:\a\\"') { throw 'Desktop argv encoding mismatch' }
        [Console]::WriteLine('PASS: Windows desktop renderer controls and argv policy')
    } else {
        # Load remembered paths once; the timer stops completely while idle.
        $form.Add_Shown({ Queue-Run @((Job 'Read client preference' @('prefs-read',$root,'client') 'client'),(Job 'Read portrait preference' @('prefs-read',$root,'portrait') 'portrait')) })
        [void]$form.ShowDialog()
    }
} finally {
    $timer.Stop()
    $timer.Dispose()
    $form.Dispose()
}
) {
            $script:serverPid = [uint32]$Matches[1]
            if (-not $script:stopping) { $status.Text = "Server PID $script:serverPid - waiting for owned listener and game greeting." }
        } elseif ($line -match '^EXIT server (-?[0-9]+)
    $a = $script:active
    if (-not $a.Process.HasExited) {
        if ($a.Clock.Elapsed.TotalSeconds -gt 320) {
            try { $a.Process.Kill() } catch {}
        }
        return
    }
    if (-not $a.Out.IsCompleted -or -not $a.Err.IsCompleted) { return }
    $code = $a.Process.ExitCode
    try {
        $out = $a.Out.GetAwaiter().GetResult()
        $err = $a.Err.GetAwaiter().GetResult()
        if ($code -eq 0 -and $script:current.Kind -eq 'client') {
            $clientPath.Text = ($out | ConvertFrom-Json).client_folder
        } elseif ($code -eq 0 -and $script:current.Kind -eq 'portrait') {
            $value = $out | ConvertFrom-Json
            $portraitPath.Text = $value.folder
            $portraitEnabled.Checked = $value.enabled
        } elseif ($out) { Add-Log $out }
        if ($err) { Add-Log $err }
    } catch { $code = 1; Add-Log $_.Exception.Message }
    $a.Process.Dispose()
    $script:active = $null
    if ($code -ne 0) {
        $script:queue.Clear()
        Set-Busy $false
        $status.Text = "Native command refused (exit $code); subsequent checks were not run."
    } else {
        try { Start-Next } catch { $script:queue.Clear(); Set-Busy $false; $status.Text = 'Operation failed.'; Add-Log $_.Exception.Message }
    }
})
$form.Add_FormClosing({
    param($sender,$eventArgs)
    if ($null -ne $script:active) {
        $eventArgs.Cancel = $true
        $status.Text = 'A native operation is active. Close after it completes.'
    }
})
try {
    if ($smoke) {
        if ($tabs.TabPages.Count -ne 5 -or $script:buttons.Count -ne 12) { throw 'Desktop control inventory mismatch' }
        if (-not $log.ReadOnly -or $null -ne $script:active) { throw 'Unexpected desktop startup state' }
        if ((Quote-Arg '') -ne '""' -or (Quote-Arg 'a b') -ne '"a b"' -or (Quote-Arg 'C:\a\') -ne '"C:\a\\"') { throw 'Desktop argv encoding mismatch' }
        [Console]::WriteLine('PASS: Windows desktop renderer controls and argv policy')
    } else {
        $timer.Start()
        [void]$form.ShowDialog()
    }
} finally {
    $timer.Stop()
    $timer.Dispose()
    $form.Dispose()
}
) {
            $s.ExitSeen = $true
            $script:ready = $false
            $script:serverPid = 0
            Add-Log "Server exit code: $($Matches[1])"
            if ($Matches[1] -ne '0') { $script:recovery = $true }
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
        $script:serverPid = 0
        $script:ready = $false
        Set-Busy ($null -ne $script:active)
        $status.Text = if ($script:recovery) { 'Recovery required - server exit was not clean. Inspect logs before using Launch.cmd.' } elseif ($code -ne 0) { 'Native startup refused. Inspect output.' } else { 'Server stopped.' }
        return
    }
    if (-not $script:stopping -and -not $script:ready -and $script:serverPid -ne 0 -and $null -eq $script:active -and [DateTime]::UtcNow -ge $script:nextProbe) {
        $script:nextProbe = [DateTime]::UtcNow.AddSeconds(5)
        Queue-Run @((Job 'Checking server readiness' @('server-ready',$root,$script:serverPid.ToString(),'0') 'ready'))
    }
    # Metadata-only check; do not reload an unchanged log or poll idle disk.
    if ([IO.File]::Exists($s.Log)) {
        try {
            $item = Get-Item -LiteralPath $s.Log
            if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { return }
            $signature = "$($item.Length):$($item.LastWriteTimeUtc.Ticks)"
            if ($signature -ne $script:logSignature) {
                $stream = [IO.File]::Open($s.Log,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::ReadWrite)
                try {
                    [void]$stream.Seek([Math]::Max(0,$stream.Length-12000),[IO.SeekOrigin]::Begin)
                    $buffer = New-Object byte[] 12000
                    $n = $stream.Read($buffer,0,$buffer.Length)
                    $log.Text = [Text.Encoding]::UTF8.GetString($buffer,0,$n)
                    $log.SelectionStart = $log.TextLength
                    $log.ScrollToCaret()
                    $script:logSignature = $signature
                } finally { $stream.Dispose() }
            }
        } catch { }
    }
}
$timer = New-Object Windows.Forms.Timer
$timer.Interval = 200
$timer.Add_Tick({
    Refresh-Session
    if ($null -eq $script:active) { return }
    $a = $script:active
    if (-not $a.Process.HasExited) {
        if ($a.Clock.Elapsed.TotalSeconds -gt 320) {
            try { $a.Process.Kill() } catch {}
        }
        return
    }
    if (-not $a.Out.IsCompleted -or -not $a.Err.IsCompleted) { return }
    $code = $a.Process.ExitCode
    try {
        $out = $a.Out.GetAwaiter().GetResult()
        $err = $a.Err.GetAwaiter().GetResult()
        if ($code -eq 0 -and $script:current.Kind -eq 'client') {
            $clientPath.Text = ($out | ConvertFrom-Json).client_folder
        } elseif ($code -eq 0 -and $script:current.Kind -eq 'portrait') {
            $value = $out | ConvertFrom-Json
            $portraitPath.Text = $value.folder
            $portraitEnabled.Checked = $value.enabled
        } elseif ($out) { Add-Log $out }
        if ($err) { Add-Log $err }
    } catch { $code = 1; Add-Log $_.Exception.Message }
    $a.Process.Dispose()
    $script:active = $null
    if ($code -ne 0) {
        $script:queue.Clear()
        Set-Busy $false
        $status.Text = "Native command refused (exit $code); subsequent checks were not run."
    } else {
        try { Start-Next } catch { $script:queue.Clear(); Set-Busy $false; $status.Text = 'Operation failed.'; Add-Log $_.Exception.Message }
    }
})
$form.Add_FormClosing({
    param($sender,$eventArgs)
    if ($null -ne $script:active) {
        $eventArgs.Cancel = $true
        $status.Text = 'A native operation is active. Close after it completes.'
    }
})
try {
    if ($smoke) {
        if ($tabs.TabPages.Count -ne 5 -or $script:buttons.Count -ne 12) { throw 'Desktop control inventory mismatch' }
        if (-not $log.ReadOnly -or $null -ne $script:active) { throw 'Unexpected desktop startup state' }
        if ((Quote-Arg '') -ne '""' -or (Quote-Arg 'a b') -ne '"a b"' -or (Quote-Arg 'C:\a\') -ne '"C:\a\\"') { throw 'Desktop argv encoding mismatch' }
        [Console]::WriteLine('PASS: Windows desktop renderer controls and argv policy')
    } else {
        $timer.Start()
        [void]$form.ShowDialog()
    }
} finally {
    $timer.Stop()
    $timer.Dispose()
    $form.Dispose()
}
