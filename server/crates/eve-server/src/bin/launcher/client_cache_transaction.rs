//! Fixed Windows current-user resource cache adapter; no Python or new crate.
use std::path::Path;
#[cfg(windows)]
pub(super) fn run(root:&Path,client:&Path,restore:bool,confirm:&str)->Result<(),String>{
    use std::{path::PathBuf,process::{Command,Stdio},time::Duration};
    use std::os::windows::process::CommandExt;
    use eve_server::game_clock::clock::{wall,wall_sleep};
    if confirm!="confirm-closed-and-cache-write"{return Err("Separate closed-client current-user registry consent required".into());}
    super::client_runtime::check_client(root,client)?;
    super::client_verify::verify_manifest(root,client)?;
    super::client_maintenance::closed_ports()?;
    let resolved=client.canonicalize().map_err(|e|e.to_string())?;
    let text=resolved.to_str().ok_or("Invalid client path encoding")?;
    let plain=text.strip_prefix(r"\\?\").unwrap_or(text);
    let client=Path::new(plain);
    let bytes=plain.as_bytes();
    if bytes.len()<3||!bytes[0].is_ascii_alphabetic()||bytes[1]!=b':'||bytes[2]!=b'\\'{
        return Err("Local drive-letter offline client required".into());
    }
    super::unlinked(client)?;
    let target=client.parent().ok_or("Missing cache parent")?;
    let script=super::under(root,"tools/windows/native_cache_transaction.ps1");
    super::unlinked(&script)?;
    let system=std::env::var_os("SystemRoot").map(PathBuf::from).filter(|p|p.is_absolute()).ok_or("Windows SystemRoot unavailable")?;
    let shell=system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    super::unlinked(&shell)?;
    let mut child=Command::new(shell).args(["-NoLogo","-NoProfile","-NonInteractive","-File"]).arg(script)
        .env("SPACE_OFFLINE_CACHE_CLIENT",client).env("SPACE_OFFLINE_CACHE_TARGET",target)
        .env("SPACE_OFFLINE_CACHE_ACTION",if restore{"restore"}else{"apply"})
        .stdin(Stdio::null()).stdout(Stdio::inherit()).stderr(Stdio::inherit())
        .creation_flags(0x0800_0000).spawn().map_err(|_|"CACHEFOLDER adapter unavailable")?;
    let deadline=wall()+Duration::from_secs(30);
    loop{
        match child.try_wait(){
            Ok(Some(status))=>return if status.success(){Ok(())}else{Err("Native CACHEFOLDER operation refused; preserve receipt".into())},
            Ok(None) if wall()<deadline=>wall_sleep(Duration::from_millis(100)),
            _=>{let _=child.kill();let _=child.wait();return Err("CACHEFOLDER adapter interrupted; preserve receipt and retry same action".into());}
        }
    }
}
#[cfg(not(windows))]
pub(super) fn run(_root:&Path,_client:&Path,_restore:bool,_confirm:&str)->Result<(),String>{Err("Windows registry required".into())}
