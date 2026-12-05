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

// Before the legacy patcher or registry writer runs, refuse inputs that
// its normal preference repair cannot resolve. Missing/different required
// values are repairable, but duplicate keys and forbidden keys are not.
fn inspect_prefs(data: &[u8], strict: bool) -> Result<(), String> {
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
                if hits[i] != 1 || (strict && value != expected) {
                    return Err("Required client preference differs or is duplicated; repair client".into());
                }
            }
        }
    }
    if strict && hits.iter().any(|&n| n != 1) { return Err("Required client preferences missing; repair client".into()); }
    Ok(())
}

// Pure bounded byte transformation. Preserve unrelated lines and their
// original line endings; append missing required keys in manifest order.
// The caller owns the receipt and atomic publication, not this function.
pub(super) fn rewrite_prefs(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() as u64 > MAX_PREFS { return Err("Client preferences exceed limit".into()); }
    inspect_prefs(data, false)?;
    let mut out = Vec::with_capacity(data.len().saturating_add(256));
    let mut seen = [false; REQUIRED.len()];
    for raw in data.split_inclusive(|&b| b == b'\n') {
        let (line, eol): (&[u8], &[u8]) = if let Some(line) = raw.strip_suffix(b"\r\n") {
            (line, b"\r\n")
        } else if let Some(line) = raw.strip_suffix(b"\n") {
            (line, b"\n")
        } else { (raw, b"") };
        if let Some(eq) = line.iter().position(|&b| b == b'=') {
            if let Some(i) = REQUIRED.iter().position(|&(name, _)| name == trim_ascii(&line[..eq])) {
                seen[i] = true;
                let (name, value) = REQUIRED[i];
                if &line[eq+1..] != value {
                    out.extend_from_slice(name);
                    out.push(b'=');
                    out.extend_from_slice(value);
                    out.extend_from_slice(eol);
                    continue;
                }
            }
        }
        out.extend_from_slice(raw);
    }
    for (i, &(name, value)) in REQUIRED.iter().enumerate() {
        if seen[i] { continue; }
        if !out.is_empty() && !out.ends_with(b"\n") { out.extend_from_slice(b"\r\n"); }
        out.extend_from_slice(name);
        out.push(b'=');
        out.extend_from_slice(value);
        out.extend_from_slice(b"\r\n");
    }
    if out.len() as u64 > MAX_PREFS { return Err("Prepared preferences exceed limit".into()); }
    validate_prefs(&out)?;
    Ok(out)
}

// Restore only keys owned by the legacy receipt. An already restored key
// is accepted on retry; an unrelated external edit is preserved.
pub(super) fn restore_legacy_prefs(data:&[u8],receipt:&str)->Result<Vec<u8>,String>{
    if data.len() as u64>MAX_PREFS{return Err("Preference file exceeds limit".into());}
    let prior=super::preferences::legacy_pref_receipt(receipt).ok_or("Invalid legacy preference receipt")?;
    let mut seen=[false;3];
    let mut out=Vec::with_capacity(data.len());
    for raw in data.split_inclusive(|&b|b==b'\n'){
        let (line,eol):(&[u8],&[u8])=if let Some(v)=raw.strip_suffix(b"\r\n"){(v,b"\r\n")}else if let Some(v)=raw.strip_suffix(b"\n"){(v,b"\n")}else{(raw,b"")};
        if let Some(eq)=line.iter().position(|&b|b==b'='){
            if let Some(i)=REQUIRED.iter().position(|&(name,_)|name==trim_ascii(&line[..eq])){
                if seen[i]{return Err("Duplicate legacy-owned preference key".into());}
                seen[i]=true;
                let (name,ours)=REQUIRED[i];
                let old=prior.get(std::str::from_utf8(name).unwrap()).ok_or("Missing legacy-owned key")?.as_deref();
                let now=&line[eq+1..];
                if old==Some(now){out.extend_from_slice(raw);}
                else if now==ours{
                    if let Some(value)=old{out.extend_from_slice(name);out.push(b'=');out.extend_from_slice(value);out.extend_from_slice(eol);}
                }else{return Err("Legacy-owned preference changed externally; retain receipt".into());}
                continue;
            }
        }
        out.extend_from_slice(raw);
    }
    for (i,&(name,_)) in REQUIRED.iter().enumerate(){
        if !seen[i]&&prior.get(std::str::from_utf8(name).unwrap()).is_some_and(Option::is_some){
            return Err("Legacy-owned preference missing; retain receipt".into());
        }
    }
    if out.len() as u64>MAX_PREFS{return Err("Restored preferences exceed limit".into());}
    Ok(out)
}

pub(super) fn transform_pipe() -> Result<(), String> {
    use std::io::{self, Write};
    let mut data = Vec::new();
    io::stdin().lock().take(MAX_PREFS+1).read_to_end(&mut data).map_err(|_|"Cannot read preference input")?;
    let out = rewrite_prefs(&data)?;
    io::stdout().lock().write_all(&out).map_err(|_|"Cannot return prepared preferences".into())
}

pub(super) fn validate_prefs(data: &[u8]) -> Result<(), String> {
    inspect_prefs(data, true)
}

