//! Windows-only private control directory. No new crate or unsafe code.
//! The embedded PowerShell 5.1 helper uses Windows ACLs and fails closed.
//! Trust boundary: a normal local NTFS user profile, not an adversarial
//! same-user process, administrator, or compromised OS/profile ancestor.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SCRIPT: &str = include_str!("private_acl.ps1");

fn check(operation: &str, path: &Path) -> io::Result<()> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("Windows SystemRoot missing"))?;
    let shell = root.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let status = Command::new(shell)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("EVE_PRIVATE_ACL_OPERATION", operation)
        .env("EVE_PRIVATE_ACL_PATH", path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "private Windows ACL check failed; use a dedicated NTFS SpaceOffline-Control directory under LocalApplicationData",
        ))
    }
}

/// Create the dedicated directory with a private DACL, or verify an existing one.
pub fn prepare_dir(dir: &Path) -> io::Result<()> {
    check("prepare", dir)
}

/// Verify the directory and a named file before reading any credential.
pub fn verify_file(path: &Path) -> io::Result<()> {
    check("file", path)
}

/// Verify both bot-link files and their directory in one check.
pub fn verify_link(dir: &Path) -> io::Result<()> {
    check("link", dir)
}

/// Write only after validating the directory and file ACL. A newly created
/// empty file inherits the already verified private directory's permissions.
/// Never repair an insecure existing file or expose a secret to PowerShell.
pub(crate) fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("missing parent"))?;
    check("directory", dir)?;
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => drop(file),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    verify_file(path)?;
    let mut file = OpenOptions::new().write(true).truncate(true).open(path)?;
    file.write_all(text.as_bytes())
}

/// Prevent two servers from publishing different credentials in one directory.
/// No secret is stored in this file; the OS releases the lock on process exit.
pub(crate) fn lock_dir(dir: &Path) -> io::Result<File> {
    prepare_dir(dir)?;
    let path = dir.join("control.lock");
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => drop(file),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    verify_file(&path)?;
    let file = OpenOptions::new().write(true).open(&path)?;
    file.try_lock().map_err(|e| match e {
        fs::TryLockError::WouldBlock => io::Error::new(
            io::ErrorKind::WouldBlock, "Windows control directory is already in use"),
        fs::TryLockError::Error(e) => e,
    })?;
    Ok(file)
}
