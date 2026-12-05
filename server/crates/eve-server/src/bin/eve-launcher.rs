//! Phase 1 native launcher core: read-only launch plans, with the existing
//! GUI retaining process ownership, ACL verification and client preparation.
use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const HOST: &str = "127.0.0.1";
const GAME: &str = "127.0.0.1:26000";
const ADMIN: &str = "127.0.0.1:8090";
const BIN: &str = "out/windows-build/x86_64-pc-windows-msvc/release";

// Join each component: Windows paths must match Python's pathlib exactly.
fn under(root: &Path, relative: &str) -> PathBuf {
    relative.split('/').fold(root.to_path_buf(), |path, part| path.join(part))
}

fn pair(args: &mut Vec<OsString>, flag: &str, value: impl Into<OsString>) {
    args.push(flag.into());
    args.push(value.into());
}

fn nonempty(path: &Path, field: &str) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        Err(format!("{field} must not be empty"))
    } else {
        Ok(())
    }
}

fn world(root: &Path, dev: bool) -> PathBuf {
    under(root, if dev { "var/windows/dev/world.dat" } else { "var/windows/world.dat" })
}

fn server_plan(root: &Path, stop: &Path, signup: bool, dev: bool,
               control: Option<&Path>, diagnostics: Option<&Path>) -> Result<Vec<OsString>, String> {
    nonempty(root, "root")?;
    nonempty(stop, "stop marker")?;
    if dev && control.is_none() {
        return Err("Developer mode requires private controls and a separate world".into());
    }
    if let Some(p) = control { nonempty(p, "control directory")?; }
    if let Some(p) = diagnostics { nonempty(p, "diagnostic directory")?; }
    let world = world(root, dev);
    let mut args = vec![under(root, BIN).join("eve-offline-server.exe").into_os_string()];
    pair(&mut args, "--world", world.clone().into_os_string());
    pair(&mut args, "--content", under(root, "out/content").into_os_string());
    pair(&mut args, "--authored", root.join("content").into_os_string());
    args.extend(["--world-accounts", "--chat", "--gateway"].map(OsString::from));
    pair(&mut args, "--gateway-addr", HOST);
    pair(&mut args, "--bind", format!("{GAME},signup={}", if signup { "on" } else { "off" }));
    pair(&mut args, "--stop-file", stop.as_os_str());
    pair(&mut args, "--status", world.parent().ok_or("Missing world parent")?.join("status.tsv").into_os_string());
    if dev { args.push("--dev".into()); }
    else if signup { args.push("--first-local-admin".into()); }
    if let Some(control) = control {
        pair(&mut args, "--bot-control", control.as_os_str());
        pair(&mut args, "--admin", ADMIN);
    }
    if let Some(diagnostics) = diagnostics {
        pair(&mut args, "--capture", diagnostics.join("capture").into_os_string());
    }
    Ok(args)
}

fn bot_plan(root: &Path, control: &Path, stop: &Path, dev: bool) -> Result<Vec<OsString>, String> {
    nonempty(root, "root")?;
    nonempty(control, "control directory")?;
    nonempty(stop, "stop marker")?;
    let mut args = vec![under(root, BIN).join("eve-bots.exe").into_os_string()];
    pair(&mut args, "--connect", GAME);
    pair(&mut args, "--content", under(root, "out/content").into_os_string());
    pair(&mut args, "--control", control.as_os_str());
    pair(&mut args, "--stop-file", stop.as_os_str());
    if !dev {
        args.extend(["--closed", "--login-rate", "1", "--max-online", "20"].map(OsString::from));
    }
    Ok(args)
}

fn flag(value: &OsStr) -> Result<bool, String> {
    match value.to_str() {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => Err("Boolean argument must be 0 or 1".into()),
    }
}

fn optional_path(value: &OsStr) -> Option<&Path> {
    (!value.is_empty()).then(|| Path::new(value))
}

fn plan(args: &[OsString]) -> Result<Vec<OsString>, String> {
    match args {
        [cmd, root, stop, signup, dev, control, diagnostics] if cmd == "server-plan" =>
            server_plan(Path::new(root), Path::new(stop), flag(signup)?, flag(dev)?,
                        optional_path(control), optional_path(diagnostics)),
        [cmd, root, control, stop, dev] if cmd == "bot-plan" =>
            bot_plan(Path::new(root), Path::new(control), Path::new(stop), flag(dev)?),
        _ => Err("Invalid launcher core command or argument count; see --help".into()),
    }
}