// For a new offline profile, validate the nearest existing parent instead
// of creating any directories during a read-only preparation plan.
fn missing_path_safe(path: &Path) -> Result<(), String> {
    for parent in path.ancestors() {
        match fs::symlink_metadata(parent) {
            Ok(_) => {
                unlinked(parent)?;
                return if parent.is_dir() { Ok(()) } else { Err("Client settings parent is not a directory".into()) };
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("No existing settings parent".into())
}

pub(super) fn inspect_profile(profile: &Path, strict: bool) -> Result<usize,String> {
    if !strict {
        match fs::symlink_metadata(profile) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                missing_path_safe(profile)?;
                return Ok(0);
            }
            Err(e) => return Err(e.to_string()),
            Ok(_) => {}
        }
    }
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
        if !path.is_dir() {
            if strict { continue; }
            return Err("Client settings entry is not a directory".into());
        }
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
        if strict { validate_prefs(&bytes)?; } else { inspect_prefs(&bytes, false)?; }
        checked+=1;
    }
    if strict && checked==0 { return Err("No local client preferences found; repair client".into()); }
    if !strict && checked==0 {
        // The legacy patcher creates this exact default when no prefs exist.
        let default = profile.join("settings");
        match fs::symlink_metadata(&default) {
            Ok(_) => {
                unlinked(&default)?;
                if !default.is_dir() { return Err("Default settings path is not a directory".into()); }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => missing_path_safe(&default)?,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(checked)
}

fn verify_profile(profile: &Path) -> Result<usize,String> {
    inspect_profile(profile, true)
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
pub(super) fn selected_profile(client:&Path)->Result<PathBuf,String>{
    let local=std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
        .filter(|p|p.is_absolute()).ok_or("LOCALAPPDATA unavailable")?;
    Ok(local.join("CCP").join("EVE").join(profile_folder(client)?))
}
#[cfg(windows)]
fn verify_prefs(client:&Path)->Result<(),String>{
    verify_profile(&selected_profile(client)?).map(|_|())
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

pub(super) fn preparation_plan(root:&Path,client:&Path)->Result<(),String>{
    super::client_verify::verify_manifest(root,client)?;
    #[cfg(windows)]
    {
        let count=inspect_profile(&selected_profile(client)?,false)?;
        println!("Native settings plan: {count} existing preference file(s); no writes. Missing required values can be repaired; forbidden or duplicate keys refuse.");
        Ok(())
    }
    #[cfg(not(windows))]
    {Err("Windows client settings required".into())}
}

pub(super) fn preparation_verify(root:&Path,client:&Path)->Result<(),String>{
    // The preceding legacy apply has already checked the full resource
    // inventory. Do not scan it a second time for the settings-only gate.
    super::client_verify::verify_manifest(root,client)?;
    verify_prefs(client)?;
    verify_registry(client)?;
    println!("Native post-prepare preferences and CACHEFOLDER verified.");
    Ok(())
}

pub(super) fn verify_launch(root:&Path,client:&Path)->Result<(),String>{
    super::client_verify::verify(root,client)?;
    verify_prefs(client)?;
    verify_registry(client)?;
    Ok(())
}

pub(super) fn launch(root:&Path,client:&Path)->Result<(),String>{
    // Full file and resource verification must succeed before returning JSON.
    verify_launch(root,client)?;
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
    #[test]
    fn plan_allows_repairable_values_but_rejects_unrepairable_keys() {
        assert!(inspect_prefs(b"",false).is_ok());
        assert!(inspect_prefs(b"breakpadUpload=1\r\nother=keep",false).is_ok());
        for data in [&b"breakpadUpload=0\nbreakpadUpload=0"[..], &b"http=x"[..], &b"networkLogging=0"[..]] {
            assert!(inspect_prefs(data,false).is_err());
        }
    }
    #[test]
    fn rewrite_preserves_unrelated_bytes_and_is_idempotent() {
        let data = b"# fixture\r\nother=\xff\nbreakpadUpload=7\r\nlast=yes";
        let expected = b"# fixture\r\nother=\xff\nbreakpadUpload=0\r\nlast=yes\r\nsentry_io_dsn=http://0@127.0.0.1:9/0\r\nchatserver_disable_tls=1\r\n";
        let out = rewrite_prefs(data).unwrap();
        assert_eq!(out, expected);
        assert_eq!(rewrite_prefs(&out).unwrap(), out);
        assert!(rewrite_prefs(b"breakpadUpload=0\nbreakpadUpload=0").is_err());
        assert!(rewrite_prefs(b"http=forbidden").is_err());
        assert!(rewrite_prefs(&vec![0; MAX_PREFS as usize+1]).is_err());
    }
    #[test]
    fn fresh_profile_plan_is_read_only() {
        let path=std::env::temp_dir().join(format!("eve-launcher-profile-plan-{}",std::process::id()));
        fs::create_dir(&path).unwrap();
        let result=(|| {
            let profile=path.join("new").join("profile");
            assert_eq!(inspect_profile(&profile,false).unwrap(),0);
            assert!(!path.join("new").exists());
            assert!(inspect_profile(&profile,true).is_err());
            fs::create_dir_all(profile.join("settings")).unwrap();
            let prefs=profile.join("settings").join("prefs.ini");
            fs::write(&prefs,b"breakpadUpload=1").unwrap();
            assert_eq!(inspect_profile(&profile,false).unwrap(),1);
            assert_eq!(fs::read(&prefs).unwrap(),b"breakpadUpload=1");
            fs::write(&prefs,b"breakpadUpload=0\nbreakpadUpload=0").unwrap();
            assert!(inspect_profile(&profile,false).is_err());
            Ok::<(),String>(())
        })();
        fs::remove_dir_all(&path).unwrap();
        result.unwrap();
    }
}
