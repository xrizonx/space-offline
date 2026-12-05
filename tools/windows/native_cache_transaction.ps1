# Fixed Windows current-user CACHEFOLDER adapter. Rust validates client/root
# and explicit operator consent before invoking this file. Never writes any
# other registry value. The fixture exercises receipt parsing only.
param([switch]$Fixture)
$ErrorActionPreference='Stop'
$utf8 = New-Object Text.UTF8Encoding($false,$true)
function Encode([string]$v) { [Convert]::ToBase64String($utf8.GetBytes($v)) }
function Decode([string]$v) { $utf8.GetString([Convert]::FromBase64String($v)) }
function Same($a,$b) { return ($a.Kind -eq $b.Kind -and [string]::Equals($a.Value,$b.Value,[StringComparison]::Ordinal)) }
function Receipt([string]$target,$old) {
    return ("SO-CACHE-1"+[char]10+(Encode $target)+[char]10+$old.Kind+[char]10+(Encode $old.Value)+[char]10)
}
function Parse-Receipt([string]$text,[string]$target) {
    if ($text.Length -gt 100000) { throw 'CACHEFOLDER receipt too large' }
    $rows = $text.Split([char]10)
    if ($rows.Length -ne 5 -or $rows[0] -cne 'SO-CACHE-1' -or $rows[4] -cne '' -or
        -not [string]::Equals((Decode $rows[1]),$target,[StringComparison]::Ordinal) -or $rows[2] -cnotmatch '^[012]$') { throw 'Invalid or foreign native CACHEFOLDER receipt' }
    $kind=[int]$rows[2]; $value=Decode $rows[3]
    if ($value.Length -gt 16384 -or $value.Contains([char]0) -or ($kind -eq 0 -and $value.Length -ne 0)) { throw 'Invalid prior registry value' }
    return @{Kind=$kind;Value=$value}
}
if ($Fixture) {
    $t='C:\Offline'
    foreach ($kind in @(0,1,2)) {
        $old=@{Kind=$kind;Value= $(if ($kind -eq 0) { '' } else { '%LOCALAPPDATA%\Old Cache' })}
        if (-not (Same $old (Parse-Receipt (Receipt $t $old) $t))) { throw 'Receipt roundtrip failed' }
    }
    $rejected=$false
    try { [void](Parse-Receipt (Receipt $t @{Kind=1;Value='old'}) 'C:\Other') } catch { $rejected=$true }
    if (-not $rejected) { throw 'Foreign receipt accepted' }
    [Console]::WriteLine('PASS: native cache receipt fixture; registry untouched')
    exit 0
}
function Assert-Regular([string]$path) {
    $item=Get-Item -LiteralPath $path -Force
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Linked or invalid receipt refused' }
}
function Read-Receipt([string]$path,[string]$target) {
    Assert-Regular $path
    $s=[IO.File]::Open($path,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::Read)
    try {
        if ($s.Length -gt 100000) { throw 'CACHEFOLDER receipt exceeds limit' }
        $reader=New-Object IO.StreamReader($s,$utf8,$false,4096,$true)
        try { return Parse-Receipt ($reader.ReadToEnd()) $target } finally { $reader.Dispose() }
    } finally { $s.Dispose() }
}
function Save-Receipt([string]$path,[string]$text) {
    $s=[IO.File]::Open($path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try { $b=$utf8.GetBytes($text); $s.Write($b,0,$b.Length); $s.Flush($true) } finally { $s.Dispose() }
}
$keyName='Software\CCP\EVEONLINE'
function Read-Cache {
    $k=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($keyName,$false)
    if ($null -eq $k) { return @{Kind=0;Value=''} }
    try {
        if ($k.GetValueNames() -notcontains 'CACHEFOLDER') { return @{Kind=0;Value=''} }
        $kind=[int]$k.GetValueKind('CACHEFOLDER')
        $value=$k.GetValue('CACHEFOLDER',$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        if ($kind -notin @(1,2) -or $value -isnot [string] -or $value.Length -gt 16384 -or $value.Contains([char]0)) { throw 'Unsupported current CACHEFOLDER type or length' }
        return @{Kind=$kind;Value=$value}
    } finally { $k.Dispose() }
}
function Write-Cache($state) {
    if ($state.Kind -eq 0) {
        $k=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey($keyName,$true)
        if ($null -eq $k) { return }
        try { $k.DeleteValue('CACHEFOLDER',$false) } finally { $k.Dispose() }
    } else {
        $k=[Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($keyName)
        try { $k.SetValue('CACHEFOLDER',$state.Value,[Microsoft.Win32.RegistryValueKind]$state.Kind) } finally { $k.Dispose() }
    }
}
$lock=$null
try {
    $client=$env:SPACE_OFFLINE_CACHE_CLIENT
    $target=$env:SPACE_OFFLINE_CACHE_TARGET
    $action=$env:SPACE_OFFLINE_CACHE_ACTION
    if ($action -notin @('apply','restore') -or -not [IO.Path]::IsPathRooted($client) -or
        -not [IO.Path]::IsPathRooted($target) -or [IO.Path]::GetFileName($client) -ine 'tq-offline' -or
        -not [string]::Equals([IO.Path]::GetDirectoryName($client),$target,[StringComparison]::OrdinalIgnoreCase)) { throw 'Invalid fixed cache adapter arguments' }
    $legacy=Join-Path $client '.eveoffline-cachefolder-prior.json'
    $path=Join-Path $client '.eveoffline-native-cache-prior'
    $lockPath=Join-Path $client '.eveoffline-native-cache.lock'
    $hasLegacy=Test-Path -LiteralPath $legacy
    if ($hasLegacy) { Assert-Regular $legacy }
    if (Test-Path -LiteralPath $lockPath) { Assert-Regular $lockPath }
    $lock=[IO.File]::Open($lockPath,[IO.FileMode]::OpenOrCreate,[IO.FileAccess]::ReadWrite,[IO.FileShare]::None)
    if ($lock.Length -ne 0) { throw 'Unexpected cache lock contents' }
    $has=Test-Path -LiteralPath $path
    $now=Read-Cache
    $desired=@{Kind=1;Value=$target}
    if ($hasLegacy) {
        if ($has) { throw 'Mixed native and legacy CACHEFOLDER receipts; preserve both' }
        if ($action -eq 'apply' -and (Same $now $desired)) {
            [Console]::WriteLine('Existing legacy-prepared CACHEFOLDER verified; legacy receipt retained.')
            exit 0
        }
        throw 'Legacy CACHEFOLDER receipt present; use established repair or restoration'
    }
    if ($has) { $old=Read-Receipt $path $target }
    elseif ($action -eq 'restore') { [Console]::WriteLine('No native CACHEFOLDER receipt; registry unchanged.'); exit 0 }
    else { $old=$now }
    if ($action -eq 'apply') {
        if (Same $now $desired) { [Console]::WriteLine('CACHEFOLDER already configured.'); exit 0 }
        if (-not (Same $now $old)) { throw 'CACHEFOLDER changed externally; receipt retained' }
        if (-not $has) { Save-Receipt $path (Receipt $target $old) }
        if (-not (Same (Read-Receipt $path $target) $old) -or -not (Same (Read-Cache) $now)) { throw 'CACHEFOLDER or receipt changed before write' }
        Write-Cache $desired
        if (-not (Same (Read-Cache) $desired)) { throw 'CACHEFOLDER write verification failed; preserve receipt' }
        [Console]::WriteLine('Native CACHEFOLDER configured; original receipt retained.')
    } else {
        if (-not (Same $now $old)) {
            if (-not (Same $now $desired)) { throw 'CACHEFOLDER changed externally; receipt retained' }
            if (-not (Same (Read-Cache) $now)) { throw 'CACHEFOLDER changed before restore' }
            Write-Cache $old
        }
        if (-not (Same (Read-Cache) $old) -or -not (Same (Read-Receipt $path $target) $old)) { throw 'CACHEFOLDER restore verification failed; receipt retained' }
        [IO.File]::Delete($path)
        [Console]::WriteLine('Native CACHEFOLDER original value restored.')
    }
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
} finally { if ($null -ne $lock) { $lock.Dispose() } }