// UTF-8, NUL-delimited, trailing NUL; never a shell command.
fn encode(args: &[OsString]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for arg in args {
        let value = arg.to_str().ok_or("Argument is not valid Unicode")?;
        if value.is_empty() || value.as_bytes().contains(&0) {
            return Err("Empty or invalid command argument".into());
        }
        if out.len().saturating_add(value.len()).saturating_add(1) > 128 * 1024 {
            return Err("Launcher command plan exceeds output limit".into());
        }
        out.extend_from_slice(value.as_bytes());
        out.push(0);
    }
    Ok(out)
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--help" {
        println!("eve-launcher core protocol 1 (read-only command planner)");
        println!("server-plan ROOT STOP SIGNUP DEV CONTROL_OR_EMPTY DIAGNOSTICS_OR_EMPTY");
        println!("bot-plan ROOT CONTROL STOP DEV");
        return Ok(());
    }
    let output = encode(&plan(&args)?)?;
    io::stdout().lock().write_all(&output).map_err(|e| e.to_string())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Launcher core refused: {error}");
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value<'a>(args: &'a [OsString], flag: &str) -> &'a OsStr {
        let pos = args.iter().position(|v| v == flag).unwrap();
        args[pos + 1].as_os_str()
    }
    fn has(args: &[OsString], flag: &str) -> bool {
        args.iter().any(|v| v == flag)
    }
    #[test]
    fn server_modes_preserve_locality_and_world_separation() {
        let root = Path::new("install with spaces");
        let stop = Path::new("graceful.stop");
        let private = Path::new("private control");
        let diag = Path::new("private diagnostics");
        for signup in [false, true] {
            for dev in [false, true] {
                for control in [None, Some(private)] {
                    for diagnostics in [None, Some(diag)] {
                        let result = server_plan(root, stop, signup, dev, control, diagnostics);
                        if dev && control.is_none() {
                            assert!(result.is_err());
                            continue;
                        }
                        let args = result.unwrap();
                        assert_eq!(value(&args, "--world"), world(root, dev).as_os_str());
                        assert_eq!(value(&args, "--gateway-addr"), HOST);
                        assert_eq!(value(&args, "--bind"), if signup { "127.0.0.1:26000,signup=on" } else { "127.0.0.1:26000,signup=off" });
                        assert_eq!(value(&args, "--stop-file"), stop.as_os_str());
                        assert_eq!(has(&args, "--dev"), dev);
                        assert_eq!(has(&args, "--first-local-admin"), signup && !dev);
                        assert_eq!(has(&args, "--bot-control"), control.is_some());
                        assert_eq!(has(&args, "--capture"), diagnostics.is_some());
                        if control.is_some() { assert_eq!(value(&args, "--admin"), ADMIN); }
                        if diagnostics.is_some() { assert_eq!(value(&args, "--capture"), diag.join("capture").as_os_str()); }
                    }
                }
            }
        }
    }
    #[test]
    fn worker_policy_and_unicode_paths() {
        let root = Path::new("installation 雪");
        let control = Path::new("private folder");
        let stop = Path::new("worker.stop");
        for dev in [false, true] {
            let args = bot_plan(root, control, stop, dev).unwrap();
            assert_eq!(value(&args, "--connect"), GAME);
            assert_eq!(value(&args, "--control"), control.as_os_str());
            assert_eq!(has(&args, "--closed"), !dev);
            assert!(!has(&args, "--bootstrap"));
            if !dev {
                assert_eq!(value(&args, "--login-rate"), "1");
                assert_eq!(value(&args, "--max-online"), "20");
            }
            let bytes = encode(&args).unwrap();
            assert_eq!(bytes.last(), Some(&0));
            assert_eq!(std::str::from_utf8(&bytes).unwrap().split_terminator('\0').count(), args.len());
        }
    }
    #[test]
    fn malformed_requests_fail_without_a_plan() {
        assert!(plan(&["server-plan".into()]).is_err());
        assert!(flag(OsStr::new("true")).is_err());
        assert!(server_plan(Path::new(""), Path::new("stop"), false, false, None, None).is_err());
        assert!(bot_plan(Path::new("root"), Path::new(""), Path::new("stop"), false).is_err());
        assert!(encode(&["a\0b".into()]).is_err());
    }
}
