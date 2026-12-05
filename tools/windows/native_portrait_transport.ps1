# Fixed exclusive Windows loopback socket adapter. Rust owns index and HTTP.
$ErrorActionPreference = 'Stop'
$worker = $null
$listener = $null
function Quote-Arg([string]$value) {
    $builder = New-Object Text.StringBuilder
    [void]$builder.Append('"'); $slashes = 0
    foreach ($ch in $value.ToCharArray()) {
        if ($ch -eq '\') { $slashes++; continue }
        if ($ch -eq '"') { [void]$builder.Append([char]92,2*$slashes+1) }
        else { [void]$builder.Append([char]92,$slashes) }
        [void]$builder.Append($ch); $slashes = 0
    }
    [void]$builder.Append([char]92,2*$slashes)
    [void]$builder.Append('"')
    return $builder.ToString()
}
function Read-Frame($reader,[int]$max) {
    $n = $reader.ReadUInt32()
    if ($n -eq 0 -or $n -gt $max) { throw 'Invalid portrait frame length' }
    $bytes = $reader.ReadBytes([int]$n)
    if ($bytes.Length -ne $n) { throw 'Truncated portrait frame' }
    return ,$bytes
}
try {
    $binary = $env:SPACE_OFFLINE_PORTRAIT_BINARY
    $argv = @('portrait-roster-worker',$env:SPACE_OFFLINE_PORTRAIT_FOLDER,$env:SPACE_OFFLINE_PORTRAIT_BUNDLE,$env:SPACE_OFFLINE_PORTRAIT_WORLD)
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $binary
    $info.Arguments = (($argv | ForEach-Object { Quote-Arg $_ }) -join ' ')
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $worker = [Diagnostics.Process]::Start($info)
    $reader = New-Object IO.BinaryReader($worker.StandardOutput.BaseStream)
    $writer = New-Object IO.BinaryWriter($worker.StandardInput.BaseStream)
    $ready = Read-Frame $reader 128
    if ([Text.Encoding]::ASCII.GetString($ready) -cne 'READY portrait-worker-1') { throw 'Portrait worker refused' }
    $listener = New-Object Net.Sockets.TcpListener([Net.IPAddress]::Loopback,8091)
    $listener.ExclusiveAddressUse = $true
    $listener.Start(8)
    $control = [Console]::OpenStandardInput()
    $controlByte = New-Object byte[] 1
    $closed = $control.ReadAsync($controlByte,0,1)
    [Console]::WriteLine('READY 8091')
    [Console]::Out.Flush()
    while (-not $closed.IsCompleted -and -not $worker.HasExited) {
        if (-not $listener.Pending()) { Start-Sleep -Milliseconds 100; continue }
        $client = $listener.AcceptTcpClient()
        try {
            $client.ReceiveTimeout = 250
            $client.SendTimeout = 2000
            $stream = $client.GetStream()
            $request = New-Object IO.MemoryStream
            $buffer = New-Object byte[] 1024
            $clock = [Diagnostics.Stopwatch]::StartNew()
            try {
                while ($request.Length -le 8192 -and $clock.ElapsedMilliseconds -lt 2000 -and -not $closed.IsCompleted) {
                    $n = $stream.Read($buffer,0,$buffer.Length)
                    if ($n -eq 0) { break }
                    $request.Write($buffer,0,$n)
                    $data = $request.ToArray()
                    if ([Text.Encoding]::ASCII.GetString($data).Contains("`r`n`r`n")) {
                        if ($data.Length -le 8192) {
                            $writer.Write([uint32]$data.Length)
                            $writer.Write([byte[]]$data)
                            $writer.Flush()
                            $response = Read-Frame $reader (8MB+1024)
                            $stream.Write($response,0,$response.Length)
                        }
                        break
                    }
                }
            } finally { $request.Dispose() }
        } catch { } finally { $client.Dispose() }
    }
} finally {
    if ($null -ne $listener) { $listener.Stop() }
    if ($null -ne $worker) {
        try { $worker.StandardInput.Close() } catch {}
        if (-not $worker.WaitForExit(3000)) { $worker.Kill(); $worker.WaitForExit() }
        $worker.Dispose()
    }
}
