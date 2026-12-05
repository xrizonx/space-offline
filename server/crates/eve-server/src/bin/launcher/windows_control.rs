//! Native wrappers for the existing Windows trust boundaries.
//! Uses the server's ACL helper and a fixed PowerShell ownership query, not
//! user-supplied script text. No new dependency or unsafe Windows FFI.
use std::path::Path;

#[cfg(windows)]
fn owned_set(ports: &[u16], pid: u32, cancelled: &impl Fn() -> bool) -> Result<(), String> {
    use std::process::{Command, Stdio};
    use std::os::windows::process::CommandExt;
    use std::time::Duration;
    use eve_server::game_clock::clock;
    if !matches!(ports, [26000] | [8090] | [8091] | [26000, 8090]) || pid == 0 {
        return Err("Invalid local listener request".into());
    }
    if cancelled() { return Err("Session closing".into()); }
    let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute()).ok_or("Windows SystemRoot unavailable")?;
    let shell = root.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    const SCRIPT: &str = "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; try { $ports=@($env:SPACE_OFFLINE_LISTENER_PORTS.Split(',') | ForEach-Object {[uint16]$_}); $id=[uint32]$env:SPACE_OFFLINE_LISTENER_PID; $rows=@(Get-NetTCPConnection -LocalPort $ports -State Listen -ErrorAction Stop); if($rows.Count -ne $ports.Count){exit 1}; foreach($p in $ports){$r=@($rows | Where-Object {$_.LocalPort -eq $p}); if($r.Count -ne 1 -or $r[0].LocalAddress -cne '127.0.0.1' -or $r[0].OwningProcess -ne $id){exit 1}}; exit 0 } catch { exit 1 }";
    let mut child = Command::new(shell).args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("SPACE_OFFLINE_LISTENER_PORTS", ports.iter().map(u16::to_string).collect::<Vec<_>>().join(","))
        .env("SPACE_OFFLINE_LISTENER_PID", pid.to_string())
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .creation_flags(0x0800_0000).spawn().map_err(|e| e.to_string())?;
    let deadline = clock::wall() + Duration::from_secs(10);
    loop {
        if cancelled() {
            // Cancel only the read-only OS query, never an owned game process.
            let _ = child.kill();
            let _ = child.wait();
            return Err("Session closing".into());
        }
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
fn owned_set(_ports: &[u16], _pid: u32, _cancelled: &impl Fn() -> bool) -> Result<(), String> {
    Err("Windows listener check unavailable".into())
}

pub(super) fn owned_cancellable(port: u16, pid: u32, cancelled: impl Fn() -> bool) -> Result<(), String> {
    owned_set(&[port], pid, &cancelled)
}

pub(super) fn owned(port: u16, pid: u32) -> Result<(), String> {
    owned_cancellable(port, pid, || false)
}

fn owned_required(pid: u32, admin: bool) -> Result<(), String> {
    let ports: &[u16] = if admin { &[26000, 8090] } else { &[26000] };
    owned_set(ports, pid, &|| false)
}

// Maintenance checks the OS listener table, not a 400ms TCP connect.
// A delayed loopback refusal is not evidence of a listening server.
#[cfg(windows)]
pub(super) fn maintenance_ports()->Result<(),String>{
    use std::{process::{Command,Stdio},time::Duration};
    use std::os::windows::process::CommandExt;
    use eve_server::game_clock::clock::{wall,wall_sleep};
    let system=std::env::var_os("SystemRoot").map(std::path::PathBuf::from).filter(|p|p.is_absolute()).ok_or("Windows SystemRoot unavailable")?;
    let shell=system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    super::unlinked(&shell)?;
    const SCRIPT:&str=r#"$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; try {
      $ports=@(26000,5222,8443,8090)
      $listeners=@([Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties().GetActiveTcpListeners() | Where-Object {$ports -contains $_.Port})
      if ($listeners.Count -eq 0) { [Console]::WriteLine('FREE'); exit 0 }
      foreach ($p in @($listeners | Select-Object -ExpandProperty Port -Unique | Sort-Object)) { [Console]::WriteLine("OCCUPIED $p") }
      exit 3
    } catch { exit 4 }"#;
    let mut child=Command::new(shell).args(["-NoLogo","-NoProfile","-NonInteractive","-Command",SCRIPT])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn().map_err(|_|"Cannot query Windows maintenance ports")?;
    let deadline=wall()+Duration::from_secs(10);
    loop {
        match child.try_wait(){
            Ok(Some(_))=>break,
            Ok(None) if wall()<deadline=>wall_sleep(Duration::from_millis(50)),
            _=>{let _=child.kill();let _=child.wait();return Err("Cannot confirm local maintenance ports are closed: Windows listener query timed out".into());}
        }
    }
    let out=child.wait_with_output().map_err(|_|"Cannot collect Windows maintenance port status")?;
    let text=std::str::from_utf8(&out.stdout).map_err(|_|"Invalid Windows listener result")?;
    maintenance_result(out.status.code(),text)
}
fn maintenance_result(code:Option<i32>,text:&str)->Result<(),String>{
    if code==Some(0)&&text.trim()=="FREE"{return Ok(());}
    if code==Some(3){
        let ports=text.lines().map(|s|s.strip_prefix("OCCUPIED ").and_then(|s|s.parse::<u16>().ok()).filter(|p|[26000,5222,8443,8090].contains(p))).collect::<Option<Vec<_>>>();
        if let Some(ports)=ports.filter(|p|!p.is_empty()&&p.len()<=4){
            return Err(format!("Local server port {} occupied (active Windows listener); save and stop owning server before maintenance. Inspect Get-NetTCPConnection -State Listen for OwningProcess.",ports.iter().map(u16::to_string).collect::<Vec<_>>().join(", ")));
        }
    }
    Err("Cannot confirm local maintenance ports are closed: Windows listener table query failed; inspect Get-NetTCPConnection -State Listen".into())
}
#[cfg(not(windows))]
pub(super) fn maintenance_ports()->Result<(),String>{Err("Windows maintenance port inspection unavailable".into())}
#[cfg(test)]
#[test]
fn maintenance_result_never_accepts_ambiguous_status(){
    assert!(maintenance_result(Some(0),"FREE\r\n").is_ok());
    assert!(maintenance_result(Some(3),"OCCUPIED 26000\r\n").unwrap_err().contains("26000 occupied"));
    assert!(maintenance_result(Some(0),"").is_err());
    assert!(maintenance_result(Some(4),"FREE").is_err());
    assert!(maintenance_result(Some(3),"OCCUPIED 1234").is_err());
}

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
    owned_required(pid, admin).map_err(|_| "Waiting for owned required local listeners")?;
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
    owned_required(pid, admin).map_err(|_| "Required listener ownership changed during the probe")?;
    Ok(())
}

