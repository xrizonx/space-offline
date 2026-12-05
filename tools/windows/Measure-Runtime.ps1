# Read-only Windows process benchmark. No command lines, tokens, process
# manipulation or report-file writes. Process transfer counters are not SSD
# NAND writes; logical disk counters include all workloads on that drive.
[CmdletBinding()]
param(
    [ValidateRange(1,2147483647)][int[]]$ProcessId,
    [ValidateRange(1,1800)][int]$Seconds=60,
    [ValidateRange(1,30)][int]$Interval=5,
    [ValidatePattern('^[A-Za-z]:$')][string]$Drive,
    [switch]$Fixture
)
$ErrorActionPreference='Stop'
if ($Fixture) { $ProcessId=@($PID); $Seconds=1; $Interval=1; $Drive='' }
if (-not $ProcessId -or $ProcessId.Count -gt 8) { throw 'Supply one to eight explicit process IDs.' }
$ids=@($ProcessId | Select-Object -Unique)
function Sample-Process([int]$id) {
    $r=Get-CimInstance -ClassName Win32_Process -Filter "ProcessId=$id" -Property ProcessId,CreationDate,KernelModeTime,UserModeTime,WorkingSetSize,ReadTransferCount,WriteTransferCount
    if ($null -eq $r -or $null -eq $r.CreationDate -or $null -eq $r.WriteTransferCount -or $null -eq $r.ReadTransferCount) { throw "Process $id unavailable or counters missing." }
    return @{
        Created=$r.CreationDate
        Cpu=([decimal]$r.KernelModeTime+[decimal]$r.UserModeTime)
        Rss=[uint64]$r.WorkingSetSize
        Read=[decimal]$r.ReadTransferCount
        Write=[decimal]$r.WriteTransferCount
    }
}
function Sample-Drive {
    $r=Get-CimInstance -ClassName Win32_PerfFormattedData_PerfDisk_LogicalDisk -Filter "Name='$Drive'" -Property DiskReadBytesPersec,DiskWriteBytesPersec
    if ($null -eq $r) { throw 'Logical disk counters unavailable.' }
    return @{Read=[decimal]$r.DiskReadBytesPersec;Write=[decimal]$r.DiskWriteBytesPersec}
}
$first=@{};$last=@{};$peak=@{}
$driveReads=[decimal]0;$driveWrites=[decimal]0;$driveCount=0
$timer=[Diagnostics.Stopwatch]::StartNew()
foreach ($id in $ids) { $v=Sample-Process $id;$first[$id]=$v;$last[$id]=$v;$peak[$id]=$v.Rss }
while ($timer.Elapsed.TotalSeconds -lt $Seconds) {
    $left=[Math]::Max(1,[Math]::Ceiling(1000*($Seconds-$timer.Elapsed.TotalSeconds)))
    Start-Sleep -Milliseconds ([int][Math]::Min(1000*$Interval,$left))
    foreach ($id in $ids) {
        $v=Sample-Process $id
        if ($v.Created -ne $first[$id].Created -or $v.Cpu -lt $last[$id].Cpu -or $v.Read -lt $last[$id].Read -or $v.Write -lt $last[$id].Write) { throw "Process $id changed identity or counters reset; benchmark invalid." }
        $last[$id]=$v
        if ($v.Rss -gt $peak[$id]) { $peak[$id]=$v.Rss }
    }
    if ($Drive) { $d=Sample-Drive;$driveReads+=$d.Read;$driveWrites+=$d.Write;$driveCount++ }
}
$elapsed=$timer.Elapsed.TotalSeconds
if ($elapsed -le 0) { throw 'Invalid measurement interval.' }
$summary=foreach ($id in $ids) {
    $a=$first[$id];$b=$last[$id]
    [pscustomobject]@{
        PID=$id
        Seconds=[Math]::Round($elapsed,2)
        AverageHostCpuPct=[Math]::Round([double](100*($b.Cpu-$a.Cpu)/10000000/$elapsed/[Environment]::ProcessorCount),2)
        PeakSampledWorkingSetMiB=[Math]::Round($peak[$id]/1MB,2)
        ProcessReadMiB=[Math]::Round([double](($b.Read-$a.Read)/1MB),2)
        ProcessWriteMiB=[Math]::Round([double](($b.Write-$a.Write)/1MB),2)
    }
}
$summary | Format-Table -AutoSize
if ($driveCount -gt 0) { Write-Host ('Logical drive {0} sampled average: read {1:N2} MiB/s, write {2:N2} MiB/s (all processes).' -f $Drive,($driveReads/$driveCount/1MB),($driveWrites/$driveCount/1MB)) }
Write-Host 'Process I/O counts include cached and non-disk transfers; physical SSD writes are not measured.'
if ($Fixture) { Write-Host 'PASS: live synthetic process counter sampling' }
