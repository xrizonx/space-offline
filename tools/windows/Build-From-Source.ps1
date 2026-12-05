# Native Windows MSVC source build entrypoint. Build-time Python only.
[CmdletBinding()]
param(
    [ValidateSet('Preview','Targeted','Qualification')][string]$Mode = 'Preview',
    [ValidateRange(1,16)][int]$Jobs = 2,
    [string]$RegistrySource,
    [switch]$Package,
    [switch]$CheckOnly,
    [switch]$Setup
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
Push-Location -LiteralPath $root
try {
    if ($Setup) {
        if ($CheckOnly) { throw 'Use Setup-Build.cmd -CheckOnly for read-only checks.' }
        $setupArgs = @{Install=$true;DownloadContentDependencies=$true}
        if ($RegistrySource) { $setupArgs.RegistrySource = $RegistrySource }
        & (Join-Path $PSScriptRoot 'Setup-Build.ps1') @setupArgs
        $RegistrySource = $null
    }
    foreach ($tool in @('git','py','rustup','cargo','rustc')) {
        if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "Missing $tool. See docs/guides/windows11.md." }
    }
    if ($Package -and $Mode -eq 'Targeted') { throw 'Targeted checks cannot publish a package.' }
    $env:RUSTUP_TOOLCHAIN = '1.93.0-x86_64-pc-windows-msvc'
    & rustc -vV
    if ($LASTEXITCODE -ne 0) { throw 'Install the pinned Rust MSVC toolchain before building.' }
    $version = & py -3 -c "import sys; assert sys.version_info >= (3,11) and sys.maxsize > 2**32; print(sys.version.split()[0])"
    if ($LASTEXITCODE -ne 0) { throw 'Build-time 64-bit Python 3.11+ is required.' }
    Write-Host "Build-time Python $version; desktop runtime does not require it."
    $registry = Join-Path $root 'out/windows-registry'
    if ($RegistrySource) {
        if (Test-Path -LiteralPath $registry) { throw 'Registry exists; omit RegistrySource to verify and reuse it.' }
        & py -3 -I tools/windows/prepare_registry.py --source $RegistrySource --destination $registry
        if ($LASTEXITCODE -ne 0) { throw 'Audited registry staging failed.' }
    }
    & py -3 -I tools/windows/prepare_registry.py --check --destination $registry
    if ($LASTEXITCODE -ne 0) { throw 'Download the audited-windows-registry artifact from Actions, extract it, and pass -RegistrySource.' }
    $desktop = Join-Path $root 'tools/windows/native_desktop.ps1'
    $tokens = $null; $errors = $null
    [void][System.Management.Automation.Language.Parser]::ParseFile($desktop,[ref]$tokens,[ref]$errors)
    if ($errors.Count) { $errors | ForEach-Object { Write-Host $_.Message }; throw 'Desktop syntax check failed.' }
    & (Join-Path $PSScriptRoot 'Setup-Build.ps1') -CheckOnly
    if ($CheckOnly) { Write-Host 'PASS: toolchain, registry, dependency and desktop parser preflight'; return }
    if ($Package) {
        $dirty = & git status --porcelain --untracked-files=normal
        if ($LASTEXITCODE -ne 0 -or $dirty) { throw 'Packaging requires a clean Git checkout of the matching revision.' }
    }
    $reportDir = Join-Path $root 'out/windows-build/reports'
    $before = @{}
    if (Test-Path -LiteralPath $reportDir) {
        Get-ChildItem -LiteralPath $reportDir -Filter 'build-*.json' -File | ForEach-Object { $before[$_.FullName] = $true }
    }
    $buildArgs = @('-3','-I','tools/windows/build.py','--jobs',"$Jobs")
    switch ($Mode) {
        'Preview' { $buildArgs += '--preview' }
        'Targeted' { $buildArgs += '--targeted' }
        'Qualification' { $buildArgs += @('--test','--smoke','--smoke-controls') }
    }
    & py @buildArgs
    if ($LASTEXITCODE -ne 0) { throw 'Build failed; inspect out/windows-build/reports.' }
    if ($Package) {
        $fresh = @(Get-ChildItem -LiteralPath $reportDir -Filter 'build-*.json' -File | Where-Object { -not $before.ContainsKey($_.FullName) })
        if ($fresh.Count -ne 1) { throw 'Expected exactly one fresh build receipt.' }
        $packageArgs = @('-3','-I','tools/windows/package.py','--receipt',$fresh[0].FullName)
        if ($Mode -eq 'Preview') { $packageArgs += '--development-preview' }
        & py @packageArgs
        if ($LASTEXITCODE -ne 0) { throw 'Packaging refused; see receipt and output.' }
    }
    Write-Host 'PASS: requested build gates completed.'
} finally { Pop-Location }
