//! Fixed Windows desktop renderer adapter; no game processes started.
use std::path::Path;
#[cfg(windows)]
pub(super) fn run(root: &Path, smoke: bool) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    super::unlinked(&root)?;
    let script = super::under(&root, "tools/windows/native_desktop.ps1");
    super::unlinked(&script)?;
    if !script.is_file() { return Err("Desktop renderer unavailable".into()); }
    let icon=super::under(&root,"tools/windows/space-offline.ico");
    super::unlinked(&icon)?;
    if !icon.is_file(){return Err("Launcher branding asset unavailable; extract the complete package".into());}
    let exe = std::env::current_exe().map_err(|_| "Launcher binary unavailable")?;
    super::unlinked(&exe)?;
    let system = std::env::var_os("SystemRoot").map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute()).ok_or("Windows SystemRoot unavailable")?;
    let shell = system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    super::unlinked(&shell)?;
    let status = Command::new(shell)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-STA", "-File"])
        .arg(&script)
        .env("SPACE_OFFLINE_DESKTOP_ROOT", &root)
        .env("SPACE_OFFLINE_DESKTOP_BINARY", &exe)
        .env("SPACE_OFFLINE_DESKTOP_SMOKE", if smoke { "1" } else { "0" })
        .current_dir(root).stdin(Stdio::null())
        .status().map_err(|_| "Windows desktop adapter could not start")?;
    if status.success() { Ok(()) } else { Err("Windows desktop adapter failed; inspect PowerShell policy or output".into()) }
}
#[cfg(not(windows))]
pub(super) fn run(_root: &Path, _smoke: bool) -> Result<(), String> {
    Err("Windows desktop adapter requires Windows".into())
}
