//! Owned native client supervision; the legacy GUI still verifies the
//! client archive, resource manifest and server listener before launch.
//! No credential in the supervisor argv, stdout, stderr or preferences.
use super::{under, unlinked};
use std::ffi::OsString;
use std::io::{self, Read, Write, Seek, SeekFrom};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::Duration;

const FLAGS: [&str; 2] = ["/noCrashReportUpload", "/resfileserver=http://127.0.0.1:9/"];
const ENV: [(&str, &str); 5] = [
    ("HTTP_PROXY", "http://127.0.0.1:9"),
    ("HTTPS_PROXY", "http://127.0.0.1:9"),
    ("NO_PROXY", "127.0.0.1,localhost,127.0.0.1"),
    ("EVE_PUBLIC_GATEWAY_ADDRESS", "127.0.0.1:8443"),
    ("EVE_CLIENT_SENTRY_DSN", "http://0@127.0.0.1:9/0"),
];

pub(super) fn valid_token(token: &str) -> bool {
    let Some((user, password)) = token.split_once(':') else { return false };
    (3..=24).contains(&user.len()) && user.trim() == user && !user.contains("  ")
        && user.bytes().all(|b| b.is_ascii_alphanumeric() || b" _'-".contains(&b))
        && (8..=256).contains(&password.chars().count())
        && !password.chars().any(|c| c.is_whitespace() || c < '\u{20}' || c == '=')
        && password.to_lowercase() != user.to_lowercase()
        && !["offline", "dev", "token", "a-token", "probe-123"].contains(&password.to_lowercase().as_str())
}

// Framed secret read: a bounded UTF-8 token followed by the control channel.
fn token(input: &mut impl Read) -> Result<String, String> {
    let mut length = [0_u8; 4];
    input.read_exact(&mut length).map_err(|_| "Client credential pipe closed")?;
    let length = u32::from_le_bytes(length) as usize;
    if !(1..=2048).contains(&length) { return Err("Invalid client credential frame".into()); }
    let mut bytes = vec![0_u8; length];
    input.read_exact(&mut bytes).map_err(|_| "Incomplete client credential frame")?;
    let value = String::from_utf8(bytes).map_err(|_| "Invalid client credential encoding")?;
    if !valid_token(&value) { return Err("Client credential rejected".into()); }
    Ok(value)
}

pub(super) fn check_client(root: &Path, client: &Path) -> Result<(), String> {
    unlinked(root)?;
    unlinked(client)?;
    if !client.is_absolute() || !client.file_name().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case("tq-offline")) {
        return Err("Select a separate tq-offline client".into());
    }
    let root = root.canonicalize().map_err(|_| "Invalid install root")?;
    let client = client.canonicalize().map_err(|_| "Invalid client root")?;
    if client.starts_with(&root) { return Err("Client must be outside server directory".into()); }
    let exe = under(&client, "bin64/exefile.exe");
    unlinked(&exe)?;
    if !exe.is_file() { return Err("Offline client executable missing".into()); }
    let resources = client.parent().ok_or("Missing client parent")?.join("ResFiles");
    unlinked(&resources)?;
    if !resources.is_dir() { return Err("Local resource directory missing".into()); }
    let ini = client.join("start.ini");
    unlinked(&ini)?;
    let mut data = String::new();
    std::fs::File::open(ini).map_err(|_| "Missing client start.ini")?.take(65537)
        .read_to_string(&mut data).map_err(|_| "Invalid client start.ini")?;
    if data.len() > 65536 { return Err("Client start.ini exceeds limit".into()); }
    let builds: Vec<_> = data.trim_start_matches('\u{feff}').lines().filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        key.trim().eq_ignore_ascii_case("build").then_some(value.trim())
    }).collect();
    if builds != ["3720952"] { return Err("Pinned client build mismatch".into()); }
    Ok(())
}

pub(super) fn client_command(root: &Path, client: &Path, diag: Option<&Path>, credential: &str) -> Result<Command, String> {
    check_client(root, client)?;
    let mut command = Command::new(under(client, "bin64/exefile.exe"));
    command.current_dir(client).arg("/server:127.0.0.1").arg(format!("/ssoToken={credential}"))
        .args(FLAGS).envs(ENV).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(diag) = diag {
        let path = diag.join("client");
        unlinked(&path)?;
        let text = path.to_str().ok_or("Invalid diagnostic path")?;
        if !path.is_dir() || text.contains('=') { return Err("Invalid diagnostic directory".into()); }
        command.arg(format!("/fileLogDirectory={text}"));
    }
    Ok(command)
}

