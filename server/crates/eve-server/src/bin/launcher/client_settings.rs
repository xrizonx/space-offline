//! Read-only Windows client settings and launch policy. Registry access uses
//! a fixed, bounded OS adapter; no new external crate or unsafe code.
//! Never creates or changes a preference, registry value or cache file.
use super::unlinked;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const REQUIRED: &[(&[u8], &[u8])] = &[
    (b"breakpadUpload", b"0"),
    (b"sentry_io_dsn", b"http://0@127.0.0.1:9/0"),
    (b"chatserver_disable_tls", b"1"),
];
const FORBIDDEN: &[&[u8]] = &[b"networkLogging", b"http", b"GOPYCHARM"];
const LAUNCH_BLOCK: &str = r#"{"build":3720952,"server":"127.0.0.1","env":{"HTTP_PROXY":"http://127.0.0.1:9","HTTPS_PROXY":"http://127.0.0.1:9","NO_PROXY":"127.0.0.1,localhost,127.0.0.1","EVE_PUBLIC_GATEWAY_ADDRESS":"127.0.0.1:8443","EVE_CLIENT_SENTRY_DSN":"http://0@127.0.0.1:9/0"},"args":["/noCrashReportUpload","/resfileserver=http://127.0.0.1:9/"],"forbid_args":["/refreshToken","/enableTelemetry","/py","/tools","/thinclient"]}"#;
const MAX_PREFS: u64 = 4 * 1024 * 1024;
const MAX_PROFILES: usize = 4096;

fn trim_ascii(mut data: &[u8]) -> &[u8] {
    while data.first().is_some_and(|b| b.is_ascii_whitespace()) { data = &data[1..]; }
    while data.last().is_some_and(|b| b.is_ascii_whitespace()) { data = &data[..data.len()-1]; }
    data
}

fn validate_prefs(data: &[u8]) -> Result<(), String> {
    let mut hits = vec![0_usize; REQUIRED.len()];
    let mut rows = data.split_inclusive(|&b| b == b'\n');
    for raw in &mut rows {
        let line = if let Some(line) = raw.strip_suffix(b"\n") {
            line.strip_suffix(b"\r").unwrap_or(line)
        } else { raw };
        let Some(eq) = line.iter().position(|&b| b == b'=') else { continue; };
        let key = trim_ascii(&line[..eq]);
        let value = &line[eq+1..];
        if FORBIDDEN.contains(&key) { return Err("Forbidden client preference present".into()); }
        for (i, &(name, expected)) in REQUIRED.iter().enumerate() {
            if key == name {
                hits[i] += 1;
                // Reject even a second identical entry; ambiguous preferences
                // are safer to repair than to guess client precedence.
                if hits[i] != 1 || value != expected {
                    return Err("Required client preference differs or is duplicated; repair client".into());
                }
            }
        }
    }
    if hits.iter().any(|&n| n != 1) { return Err("Required client preferences missing; repair client".into()); }
    Ok(())
}

fn verify_profile(profile: &Path) -> Result<usize,String> {
    unlinked(profile)?;
    if !profile.is_dir() { return Err("Local client settings folder missing; repair client".into()); }
    let mut checked=0;
    for (i, entry) in fs::read_dir(profile).map_err(|e|e.to_string())?.enumerate() {
        if i >= MAX_PROFILES { return Err("Client settings directory exceeds limit".into()); }
        let entry=entry.map_err(|e|e.to_string())?;
        let name=entry.file_name();
        if !name.to_str().is_some_and(|s|s.to_ascii_lowercase().starts_with("settings")) { continue; }
        let path=entry.path();
        unlinked(&path)?;
        if !path.is_dir() { continue; }
        let prefs=path.join("prefs.ini");
        match fs::symlink_metadata(&prefs) {
            Ok(_) => {},
            Err(e) if e.kind()==std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        }
        unlinked(&prefs)?;
        if !prefs.is_file() { return Err("Client preferences not regular".into()); }
        let mut bytes=Vec::new();
        File::open(&prefs).map_err(|e|e.to_string())?.take(MAX_PREFS+1)
            .read_to_end(&mut bytes).map_err(|e|e.to_string())?;
        if bytes.len() as u64>MAX_PREFS { return Err("Client preferences exceed limit".into()); }
        validate_prefs(&bytes)?;
        checked+=1;
    }
    if checked==0 { return Err("No local client preferences found; repair client".into()); }
    Ok(checked)
}

#[cfg(windows)]
fn profile_folder(client: &Path) -> Result<String,String> {
    use std::path::{Component, Prefix};
    let mut parts=client.components();
    let letter=match parts.next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter.to_ascii_lowercase() as char,
            _ => return Err("Client must use a local drive-letter path".into()),
        },
        _ => return Err("Client must use a local drive-letter path".into()),
    };
    if parts.next()!=Some(Component::RootDir) {return Err("Client path is not absolute".into());}
    let names=parts.map(|p|match p {
        Component::Normal(s) => s.to_str().map(|s|s.to_lowercase().replace(' ',"_").replace(':',"")).ok_or("Invalid client path encoding"),
        _ => Err("Invalid client path component"),
    }).collect::<Result<Vec<_>,_>>()?;
    if names.is_empty() {return Err("Client path missing install folder".into());}
    let name=format!("{letter}_{}_127.0.0.1", names.join("_"));
    if name.len()>1024 {return Err("Client preference path exceeds limit".into());}
    Ok(name)
}

#[cfg(windows)]
fn verify_prefs(client:&Path)->Result<(),String>{
    let local=std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
        .filter(|p|p.is_absolute()).ok_or("LOCALAPPDATA unavailable")?;
    let profile=local.join("CCP").join("EVE").join(profile_folder(client)?);
    verify_profile(&profile).map(|_|())
}
#[cfg(not(windows))]
fn verify_prefs(_client:&Path)->Result<(),String>{Err("Windows client settings required".into())}

