# Windows 11 source build bootstrap. Never changes execution policy or installs
# global Python libraries. Installation is opt-in; vendor installers may request UAC.
[CmdletBinding()]
param(
    [switch]$Install,
    [switch]$CheckOnly,
    [string]$RegistrySource,
    [long]$RegistryRun = 0,
    [switch]$DownloadContentDependencies,
    [switch]$Build,
    [ValidateSet('Preview','Targeted','Qualification')][string]$Mode = 'Preview',
    [ValidateRange(1,16)][int]$Jobs = 2,
    [switch]$Package
)
$ErrorActionPreference = 'Stop'
if ($CheckOnly -and ($Install -or $Build -or $RegistrySource -or $RegistryRun -or $DownloadContentDependencies -or $Package)) {
    throw 'CheckOnly cannot be combined with installation, registry staging or build options.'
}
if ($Package -and (-not $Build -or $Mode -eq 'Targeted')) { throw 'Package requires Build in Preview or Qualification mode.' }
if ($RegistryRun -lt 0 -or ($RegistryRun -and $RegistrySource)) { throw 'Choose one registry source.' }
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$toolchain = '1.93.0-x86_64-pc-windows-msvc'
function Refresh-ProcessPath {
    $entries = @($env:Path -split ';')
    foreach ($scope in @('Machine','User')) {
        $value = [Environment]::GetEnvironmentVariable('Path',$scope)
        if ($value) { $entries += ($value -split ';') }
    }
    $entries += (Join-Path $env:USERPROFILE '.cargo/bin')
    $env:Path = (($entries | Where-Object { $_ } | Select-Object -Unique) -join ';')
}
function Has-Command([string]$name) { return [bool](Get-Command $name -CommandType Application -ErrorAction SilentlyContinue) }
function Ask([string]$question) {
    if (-not $Install) { return $false }
    return ((Read-Host "$question [y/N]") -match '^(y|yes)$')
}
function Run-Checked([string]$exe,[string[]]$argv) {
    & $exe @argv | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "$exe failed (exit $LASTEXITCODE). Read the output; reopen the terminal after installers or reboot if required." }
}
function Install-Package([string]$id,[string[]]$extra=@()) {
    if (-not (Ask "Download and install $id through Windows Package Manager?")) { return }
    if (-not (Has-Command 'winget')) { throw 'Install or update App Installer from Microsoft Store, then rerun. https://aka.ms/getwinget' }
    # Winget resolves the exact package from its official community source and
    # checks installer hashes. Do not suppress agreements, UAC or reboot requests.
    $argsList = @('install','--id',$id,'--exact','--source','winget') + $extra
    Run-Checked 'winget' $argsList
    Refresh-ProcessPath
}
function Test-Python {
    if (-not (Has-Command 'py')) { return $false }
    & py -3 -c "import sys,struct,tkinter; assert sys.version_info >= (3,11) and struct.calcsize('P') == 8; t=tkinter.Tcl(); print(sys.version.split()[0], t.eval('info patchlevel'))" 2>$null | Out-Host
    return ($LASTEXITCODE -eq 0)
}
function Test-Rust {
    if (-not (Has-Command 'rustup')) { return $false }
    & rustup run $toolchain rustc -vV 2>$null | Out-Host
    return ($LASTEXITCODE -eq 0)
}
function Test-Linker {
    if (-not (Test-Rust)) { return $false }
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('space-offline-toolchain-' + [Guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($tmp)
    try {
        $src = Join-Path $tmp 'probe.rs'; $exe = Join-Path $tmp 'probe.exe'
        [IO.File]::WriteAllText($src,'fn main() {}')
        & rustup run $toolchain rustc --target x86_64-pc-windows-msvc $src -o $exe 2>&1 | Out-Host
        if ($LASTEXITCODE -ne 0 -or -not [IO.File]::Exists($exe)) { return $false }
        & $exe
        return ($LASTEXITCODE -eq 0)
    } finally { Remove-Item -LiteralPath $tmp -Recurse -Force }
}
function Show-Result([string]$name,[bool]$ok) {
    if ($ok) { Write-Host "[PASS] $name" -ForegroundColor Green }
    else { Write-Host "[MISSING / FAILED] $name" -ForegroundColor Yellow }
}
Push-Location -LiteralPath $root
try {
    $os = Get-CimInstance Win32_OperatingSystem
    if ([int]$os.BuildNumber -lt 22000 -or $os.ProductType -ne 1 -or -not [Environment]::Is64BitOperatingSystem -or $env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
        throw 'Use 64-bit Windows 11 on x64, with 64-bit Windows PowerShell.'
    }
    Refresh-ProcessPath
    Write-Host 'Space Offline | Windows 11 source build setup'
    Write-Host 'No Docker. Python is needed for build/qualification and legacy content preparation, not the desktop runtime.'
    if (-not (Has-Command 'git')) { Install-Package 'Git.Git' }
    if (-not (Test-Python)) { Install-Package 'Python.Python.3.13' @('--architecture','x64') }
    if (-not (Has-Command 'rustup')) { Install-Package 'Rustlang.Rustup' @('--architecture','x64') }
    if ((Has-Command 'rustup') -and -not (Test-Rust) -and (Ask "Install pinned Rust toolchain $toolchain?")) {
        Run-Checked 'rustup' @('toolchain','install',$toolchain,'--profile','minimal')
    }
    $rustOK = Test-Rust
    $linkOK = $false
    if ($rustOK) {
        $linkOK = Test-Linker
        if (-not $linkOK) {
            Write-Host 'MSVC link probe failed. The Visual Studio Installer must include Desktop development with C++ and a Windows SDK.'
            $vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio/Installer/vswhere.exe'
            $existing = @()
            if (Test-Path -LiteralPath $vswhere) {
                $existing = @(& $vswhere -products '*' -version '[17.0,18.0)' -property installationPath)
            }
            if ($existing.Count -gt 0) {
                Write-Host 'Existing Visual Studio 2022 installation detected. Modify it in Visual Studio Installer rather than force reinstalling.'
                if (Ask 'Open Visual Studio Installer to add the C++ workload and SDK?') {
                    $installer = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio/Installer/setup.exe'
                    if (Test-Path -LiteralPath $installer) { Start-Process -FilePath $installer -Wait }
                }
            } else {
                Install-Package 'Microsoft.VisualStudio.2022.BuildTools' @('--override','--passive --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
            }
            $linkOK = Test-Linker
        }
    }
    $gitOK = Has-Command 'git'
    $pythonOK = Test-Python
    Show-Result 'Git' $gitOK
    Show-Result 'x64 Python 3.11+ with Tcl/Tk' $pythonOK
    Show-Result "Pinned Rust $toolchain" $rustOK
    Show-Result 'MSVC executable compile/link/run (Windows SDK)' $linkOK
    $registry = Join-Path $root 'out/windows-registry'
    $registryOK = $false
    if ($pythonOK) {
        if (-not (Test-Path -LiteralPath $registry) -and ($RegistrySource -or $RegistryRun)) {
            if ($RegistryRun) {
                if (-not (Has-Command 'gh')) { Install-Package 'GitHub.cli' }
                if (-not (Has-Command 'gh')) { throw 'GitHub CLI is required for artifact download. Alternatively extract the audited registry and use -RegistrySource.' }
                & gh auth status --hostname github.com 2>&1 | Out-Host
                if ($LASTEXITCODE -ne 0) {
                    if (-not (Ask 'Open GitHub CLI login?')) { throw 'Sign in with gh auth login, or provide a local audited registry.' }
                    Run-Checked 'gh' @('auth','login','--hostname','github.com','--web')
                }
                $download = Join-Path ([IO.Path]::GetTempPath()) ('space-offline-registry-' + [Guid]::NewGuid().ToString('N'))
                [void][IO.Directory]::CreateDirectory($download)
                try {
                    Run-Checked 'gh' @('run','download',"$RegistryRun",'--repo','xrizonx/space-offline','--name','audited-windows-registry','--dir',$download)
                    # Use the standard ZIP reader only after checking member
                    # names, paths and uncompressed sizes. Final crate digests
                    # are always checked by the existing audited stager.
                    Run-Checked 'py' @('-3','-I','tools/windows/unpack_registry_artifact.py',(Join-Path $download 'audited-registry.zip'),(Join-Path $download 'extracted'))
                    Run-Checked 'py' @('-3','-I','tools/windows/prepare_registry.py','--source',(Join-Path $download 'extracted/windows-registry'),'--destination',$registry)
                } finally { Remove-Item -LiteralPath $download -Recurse -Force }
            } else {
                Run-Checked 'py' @('-3','-I','tools/windows/prepare_registry.py','--source',$RegistrySource,'--destination',$registry)
            }
        }
        if (Test-Path -LiteralPath $registry) {
            & py -3 -I tools/windows/prepare_registry.py --check --destination $registry | Out-Host
            $registryOK = $LASTEXITCODE -eq 0
        }
    }
    Show-Result 'Audited offline crate registry' $registryOK
    if (-not $registryOK) {
        Write-Host 'Obtain audited-windows-registry from https://github.com/xrizonx/space-offline/actions'
        Write-Host 'Extract its inner audited-registry.zip and rerun with -RegistrySource <windows-registry>, or use -RegistryRun <successful-run-id> -Install.'
        Write-Host 'An existing corrupt registry is never overwritten; move it aside manually before retrying.'
    }
    $wheelsOK = $false
    if ($pythonOK) {
        if ($DownloadContentDependencies -or (Ask 'Download missing pinned content dependency wheels if needed?')) {
            Run-Checked 'py' @('-3','-I','tools/windows/content_dependencies.py','--download')
        }
        & py -3 -I tools/windows/content_dependencies.py --probe 2>&1 | Out-Host
        $wheelsOK = $LASTEXITCODE -eq 0
    }
    Show-Result 'Pinned content dependency wheel probe' $wheelsOK
    $drive = Get-Item -LiteralPath $root
    $disk = Get-PSDrive -Name $drive.PSDrive.Name -ErrorAction SilentlyContinue
    if ($disk -and $null -ne $disk.Free) { Write-Host ("Free build drive: {0:N1} GiB (allow tens of GiB for tools and build output)" -f ($disk.Free / 1GB)) }
    if (-not ($gitOK -and $pythonOK -and $rustOK -and $linkOK -and $registryOK -and $wheelsOK)) {
        throw 'Prerequisites incomplete. Review the missing items, rerun with -Install or use the manual guide. No build started.'
    }
    Write-Host 'PASS: source-build prerequisites verified.' -ForegroundColor Green
    if ($Build) {
        $params = @{Mode=$Mode;Jobs=$Jobs;Package=$Package}
        & (Join-Path $PSScriptRoot 'Build-From-Source.ps1') @params
    } else { Write-Host 'Next: Build-From-Source.cmd -Mode Preview -Jobs 2' }
} finally { Pop-Location }
