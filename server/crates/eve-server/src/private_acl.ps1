# Embedded by private_acl.rs. Windows PowerShell 5.1 / .NET Framework.
# No credentials enter this process. Only an operation and a filesystem path.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$stage = 10
try {
    $sid = [System.Security.Principal.WindowsIdentity]::GetCurrent().User
    $sidType = [System.Security.Principal.SecurityIdentifier]
    $local = [Environment]::GetFolderPath([Environment+SpecialFolder]::LocalApplicationData)
    if ([string]::IsNullOrWhiteSpace($local)) { throw 'No local profile' }
    $local = [IO.Path]::GetFullPath($local).TrimEnd('\')
    $op = $env:EVE_PRIVATE_ACL_OPERATION
    $path = $env:EVE_PRIVATE_ACL_PATH
    if ($path -notmatch '^[A-Za-z]:\\') { throw 'Absolute local path required' }
    $path = [IO.Path]::GetFullPath($path).TrimEnd('\')
    if ($op -in @('file','create-file')) {
        $dir = [IO.Path]::GetDirectoryName($path)
        if ([IO.Path]::GetFileName($path) -notmatch '^(bot-control\.(addr|token)|admin\.token|bots\.tsv|accounts\.tsv|control\.lock)$') {
            throw 'Unexpected file name'
        }
    } else {
        $dir = $path
    }
    # Accept either OS-reported per-user root, not arbitrary environment
    # overrides. Each candidate must pass the same parent/child ACL checks.
    $userRoot = [Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)
    $roots = @($local)
    if (-not [string]::IsNullOrWhiteSpace($userRoot)) {
        $roots += [IO.Path]::GetFullPath($userRoot).TrimEnd('\')
    }
    $parent = [IO.Path]::GetDirectoryName($dir)
    if ($roots -notcontains $parent -or
        [IO.Path]::GetFileName($dir) -notmatch '^SpaceOffline-Control(-[A-Za-z0-9-]{1,48})?
    $stage = 11
    $drive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($dir))
    if ($drive.DriveType -ne [IO.DriveType]::Fixed -or $drive.DriveFormat -ne 'NTFS') {
        throw 'A local NTFS volume is required'
    }

    # No junctions, symlinks or Git worktrees on the directory chain.
    for ($ancestor = [IO.DirectoryInfo]::new($parent); $null -ne $ancestor; $ancestor = $ancestor.Parent) {
        if (-not $ancestor.Exists -or ($ancestor.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Unexpected profile path'
        }
        if ([IO.File]::Exists([IO.Path]::Combine($ancestor.FullName, '.git')) -or
            [IO.Directory]::Exists([IO.Path]::Combine($ancestor.FullName, '.git'))) {
            throw 'Repository paths are not allowed'
        }
    }

    # The per-user parent must not grant an untrusted identity the ability
    # to delete children, replace ACLs, take ownership or delete the parent.
    $stage = 12
    $parentAcl = [IO.Directory]::GetAccessControl($parent)
    $trusted = @($sid.Value, 'S-1-5-18', 'S-1-5-32-544')
    $stage = 16
    $owner = $parentAcl.GetOwner($sidType).Value
    if ($trusted -notcontains $owner) { throw 'Unexpected profile owner' }
    # DELETE_CHILD | WRITE_DAC | WRITE_OWNER | DELETE | GENERIC_ALL.
    # Use integer masks, avoiding enum coercion by Windows PowerShell.
    $danger = 0x100D0040
    $stage = 17
    $parentBytes = $parentAcl.GetSecurityDescriptorBinaryForm()
    $parentRaw = [Security.AccessControl.RawSecurityDescriptor]::new($parentBytes, 0)
    $parentDacl = $parentRaw.DiscretionaryAcl
    if ($null -eq $parentDacl) { throw 'Missing profile DACL' }
    for ($i = 0; $i -lt $parentDacl.Count; $i++) {
        $stage = 18
        $ace = $parentDacl[$i]
        if ($ace -isnot [Security.AccessControl.CommonAce] -or $ace.IsCallback) { throw 'Unsupported profile ACE' }
        $stage = 19
        $principal = $ace.SecurityIdentifier.Value
        # OWNER RIGHTS can only refer to the already-verified owner.
        $ownerRights = $principal -eq 'S-1-3-4'
        if ($ace.AceQualifier -eq [Security.AccessControl.AceQualifier]::AccessAllowed -and
            -not ([int]$ace.AceFlags -band 8) -and
            $trusted -notcontains $principal -and -not $ownerRights -and
            (([int]$ace.AccessMask -band $danger) -ne 0)) {
            throw 'Untrusted profile write/delete control'
        }
    }

    $stage = 13
    $full = [Security.AccessControl.FileSystemRights]::FullControl
    $inherit = [Security.AccessControl.InheritanceFlags]::ContainerInherit -bor
               [Security.AccessControl.InheritanceFlags]::ObjectInherit
    if ($op -eq 'prepare' -and -not [IO.Directory]::Exists($dir)) {
        $security = [Security.AccessControl.DirectorySecurity]::new()
        $security.SetOwner($sid)
        $security.SetAccessRuleProtection($true, $false)
        $rule = [Security.AccessControl.FileSystemAccessRule]::new(
            $sid, $full, $inherit, [Security.AccessControl.PropagationFlags]::None,
            [Security.AccessControl.AccessControlType]::Allow)
        $security.AddAccessRule($rule)
        # Create with the restricted descriptor, not create-then-chmod.
        [IO.Directory]::CreateDirectory($dir, $security) | Out-Null
    }

    function Assert-Private([string]$item, [bool]$isDirectory) {
        $attributes = [IO.File]::GetAttributes($item)
        if ($attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Reparse point' }
        if ([bool]($attributes -band [IO.FileAttributes]::Directory) -ne $isDirectory) {
            throw 'Unexpected file type'
        }
        if ($isDirectory) { $security = [IO.Directory]::GetAccessControl($item) }
        else { $security = [IO.File]::GetAccessControl($item) }
        if ($security.GetOwner($sidType).Value -ne $sid.Value) { throw 'Unexpected owner' }
        if ($isDirectory -and -not $security.AreAccessRulesProtected) { throw 'Inherited directory permissions' }
        $raw = [Security.AccessControl.RawSecurityDescriptor]::new($security.GetSecurityDescriptorBinaryForm(), 0)
        $dacl = $raw.DiscretionaryAcl
        if ($null -eq $dacl -or $dacl.Count -ne 1) { throw 'Unexpected DACL' }
        $ace = $dacl[0]
        if ($ace -isnot [Security.AccessControl.CommonAce] -or $ace.IsCallback -or
            $ace.AceQualifier -ne [Security.AccessControl.AceQualifier]::AccessAllowed -or
            $ace.SecurityIdentifier.Value -ne $sid.Value -or
            $ace.AccessMask -ne [int]$full) { throw 'Unexpected access rule' }
        if ($isDirectory -and [int]$ace.AceFlags -ne 3) { throw 'Unexpected directory inheritance' }
        if (-not $isDirectory -and [int]$ace.AceFlags -notin @(0,16)) { throw 'Unexpected file inheritance' }
    }
    $stage = 14
    Assert-Private $dir $true
    $stage = 15
    switch ($op) {
        'prepare' {}
        'directory' {}
        'file' { Assert-Private $path $false }
        'create-file' {
            # Atomic creation with an explicit owner/DACL. An elevated token
            # may otherwise give a new file the Administrators group owner.
            # Never rewrite an existing file's ACL.
            $stage = 20
            if (-not [IO.File]::Exists($path)) {
                $fileSecurity = [Security.AccessControl.FileSecurity]::new()
                $fileSecurity.SetOwner($sid)
                $fileSecurity.SetAccessRuleProtection($true, $false)
                $fileRule = [Security.AccessControl.FileSystemAccessRule]::new(
                    $sid, $full, [Security.AccessControl.AccessControlType]::Allow)
                $fileSecurity.AddAccessRule($fileRule)
                $stream = [IO.FileStream]::new($path, [IO.FileMode]::CreateNew,
                    $full, [IO.FileShare]::ReadWrite, 4096,
                    [IO.FileOptions]::None, $fileSecurity)
                $stream.Dispose()
            }
            $stage = 15
            Assert-Private $path $false
        }
        'link' {
            Assert-Private ([IO.Path]::Combine($dir,'bot-control.addr')) $false
            Assert-Private ([IO.Path]::Combine($dir,'bot-control.token')) $false
        }
        default { throw 'Unexpected operation' }
    }
    exit 0
} catch {
    # Do not echo paths, environment values or credentials into logs.
    exit $stage
}
) {
        throw 'Use a dedicated SpaceOffline-Control directory directly under an approved user profile root'
    }
    $stage = 11
    $drive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($dir))
    if ($drive.DriveType -ne [IO.DriveType]::Fixed -or $drive.DriveFormat -ne 'NTFS') {
        throw 'A local NTFS volume is required'
    }

    # No junctions, symlinks or Git worktrees on the directory chain.
    for ($ancestor = [IO.DirectoryInfo]::new($local); $null -ne $ancestor; $ancestor = $ancestor.Parent) {
        if (-not $ancestor.Exists -or ($ancestor.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Unexpected profile path'
        }
        if ([IO.File]::Exists([IO.Path]::Combine($ancestor.FullName, '.git')) -or
            [IO.Directory]::Exists([IO.Path]::Combine($ancestor.FullName, '.git'))) {
            throw 'Repository paths are not allowed'
        }
    }

    # The per-user parent must not grant an untrusted identity the ability
    # to delete children, replace ACLs, take ownership or delete the parent.
    $stage = 12
    $parentAcl = [IO.Directory]::GetAccessControl($local)
    $trusted = @($sid.Value, 'S-1-5-18', 'S-1-5-32-544')
    if ($trusted -notcontains $parentAcl.GetOwner($sidType).Value) { throw 'Unexpected profile owner' }
    $danger = [int]([Security.AccessControl.FileSystemRights]::DeleteSubdirectoriesAndFiles -bor
        [Security.AccessControl.FileSystemRights]::ChangePermissions -bor
        [Security.AccessControl.FileSystemRights]::TakeOwnership -bor
        [Security.AccessControl.FileSystemRights]::Delete)
    $parentRaw = [Security.AccessControl.RawSecurityDescriptor]::new($parentAcl.GetSecurityDescriptorBinaryForm(), 0)
    if ($null -eq $parentRaw.DiscretionaryAcl) { throw 'Missing profile DACL' }
    foreach ($ace in $parentRaw.DiscretionaryAcl) {
        if ($ace -isnot [Security.AccessControl.CommonAce] -or $ace.IsCallback) { throw 'Unsupported profile ACE' }
        if ($ace.AceQualifier -eq [Security.AccessControl.AceQualifier]::AccessAllowed -and
            -not ($ace.AceFlags -band [Security.AccessControl.AceFlags]::InheritOnly) -and
            $trusted -notcontains $ace.SecurityIdentifier.Value -and
            (($ace.AccessMask -band $danger) -ne 0 -or ($ace.AccessMask -band 0x10000000) -ne 0)) {
            throw 'Untrusted profile write/delete control'
        }
    }

    $stage = 13
    $full = [Security.AccessControl.FileSystemRights]::FullControl
    $inherit = [Security.AccessControl.InheritanceFlags]::ContainerInherit -bor
               [Security.AccessControl.InheritanceFlags]::ObjectInherit
    if ($op -eq 'prepare' -and -not [IO.Directory]::Exists($dir)) {
        $security = [Security.AccessControl.DirectorySecurity]::new()
        $security.SetOwner($sid)
        $security.SetAccessRuleProtection($true, $false)
        $rule = [Security.AccessControl.FileSystemAccessRule]::new(
            $sid, $full, $inherit, [Security.AccessControl.PropagationFlags]::None,
            [Security.AccessControl.AccessControlType]::Allow)
        $security.AddAccessRule($rule)
        # Create with the restricted descriptor, not create-then-chmod.
        [IO.Directory]::CreateDirectory($dir, $security) | Out-Null
    }

    function Assert-Private([string]$item, [bool]$isDirectory) {
        $attributes = [IO.File]::GetAttributes($item)
        if ($attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Reparse point' }
        if ([bool]($attributes -band [IO.FileAttributes]::Directory) -ne $isDirectory) {
            throw 'Unexpected file type'
        }
        if ($isDirectory) { $security = [IO.Directory]::GetAccessControl($item) }
        else { $security = [IO.File]::GetAccessControl($item) }
        if ($security.GetOwner($sidType).Value -ne $sid.Value) { throw 'Unexpected owner' }
        if ($isDirectory -and -not $security.AreAccessRulesProtected) { throw 'Inherited directory permissions' }
        $raw = [Security.AccessControl.RawSecurityDescriptor]::new($security.GetSecurityDescriptorBinaryForm(), 0)
        $dacl = $raw.DiscretionaryAcl
        if ($null -eq $dacl -or $dacl.Count -ne 1) { throw 'Unexpected DACL' }
        $ace = $dacl[0]
        if ($ace -isnot [Security.AccessControl.CommonAce] -or $ace.IsCallback -or
            $ace.AceQualifier -ne [Security.AccessControl.AceQualifier]::AccessAllowed -or
            $ace.SecurityIdentifier.Value -ne $sid.Value -or
            $ace.AccessMask -ne [int]$full) { throw 'Unexpected access rule' }
        if ($isDirectory -and [int]$ace.AceFlags -ne 3) { throw 'Unexpected directory inheritance' }
        if (-not $isDirectory -and [int]$ace.AceFlags -notin @(0,16)) { throw 'Unexpected file inheritance' }
    }
    $stage = 14
    Assert-Private $dir $true
    $stage = 15
    switch ($op) {
        'prepare' {}
        'directory' {}
        'file' { Assert-Private $path $false }
        'link' {
            Assert-Private ([IO.Path]::Combine($dir,'bot-control.addr')) $false
            Assert-Private ([IO.Path]::Combine($dir,'bot-control.token')) $false
        }
        default { throw 'Unexpected operation' }
    }
    exit 0
} catch {
    # Do not echo paths, environment values or credentials into logs.
    exit $stage
}
