//! Windows-only private control directory. No new crate or unsafe code.
//! The embedded PowerShell 5.1 helper uses Windows ACLs and fails closed.
//! Trust boundary: a normal local NTFS user profile, not an adversarial
//! same-user process, administrator, or compromised OS/profile ancestor.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const SCRIPT: &str = include_str!("private_acl.ps1");

/// PowerShell 5.1's -EncodedCommand accepts UTF-16LE base64. This avoids
/// native Windows argv quoting changing the meaning of embedded script
/// quotes/newlines. Only static script text is encoded, never credentials.
fn encoded_command(script: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        encoded.push(ALPHABET[(a >> 2) as usize] as char);
        encoded.push(ALPHABET[(((a & 3) << 4) | (b >> 4)) as usize] as char);
        encoded.push(if chunk.len() >= 2 { ALPHABET[(((b & 15) << 2) | (c >> 6)) as usize] as char } else { '=' });
        encoded.push(if chunk.len() == 3 { ALPHABET[(c & 63) as usize] as char } else { '=' });
    }
    encoded
}

fn check(operation: &str, path: &Path) -> io::Result<()> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("Windows SystemRoot missing"))?;
    let shell = root.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let encoded = encoded_command(SCRIPT);
    if encoded.len() > 30_000 {
        return Err(io::Error::other("private ACL helper exceeds Windows command-line budget"));
    }
    let mut child = Command::new(shell)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand"])
        .arg(encoded)
        .env("EVE_PRIVATE_ACL_OPERATION", operation)
        .env("EVE_PRIVATE_ACL_PATH", path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()?;
    let deadline = crate::game_clock::clock::wall() + Duration::from_secs(15);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if crate::game_clock::clock::wall() < deadline => crate::game_clock::clock::wall_sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(io::ErrorKind::TimedOut, "private Windows ACL helper did not finish"));
            }
        }
    };
    if status.success() {
        Ok(())
    } else {
        // Only a fixed diagnostic category is exposed, never PowerShell's
        // arbitrary exception text, paths, environment or credentials.
        let reason = match status.code() {
            Some(10) => "profile/path or allowed filename",
            Some(11) => "profile volume is not a fixed NTFS drive",
            Some(21) => "missing profile ancestor",
            Some(22) => "profile ancestor is a reparse point",
            Some(23) => "control directory is a repository or Git marker could not be inspected",
            Some(24) => "private Git ignore guard missing, unsafe or invalid",
            Some(12) => "profile parent access control",
            Some(13) => "private directory creation",
            Some(14) => "private directory verification",
            Some(15) => "private file verification",
            Some(16) => "profile parent owner",
            Some(17) => "profile parent security descriptor",
            Some(18) => "unsupported profile parent ACE",
            Some(19) => "profile parent allows untrusted destructive access",
            Some(20) => "private file creation",
            _ => "helper execution",
        };
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("private Windows ACL check failed ({reason}); use a dedicated NTFS SpaceOffline-Control directory under LocalApplicationData or UserProfile"),
        ))
    }
}

/// Default to LocalApplicationData. An explicit alternate root is checked
/// against OS-reported profile locations by the ACL helper, never trusted
/// merely because this environment variable is set.
pub fn control_root() -> io::Result<PathBuf> {
    std::env::var_os("SPACE_OFFLINE_CONTROL_ROOT")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| io::Error::other("Windows control root unavailable"))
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
    check("create-file", path)?;
    let mut file = OpenOptions::new().write(true).truncate(true).open(path)?;
    file.write_all(text.as_bytes())
}

/// Create a new ACL-verified empty file for local maintenance. The fixed
/// OS adapter enforces the permitted directory and basename policy.
pub fn create_maintenance_file(path:&Path)->io::Result<()> {
    match fs::symlink_metadata(path){
        Ok(_)=>return Err(io::Error::new(io::ErrorKind::AlreadyExists,"Private maintenance destination exists")),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
        Err(e)=>return Err(e),
    }
    check("create-file",path)
}

