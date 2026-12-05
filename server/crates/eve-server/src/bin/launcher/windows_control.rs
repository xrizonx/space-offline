//! Native wrappers for the existing Windows trust boundaries.
//! Uses the server's ACL helper and a fixed PowerShell ownership query, not
//! user-supplied script text. No new dependency or unsafe Windows FFI.
use std::path::Path;

#[cfg(windows)]
pub(super) fn owned(port: u16, pid: u32) -> Result<(), String> {
    use std::process::{Command, Stdio};
    use std::os::windows::process::CommandExt;
    use std::time::Duration;
    use eve_server::game_clock::clock;
    if ![26000, 8090].contains(&port) || pid == 0 { return Err("Invalid local listener request".into()); }
    let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute()).ok_or("Windows SystemRoot unavailable")?;
    let shell = root.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    const SCRIPT: &str = "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; try { $p=[int]$env:SPACE_OFFLINE_LISTENER_PORT; $id=[uint32]$env:SPACE_OFFLINE_LISTENER_PID; $r=@(Get-NetTCPConnection -LocalPort $p -State Listen -ErrorAction Stop); if($r.Count -eq 1 -and $r[0].LocalAddress -ceq '127.0.0.1' -and $r[0].OwningProcess -eq $id){exit 0}; exit 1 } catch { exit 1 }";
    let mut child = Command::new(shell).args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("SPACE_OFFLINE_LISTENER_PORT", port.to_string())
        .env("SPACE_OFFLINE_LISTENER_PID", pid.to_string())
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .creation_flags(0x0800_0000).spawn().map_err(|e| e.to_string())?;
    let deadline = clock::wall() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return if status.success() { Ok(()) } else { Err("Local listener ownership not verified".into()) },
            Ok(None) if clock::wall() < deadline => eve_server::game_clock::clock::wall_sleep(Duration::from_millis(50)),
            _ => {
                // Only the bounded read-only OS query can be terminated.
                let _ = child.kill(); let _ = child.wait();
                return Err("Local listener ownership query timed out".into());
            }
        }
    }
}

#[cfg(not(windows))]
pub(super) fn owned(_port: u16, _pid: u32) -> Result<(), String> { Err("Windows listener check unavailable".into()) }

#[cfg(windows)]
fn acl(path: &Path) -> Result<(), String> {
    eve_server::private_acl::prepare_dir(path).map_err(|e| e.to_string())
}
#[cfg(not(windows))]
fn acl(_path: &Path) -> Result<(), String> { Err("Windows private ACL helper unavailable".into()) }

fn ready(root: &Path, pid: u32, admin: bool) -> Result<(), String> {
    use std::process::{Command, Stdio};
    use std::time::Duration;
    use eve_server::game_clock::clock;
    owned(26000, pid).map_err(|_| "Waiting for owned game listener")?;
    if admin { owned(8090, pid).map_err(|_| "Waiting for owned local dashboard listener")?; }
    let exe = super::under(root, super::BIN).join("eve-offline-server.exe");
    super::unlinked(&exe)?;
    if !exe.is_file() { return Err("Native game greeting probe unavailable".into()); }
    let mut command = Command::new(exe);
    command.args(["--probe", super::GAME]).current_dir(root)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|_| "Game greeting probe could not start")?;
    let deadline = clock::wall() + Duration::from_secs(4);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err("Game greeting probe failed".into()),
            Ok(None) if clock::wall() < deadline => clock::wall_sleep(Duration::from_millis(50)),
            _ => {
                // Only the newly spawned greeting probe may be terminated.
                let _ = child.kill(); let _ = child.wait();
                return Err("Game greeting probe timed out".into());
            }
        }
    }
    owned(26000, pid).map_err(|_| "Game listener ownership changed during the probe")?;
    Ok(())
}

pub(super) fn run(args: &[std::ffi::OsString]) -> Option<Result<(), String>> {
    let result = || -> Result<(), String> {
        match args {
            [cmd, path] if cmd == "prepare-private" => acl(Path::new(path)),
            [cmd, root, pid, admin] if cmd == "server-ready" => {
                let pid = pid.to_str().and_then(|x| x.parse().ok()).ok_or("Invalid PID")?;
                ready(Path::new(root), pid, super::flag(admin)?)
            }
            [cmd, port, pid] if cmd == "listener-owned" => {
                let port = port.to_str().and_then(|x| x.parse().ok()).ok_or("Invalid port")?;
                let pid = pid.to_str().and_then(|x| x.parse().ok()).ok_or("Invalid PID")?;
                owned(port, pid)
            }
            _ => Err("Invalid Windows control command".into()),
        }
    };
    match args.first().and_then(|v| v.to_str()) {
        Some("prepare-private" | "listener-owned" | "server-ready") => Some(result()),
        _ => None,
    }
}