// Only our client handle may be terminated. A normal user-initiated client
// exit propagates its actual code. EOF or a control byte is the same
// listener-loss safety action as the Python launcher, never a server kill.
fn supervise(mut command: Command) -> Result<i32, String> {
    let mut child = command.spawn().map_err(|_| "Offline client could not start")?;
    let stop = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&stop);
    let worker = std::thread::Builder::new().name("client-control".into()).spawn(move || {
        let _ = io::stdin().lock().read(&mut [0_u8; 1]);
        signal.store(true, Ordering::Release);
    });
    if worker.is_err() { stop.store(true, Ordering::Release); }
    {
        let mut out = io::stdout().lock();
        if writeln!(out, "PID {}", child.id()).and_then(|_| out.flush()).is_err() {
            stop.store(true, Ordering::Release);
        }
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.code().unwrap_or(1)),
            Ok(None) => {}
            Err(_) => stop.store(true, Ordering::Release),
        }
        if stop.load(Ordering::Acquire) {
            let _ = child.kill();
            // Do not release ownership if a termination request fails.
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status.code().unwrap_or(1)),
                _ => {}
            }
        }
        eve_server::game_clock::clock::wall_sleep(Duration::from_millis(250));
    }
}

// Bounded native log reader for the eventual standalone graphical runtime.
// The existing GUI retains its efficient in-process reader to avoid spawning
// a native executable on each log refresh.
fn tail(path: &Path, limit: usize) -> Result<(), String> {
    if !(1..=65536).contains(&limit) { return Err("Invalid log tail limit".into()); }
    unlinked(path)?;
    if !path.is_file() { return Err("Not a regular log file".into()); }
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(limit as u64))).map_err(|e| e.to_string())?;
    let mut bytes = Vec::with_capacity(limit);
    file.take(limit as u64).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    io::stdout().lock().write_all(&bytes).map_err(|e| e.to_string())
}

pub(super) fn run(args: &[OsString]) -> Option<Result<i32, String>> {
    let result = || -> Result<i32, String> {
        match args {
            [cmd, root, client, diag] if cmd == "supervise-client" => {
                let credential = token(&mut io::stdin().lock())?;
                let command = client_command(Path::new(root), Path::new(client), super::optional_path(diag), &credential)?;
                drop(credential);
                supervise(command)
            }
            // Bounded process fixtures never launch a game or use credentials.
            [cmd, mode] if cmd == "client-supervisor-fixture" && (mode == "normal" || mode == "wait") => {
                let mut command = Command::new(std::env::current_exe().map_err(|_| "Fixture executable unavailable")?);
                command.arg("client-fixture-child").arg(mode).stdin(Stdio::null())
                    .stdout(Stdio::null()).stderr(Stdio::null());
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    command.creation_flags(0x0800_0000);
                }
                supervise(command)
            }
            [cmd, mode] if cmd == "client-fixture-child" && mode == "normal" => {
                eve_server::game_clock::clock::wall_sleep(Duration::from_millis(500)); Ok(9)
            }
            [cmd, mode] if cmd == "client-fixture-child" && mode == "wait" => {
                eve_server::game_clock::clock::wall_sleep(Duration::from_secs(8)); Ok(9)
            }
            [cmd, path, limit] if cmd == "log-tail" => {
                tail(Path::new(path), limit.to_str().and_then(|s| s.parse().ok()).ok_or("Invalid log tail limit")?)?;
                Ok(0)
            }
            _ => Err("Invalid client runtime command".into()),
        }
    };
    match args.first().and_then(|v| v.to_str()) {
        Some("supervise-client" | "client-supervisor-fixture" | "client-fixture-child" | "log-tail") => Some(result()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credential_frame_refuses_bad_inputs_without_echo() {
        let value = b"Test Pilot:example123";
        let mut input = (value.len() as u32).to_le_bytes().to_vec();
        input.extend_from_slice(value);
        assert_eq!(token(&mut input.as_slice()).unwrap(), "Test Pilot:example123");
        assert!(token(&mut [0xff_u8; 4].as_slice()).is_err());
        assert!(!valid_token("Test Pilot:bad pass"));
        assert!(!valid_token("Test Pilot:offline"));
        assert!(!valid_token("Test Pilot:1234567="));
        assert!(valid_token("Test Pilot:1234567雪"));
    }
}