pub(super) fn run(args: &[std::ffi::OsString]) -> Option<Result<(), String>> {
    let result = || -> Result<(), String> {
        match args {
            [cmd] if cmd == "maintenance-ports" => { maintenance_ports()?; println!("Required maintenance ports have no active listeners"); Ok(()) },
            [cmd, path] if cmd == "prepare-private" => acl(Path::new(path)),
            [cmd, root, pid, admin] if cmd == "server-ready" => {
                let pid = pid.to_str().and_then(|x| x.parse().ok()).ok_or("Invalid PID")?;
                ready(Path::new(root), pid, super::flag(admin)?)
            }
            [cmd, pid, admin] if cmd == "listeners-owned" => {
                let pid = pid.to_str().and_then(|x| x.parse().ok()).ok_or("Invalid PID")?;
                owned_required(pid, super::flag(admin)?)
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
        Some("prepare-private" | "listener-owned" | "listeners-owned" | "server-ready" | "maintenance-ports") => Some(result()),
        _ => None,
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn ownership_rejects_invalid_sets_and_cancelled_requests_without_os_query() {
        assert!(owned_set(&[], 1, &|| false).is_err());
        assert!(owned_set(&[26000, 26000], 1, &|| false).is_err());
        assert!(owned_set(&[26000, 8090], 0, &|| false).is_err());
        assert_eq!(owned_cancellable(26000, 1, || true).unwrap_err(), "Session closing");
    }
}
