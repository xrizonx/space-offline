# Only synthetic files; no profile ACL changes, credentials, or elevation.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$PSNativeCommandUseErrorActionPreference = $false
$scriptPath = Join-Path $PSScriptRoot '../../server/crates/eve-server/src/private_acl.ps1'
$source = [IO.File]::ReadAllText($scriptPath)
$tokens = $null
$parseErrors = $null
[void][System.Management.Automation.Language.Parser]::ParseInput($source, [ref]$tokens, [ref]$parseErrors)
if ($parseErrors.Count) { throw 'Embedded ACL helper has PowerShell syntax errors' }
$encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($source))
if ($encoded.Length -gt 30000) { throw 'Embedded ACL helper exceeds Windows command-line budget' }
$shell = Join-Path $env:SystemRoot 'System32/WindowsPowerShell/v1.0/powershell.exe'
function Invoke-PrivateHelper([string]$op, [string]$path) {
    $env:EVE_PRIVATE_ACL_OPERATION = $op
    $env:EVE_PRIVATE_ACL_PATH = $path
    & $shell -NoLogo -NoProfile -NonInteractive -EncodedCommand $encoded
    return $LASTEXITCODE
}
$selected = $null
$roots = @(
    [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData),
    [Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)
)
for ($i = 0; $i -lt $roots.Count; $i++) {
    if ([string]::IsNullOrWhiteSpace($roots[$i])) { continue }
    $probe = Join-Path $roots[$i] ('SpaceOffline-Control-probe-' + [Guid]::NewGuid().ToString('N'))
    if (Test-Path -LiteralPath $probe) { throw 'Unexpected probe collision' }
    $created = $false
    try {
        $result = Invoke-PrivateHelper 'prepare' $probe
        Write-Host "ACL preflight root $i prepare: $result"
        if ($result -ne 0) { continue }
        $created = $true
        $file = Join-Path $probe 'admin.token'
        $result = Invoke-PrivateHelper 'create-file' $file
        Write-Host "ACL preflight root $i create-file: $result"
        if ($result -ne 0) { continue }
        $result = Invoke-PrivateHelper 'file' $file
        Write-Host "ACL preflight root $i verify-file: $result"
        if ($result -ne 0) { continue }
        $selected = $roots[$i]
        break
    } finally {
        if ($created) { Remove-Item -LiteralPath $probe -Recurse -Force }
        Remove-Item Env:EVE_PRIVATE_ACL_OPERATION,Env:EVE_PRIVATE_ACL_PATH -ErrorAction SilentlyContinue
    }
}
if ($null -eq $selected) {
    throw 'Neither OS-reported profile root passed native private ACL preflight; see fixed stage codes above.'
}
if (-not $env:GITHUB_ENV) { throw 'This preflight is for hosted CI only' }
"SPACE_OFFLINE_CONTROL_ROOT=$selected" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
Write-Host 'PASS: private directory and file ACL preflight'