fn cache_matches(expected:&Path, actual:&Path)->Result<(),String>{
    if !actual.is_absolute() || !actual.is_dir() || !expected.is_dir() {
        return Err("CACHEFOLDER is not an existing absolute directory".into());
    }
    let a=actual.canonicalize().map_err(|_|"Cannot resolve CACHEFOLDER")?;
    let e=expected.canonicalize().map_err(|_|"Cannot resolve expected cache directory")?;
    #[cfg(windows)]
    let same=a.to_str().zip(e.to_str()).is_some_and(|(a,e)|a.to_lowercase()==e.to_lowercase());
    #[cfg(not(windows))]
    let same=a==e;
    if !same {return Err("CACHEFOLDER differs from selected offline client; prepare client again".into());}
    Ok(())
}

#[cfg(windows)]
fn verify_registry(client:&Path)->Result<(),String>{
    use std::process::{Command,Stdio};
    use std::os::windows::process::CommandExt;
    use std::time::Duration;
    use eve_server::game_clock::clock;
    let system=std::env::var_os("SystemRoot").map(PathBuf::from)
        .filter(|p|p.is_absolute()).ok_or("Windows SystemRoot unavailable")?;
    let shell=system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    unlinked(&shell)?;
    // Registry64/32 behaviour matches the 64-bit Windows preview process.
    // No key creation, registry mutation, interpolation or user script.
    const SCRIPT:&str=r#"$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; try {
$k=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\CCP\EVEONLINE',$false);
if($null -eq $k){exit 1}; try {
$t=$k.GetValueKind('CACHEFOLDER');
if($t -ne [Microsoft.Win32.RegistryValueKind]::String -and $t -ne [Microsoft.Win32.RegistryValueKind]::ExpandString){exit 1};
$v=$k.GetValue('CACHEFOLDER',$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames);
if($v -isnot [string]){exit 1};
if($t -eq [Microsoft.Win32.RegistryValueKind]::ExpandString){$v=[Environment]::ExpandEnvironmentVariables($v)};
if($v.Length -gt 16384){exit 1};
[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false); [Console]::Write($v)
} finally {$k.Dispose()}; exit 0
} catch {exit 1}"#;
    let mut child=Command::new(shell).args(["-NoLogo","-NoProfile","-NonInteractive","-Command",SCRIPT])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(0x0800_0000).spawn().map_err(|_|"CACHEFOLDER query unavailable")?;
    let pipe=child.stdout.take().ok_or("CACHEFOLDER response pipe missing")?;
    let reader=std::thread::Builder::new().name("cachefolder-read".into()).spawn(move||{
        let mut bytes=Vec::new();
        pipe.take(65537).read_to_end(&mut bytes).map(|_|bytes)
    });
    let reader=match reader {
        Ok(reader)=>reader,
        Err(_)=>{let _=child.kill();let _=child.wait();return Err("CACHEFOLDER reader unavailable".into());}
    };
    let deadline=clock::wall()+Duration::from_secs(10);
    let success=loop{
        match child.try_wait(){
            Ok(Some(status))=>break status.success(),
            Ok(None) if clock::wall()<deadline=>clock::wall_sleep(Duration::from_millis(50)),
            _=>{let _=child.kill();let _=child.wait();break false;}
        }
    };
    let bytes=reader.join().map_err(|_|"CACHEFOLDER reader failed")?.map_err(|_|"CACHEFOLDER response unavailable")?;
    if !success || bytes.is_empty() || bytes.len()>65536 {return Err("CACHEFOLDER unset or invalid; prepare client".into());}
    let text=std::str::from_utf8(&bytes).map_err(|_|"Invalid CACHEFOLDER encoding")?;
    if text.contains('\0') {return Err("Invalid CACHEFOLDER value".into());}
    cache_matches(client.parent().ok_or("Missing client cache parent")?,Path::new(text))
}
#[cfg(not(windows))]
fn verify_registry(_client:&Path)->Result<(),String>{Err("Windows cache configuration required".into())}

pub(super) fn launch(root:&Path,client:&Path)->Result<(),String>{
    // Full file and resource verification must succeed before returning the
    // launch block. No partial success or JSON is written on refusal.
    super::client_verify::verify(root,client)?;
    verify_prefs(client)?;
    verify_registry(client)?;
    println!("{LAUNCH_BLOCK}");
    Ok(())
}

pub(super) fn fixture(args:&[std::ffi::OsString])->Option<Result<(),String>>{
    match args {
        [cmd,profile] if cmd=="prefs-profile-verify-fixture"=>Some(verify_profile(Path::new(profile)).map(|_|())),
        [cmd,expected,actual] if cmd=="cache-path-verify-fixture"=>Some(cache_matches(Path::new(expected),Path::new(actual))),
        #[cfg(windows)]
        [cmd,client] if cmd=="prefs-profile-name-fixture"=>Some(profile_folder(Path::new(client)).map(|s|println!("{s}"))),
        _=>None,
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn validates_exact_prefs_without_rewriting(){
        let good=b"# synthetic\r\nbreakpadUpload=0\r\nsentry_io_dsn=http://0@127.0.0.1:9/0\r\nchatserver_disable_tls=1";
        assert!(validate_prefs(good).is_ok());
        for suffix in [&b"\r\nnetworkLogging=0"[..],&b"\r\nbreakpadUpload=0"[..],&b"\r\nhttp=x"[..]]{
            let mut bytes=good.to_vec();bytes.extend_from_slice(suffix);assert!(validate_prefs(&bytes).is_err());
        }
        assert!(validate_prefs(b"breakpadUpload=0").is_err());
    }
}