/// Prevent two servers from publishing different credentials in one directory.
/// No secret is stored in this file; the OS releases the lock on process exit.
pub fn lock_dir(dir: &Path) -> io::Result<File> {
    prepare_dir(dir)?;
    let path = dir.join("control.lock");
    check("create-file", &path)?;
    let file = OpenOptions::new().write(true).open(&path)?;
    file.try_lock().map_err(|e| match e {
        fs::TryLockError::WouldBlock => io::Error::new(
            io::ErrorKind::WouldBlock, "Windows control directory is already in use"),
        fs::TryLockError::Error(e) => e,
    })?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_encoding_is_utf16le_base64() {
        assert_eq!(encoded_command(""), "");
        assert_eq!(encoded_command("A"), "QQA=");
        assert_eq!(encoded_command("AB"), "QQBCAA==");
        assert_eq!(encoded_command("ABC"), "QQBCAEMA");
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let id: String = crate::accounts::urandom32()
                .unwrap()
                .iter()
                .take(8)
                .map(|b| format!("{b:02x}"))
                .collect();
            let local = control_root().expect("verified profile root");
            let dir = local.join(format!("SpaceOffline-Control-test-{id}"));
            assert!(!dir.exists());
            prepare_dir(&dir).expect("private ACL directory");
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn private_files_and_exclusive_directory_lease() {
        let dir = Scratch::new();
        let path = dir.0.join("bot-control.token");
        write_private(&path, "invented-test-value\n").unwrap();
        verify_file(&path).unwrap();
        write_private(&path, "second-invented-value\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "second-invented-value\n");
        let addr = dir.0.join("bot-control.addr");
        write_private(&addr, "127.0.0.1:9\n").unwrap();
        verify_link(&dir.0).unwrap();
        let first = lock_dir(&dir.0).unwrap();
        assert_eq!(lock_dir(&dir.0).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        drop(first);
        let second = lock_dir(&dir.0).unwrap();
        drop(second);
    }

    #[test]
    fn legacy_accounts_require_verified_private_file() {
        use crate::accounts::{Accounts, hex, sha256};
        let dir = Scratch::new();
        let path = dir.0.join("accounts.tsv");
        let record = format!("{}\t1\tgm\tFixture\n", hex(&sha256(b"synthetic-fixture")));
        write_private(&path, &record).unwrap();
        assert_eq!(Accounts::load(&path).unwrap().list().len(), 1);
        let icacls = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/icacls.exe");
        let status = Command::new(icacls)
            .arg(&path)
            .args(["/grant", "*S-1-1-0:(W)"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "grant deliberately broad write access to synthetic file");
        assert!(Accounts::load(&path).unwrap_err().contains("private Windows ACL check failed"));
    }

    #[test]
    fn private_git_guard_is_required_and_control_repo_is_refused() {
        let dir = Scratch::new();
        let ignore = dir.0.join(".gitignore");
        verify_file(&dir.0.join("admin.token")).unwrap_err();
        assert_eq!(fs::read_to_string(&ignore).unwrap(),
                   "# Private Space Offline control files; never commit.\n*\n");
        let token = dir.0.join("admin.token");
        write_private(&token, "synthetic-only\n").unwrap();
        fs::write(&ignore, "!admin.token\n").unwrap();
        assert!(verify_file(&token).is_err());
        assert!(write_private(&token, "must-not-write\n").is_err());
        assert_eq!(fs::read_to_string(&token).unwrap(), "synthetic-only\n");
        fs::write(&ignore, "# Private Space Offline control files; never commit.\n*\n").unwrap();
        verify_file(&token).unwrap();
        fs::create_dir(dir.0.join(".git")).unwrap();
        assert!(prepare_dir(&dir.0).is_err());
        assert!(verify_file(&token).is_err());
    }

    #[test]
    fn expanded_file_acl_is_refused_before_any_secret_write() {
        let dir = Scratch::new();
        let path = dir.0.join("admin.token");
        write_private(&path, "synthetic-only\n").unwrap();
        let icacls = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/icacls.exe");
        let status = Command::new(icacls)
            .arg(&path)
            .args(["/grant", "*S-1-1-0:(R)"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "grant a deliberately broad test ACE");
        assert_eq!(verify_file(&path).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert!(write_private(&path, "must-not-write\n").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "synthetic-only\n");
    }
}
