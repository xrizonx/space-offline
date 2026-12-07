//! Phase 2 native launcher core: launch plans and optional owned-child supervision.
//! The existing GUI retains ACL, client preparation and listener verification.
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::fs::{self, OpenOptions};
use std::process::{Command, Stdio};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::Duration;
use std::path::{Path, PathBuf};

#[path = "launcher/portraits.rs"]
mod portrait_index;
#[path = "launcher/preferences.rs"]
mod preferences;
#[path = "launcher/windows_control.rs"]
mod windows_control;
#[path = "launcher/client_runtime.rs"]
mod client_runtime;
#[path = "launcher/portrait_http.rs"]
mod portrait_http;
#[path = "launcher/session.rs"]
mod session;
#[path = "launcher/session_runtime.rs"]
mod session_runtime;
#[path = "launcher/sha256.rs"]
mod sha256;
#[path = "launcher/md5.rs"]
mod md5;
#[path = "launcher/bundle_verify.rs"]
mod bundle_verify;
#[path = "launcher/client_verify.rs"]
mod client_verify;
#[path = "launcher/client_settings.rs"]
mod client_settings;
#[path = "launcher/client_maintenance.rs"]
mod client_maintenance;
#[path = "launcher/bytecode_extract.rs"]
mod bytecode_extract;
#[path = "launcher/semantic_taxonomy.rs"]
mod semantic_taxonomy;
#[path = "launcher/semantic_dogma.rs"]
mod semantic_dogma;
#[path = "launcher/semantic_localization.rs"]
mod semantic_localization;
#[path = "launcher/semantic_classic.rs"]
mod semantic_classic;
#[path = "launcher/semantic_bundle.rs"]
mod semantic_bundle;
#[path = "launcher/semantic_extensions.rs"]
mod semantic_extensions;
#[path = "launcher/semantic_sqlite.rs"]
mod semantic_sqlite;
#[path = "launcher/semantic_industry.rs"]
mod semantic_industry;
#[path = "launcher/semantic_catalogue.rs"]
mod semantic_catalogue;
#[path = "launcher/semantic_yaml.rs"]
mod semantic_yaml;
#[path = "launcher/semantic_pyc.rs"]
mod semantic_pyc;
#[path = "launcher/desktop.rs"]
mod desktop;
#[path = "launcher/client_patch.rs"]
mod client_patch;
#[path = "launcher/client_transaction.rs"]
mod client_transaction;
#[path = "launcher/client_pref_transaction.rs"]
mod client_pref_transaction;
#[path = "launcher/client_cache_transaction.rs"]
mod client_cache_transaction;
#[path = "launcher/desktop_maintenance.rs"]
mod desktop_maintenance;
#[cfg(windows)]
#[path = "launcher/private_snapshot.rs"]
mod private_snapshot;
#[path = "launcher/desktop_admin.rs"]
mod desktop_admin;
#[cfg(windows)]
#[path = "launcher/portrait_transport.rs"]
mod portrait_transport;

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


// Refuse redirected ancestors and existing destination files. The GUI's
// private ACL, content, and port checks still run before using this command.
fn unlinked(path: &Path) -> Result<(), String> {
    for entry in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        let meta = match fs::symlink_metadata(entry) {
            Ok(meta) => meta,
            Err(e) => return Err(format!("Cannot inspect {}: {e}", entry.display())),
        };
        #[cfg(windows)]
        let reparse = {
            use std::os::windows::fs::MetadataExt;
            meta.file_attributes() & 0x400 != 0
        };
        #[cfg(not(windows))]
        let reparse = false;
        if meta.file_type().is_symlink() || reparse {
            return Err("Linked or redirected launch path refused".into());
        }
    }
    Ok(())
}

fn fresh(path: &Path) -> Result<(), String> {
    unlinked(path.parent().ok_or("Missing destination parent")?)?;
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
        Ok(_) => Err(format!("Destination already exists: {}", path.display())),
    }
}

fn managed_paths(root: &Path, stop: &Path, log: &Path, dev: bool, bot: bool) -> Result<(), String> {
    let world_path = world(root, dev);
    let parent = world_path.parent().ok_or("Missing world parent")?;
    let prefix = if bot { "bots-" } else { "launcher-" };
    let name = stop.file_name().and_then(OsStr::to_str).ok_or("Invalid stop marker name")?;
    let id = name.strip_prefix(prefix).and_then(|s| s.strip_suffix(".stop"))
        .ok_or("Invalid stop marker name")?;
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) ||
        stop.parent() != Some(parent) {
        return Err("Stop marker is not in the selected world directory".into());
    }
    let log_name = format!("{}{id}.log", if bot { "bots-" } else { "server-" });
    if log != under(root, "logs/windows").join(log_name) {
        return Err("Log path is not the managed session log".into());
    }
    fresh(stop)?;
    fresh(log)?;
    Ok(())
}

fn request_stop(stop: &Path) -> Result<(), String> {
    unlinked(stop.parent().ok_or("Missing stop marker parent")?)?;
    match OpenOptions::new().write(true).create_new(true).open(stop) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            unlinked(stop)?;
            if stop.is_file() { Ok(()) } else { Err("Stop marker is not a regular file".into()) }
        }
        Err(e) => Err(e.to_string()),
    }
}

// Only the actual spawned child handle is observed. Never kill a process by
// name or PID. Closing the control pipe requests the normal stop-file path.
fn supervise(root: &Path, args: &[OsString], stop: &Path, log: &Path) -> Result<i32, String> {
    let (exe, argv) = args.split_first().ok_or("Missing executable")?;
    unlinked(Path::new(exe))?;
    fresh(stop)?;
    fresh(log)?;
    let file = OpenOptions::new().write(true).create_new(true).open(log).map_err(|e| e.to_string())?;
    let stderr = file.try_clone().map_err(|e| e.to_string())?;
    let mut command = Command::new(exe);
    command.args(argv).current_dir(root).stdin(Stdio::null())
        .stdout(Stdio::from(file)).stderr(Stdio::from(stderr));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn().map_err(|e| format!("Child start failed: {e}"))?;
    let requested = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&requested);
    // Any byte or EOF is a cooperative stop request. No arbitrary commands.
    let reader = std::thread::Builder::new().name("launcher-control".into()).spawn(move || {
        let _ = io::stdin().lock().read(&mut [0_u8; 1]);
        signal.store(true, Ordering::Release);
    });
    if reader.is_err() { requested.store(true, Ordering::Release); }
    {
        let mut output = io::stdout().lock();
        if writeln!(output, "PID {}", child.id()).and_then(|_| output.flush()).is_err() {
            requested.store(true, Ordering::Release);
        }
    }
    let mut marked = false;
    let mut status_warned = false;
    let mut stop_warned = false;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.code().unwrap_or(1)),
            Ok(None) => {}
            Err(_) => {
                requested.store(true, Ordering::Release);
                if !status_warned {
                    eprintln!("Child status unavailable; requesting cooperative stop");
                    status_warned = true;
                }
            }
        }
        if requested.load(Ordering::Acquire) && !marked {
            match request_stop(stop) {
                Ok(()) => marked = true,
                Err(e) => {
                    if !stop_warned { eprintln!("Cooperative stop marker failed; retrying: {e}"); stop_warned = true; }
                }
            }
        }
        eve_server::game_clock::clock::wall_sleep(Duration::from_millis(250));
    }
}

fn supervision(args: &[OsString]) -> Option<Result<i32, String>> {
    let run = || -> Result<i32, String> {
        match args {
            [cmd, root, stop, signup, dev, control, diag, log] if cmd == "supervise-server" => {
                let (root, stop, log) = (Path::new(root), Path::new(stop), Path::new(log));
                let dev = flag(dev)?;
                managed_paths(root, stop, log, dev, false)?;
                let plan = server_plan(root, stop, flag(signup)?, dev, optional_path(control), optional_path(diag))?;
                supervise(root, &plan, stop, log)
            }
            [cmd, root, control, stop, dev, log] if cmd == "supervise-bot" => {
                let (root, stop, log) = (Path::new(root), Path::new(stop), Path::new(log));
                let dev = flag(dev)?;
                managed_paths(root, stop, log, dev, true)?;
                let plan = bot_plan(root, Path::new(control), stop, dev)?;
                supervise(root, &plan, stop, log)
            }
            // A bounded self-fixture for native package tests. No world or
            // server executable is used; this cannot run arbitrary commands.
            [cmd, root] if cmd == "supervise-fixture" => {
                let root = Path::new(root);
                let stop = root.join("fixture.stop");
                let log = root.join("fixture.log");
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                supervise(root, &[exe.into_os_string(), "fixture-child".into(), stop.clone().into_os_string()], &stop, &log)
            }
            [cmd, stop] if cmd == "fixture-child" => {
                println!("fixture-start");
                for _ in 0..80 {
                    if Path::new(stop).is_file() {
                        eprintln!("fixture-stop");
                        return Ok(7);
                    }
                    eve_server::game_clock::clock::wall_sleep(Duration::from_millis(100));
                }
                Err("Fixture timed out waiting for cooperative stop".into())
            }
            _ => Err("Invalid supervision command or argument count".into()),
        }
    };
    match args.first().and_then(|v| v.to_str()) {
        Some("supervise-server" | "supervise-bot" | "supervise-fixture" | "fixture-child") => Some(run()),
        _ => None,
    }
}

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [cmd, root] = args.as_slice() {
        if cmd == "desktop-gui" || cmd == "desktop-gui-smoke" {
            return desktop::run(Path::new(root), cmd == "desktop-gui-smoke");
        }
    }
    if let [cmd, root, bundle, world] = args.as_slice() {
        if cmd == "portrait-roster-worker" {
            return portrait_http::serve_roster(Path::new(root),Path::new(bundle),Path::new(world));
        }
        if cmd == "portrait-summary" {
            return portrait_index::summary(Path::new(root), Path::new(bundle), Path::new(world));
        }
        if cmd == "portrait-index" {
            return portrait_index::run(Path::new(root), Path::new(bundle), Path::new(world));
        }
        if cmd == "portrait-http-fixture" {
            return portrait_http::fixture(Path::new(root), Path::new(bundle), Path::new(world));
        }
    }
    if let [cmd, root] = args.as_slice() {
        if cmd == "portrait-worker" { return portrait_http::serve_pipe(Path::new(root)); }
    }
    if args.first().is_some_and(|arg| arg == "shutdown-next") { return session::run(&args[1..]); }
    if let [cmd, root] = args.as_slice() {
        if cmd == "bundle-verify" { return bundle_verify::run(Path::new(root)); }
    }
    if let [cmd, root, client] = args.as_slice() {
        if cmd == "bundle-verify-client" || cmd == "bundle-verify-sources" {
            return bundle_verify::run_client(Path::new(root),Path::new(client),cmd=="bundle-verify-client");
        }
    }
    if let [cmd, root, client] = args.as_slice() {
        if cmd == "client-verify" { return client_verify::run(Path::new(root),Path::new(client)); }
        if cmd == "client-launch-verify" { return client_settings::launch(Path::new(root),Path::new(client)); }
        if cmd == "client-settings-plan" { return client_settings::preparation_plan(Path::new(root),Path::new(client)); }
        if cmd == "client-settings-verify" { return client_settings::preparation_verify(Path::new(root),Path::new(client)); }
        if cmd == "client-maintenance-plan" { return client_maintenance::plan(Path::new(root),Path::new(client)); }
        if cmd == "client-stock-plan" { return client_patch::stock_plan(Path::new(root),Path::new(client)); }
        if cmd == "native-content-coverage" {
            return semantic_bundle::audit(Path::new(root),Path::new(client));
        }
        if cmd == "native-conversion-check" {
            let root=Path::new(root);let client=Path::new(client);
            client_maintenance::closed_ports()?;
            client_settings::verify_launch(root,client)?;
            bundle_verify::verify(root,Some(client),true)?;
            println!("PASS: existing prepared client, settings and complete listed runtime bundle verified. Use Launch-Native.cmd at this same root. This does not qualify stock preparation, live play or fresh native extraction.");
            return Ok(());
        }
        if cmd == "client-patch-plan" { return client_patch::plan(Path::new(root),Path::new(client)); }
    }
    if let [cmd, source, stage] = args.as_slice() {
        if cmd == "bytecode-unpack-fixture" { return bytecode_extract::fixture(Path::new(source),Path::new(stage)); }
    }
    if let [cmd, root, client, stage] = args.as_slice() {
        if cmd == "bytecode-unpack" { return bytecode_extract::run(Path::new(root),Path::new(client),Path::new(stage)); }
    }
    if let [cmd, root, client, confirm] = args.as_slice() {
        if cmd == "semantic-localization" {
            return semantic_localization::run(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-dogma" {
            return semantic_dogma::run(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-types" {
            return semantic_taxonomy::run_types(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-skills" {
            return semantic_taxonomy::run_skills(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-classic-more" {
            return semantic_classic::run_more(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-catalogue" {
            return semantic_catalogue::run(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-industry" {
            return semantic_industry::run(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-extensions" {
            return semantic_extensions::run(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-builtins" {
            return semantic_bundle::run(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-npc-stations" {
            return semantic_catalogue::run_npc_stations(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-dungeon-geometry" {
            return semantic_catalogue::run_dungeons(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-dungeon-resources" {
            return semantic_classic::run_dungeon_resources(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-belts" {
            return semantic_classic::run_belts(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-planets" {
            return semantic_taxonomy::run_planets(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-universe" {
            return semantic_classic::run_universe(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-classic" {
            return semantic_classic::run(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-localized" {
            return semantic_taxonomy::run_localized(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "semantic-taxonomy" {
            return semantic_taxonomy::run(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid stage ID")?);
        }
        if cmd == "client-cache-apply" || cmd == "client-cache-restore" {
            return client_cache_transaction::run(Path::new(root),Path::new(client),cmd=="client-cache-restore",confirm.to_str().ok_or("Invalid confirmation")?);
        }
        if cmd == "client-prefs-apply" || cmd == "client-prefs-restore" {
            return client_pref_transaction::run(Path::new(root),Path::new(client),cmd=="client-prefs-restore",confirm.to_str().ok_or("Invalid confirmation")?);
        }
        if cmd == "client-apply-files" {
            return client_transaction::apply(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid confirmation")?);
        }
        if cmd == "client-patch-generate" {
            return client_patch::output(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid pinned file")?);
        }
        if cmd == "client-restore-files" {
            return client_maintenance::restore_files(Path::new(root),Path::new(client),confirm.to_str().ok_or("Invalid confirmation")?);
        }
    }
    if let [cmd, path, name, slot, raw, expected] = args.as_slice() {
        if cmd == "archive-fixture" {
            return client_verify::fixture(Path::new(path),name.to_str().ok_or("Invalid fixture name")?,
                slot.to_str().and_then(|v|v.parse().ok()).ok_or("Invalid slot")?,
                raw.to_str().ok_or("Invalid raw hash")?,expected.to_str().ok_or("Invalid canonical hash")?);
        }
    }
    if args.len() == 1 && args[0] == "client-prefs-transform" { return client_settings::transform_pipe(); }
    if let Some(result) = client_settings::fixture(&args) { return result; }
    #[cfg(windows)]
    if let Some(result) = private_snapshot::run(&args) { return result; }
    if let Some(result) = desktop_maintenance::run(&args) { return result; }
    if let Some(result) = desktop_admin::run(&args) { return result; }
    if let Some(result) = session_runtime::run(&args) { return result; }
    if let Some(result) = preferences::run(&args) { return result; }
    if let Some(result) = windows_control::run(&args) { return result; }
    if let Some(result) = client_runtime::run(&args) { std::process::exit(result?); }
    if let Some(result) = supervision(&args) {
        std::process::exit(result?);
    }
    if args.len() == 1 && args[0] == "--help" {
        println!("eve-launcher core protocol 2 (command planner and cooperative supervisor)");
        println!("server-plan ROOT STOP SIGNUP DEV CONTROL_OR_EMPTY DIAGNOSTICS_OR_EMPTY");
        println!("bot-plan ROOT CONTROL STOP DEV");
        println!("supervise-server ROOT STOP SIGNUP DEV CONTROL_OR_EMPTY DIAGNOSTICS_OR_EMPTY LOG");
        println!("supervise-bot ROOT CONTROL STOP DEV LOG");
        println!("portrait-index ROOT BUNDLE STOPPED_WORLD");
        println!("prefs-read ROOT client|portrait");
        println!("prefs-write ROOT client|portrait FOLDER ENABLED");
        println!("prepare-private DIRECTORY");
        println!("listener-owned PORT PID");
        println!("listeners-owned PID ADMIN (verify required local listeners)");
        println!("server-ready ROOT PID ADMIN");
        println!("bundle-verify ROOT (read-only pinned bundle integrity)");
        println!("client-verify ROOT OFFLINE_CLIENT (read-only files, backups and resources)");
        println!("client-launch-verify ROOT OFFLINE_CLIENT (complete read-only verification and launch JSON)");
        println!("client-settings-plan ROOT OFFLINE_CLIENT (read-only preference preflight)");
        println!("client-settings-verify ROOT OFFLINE_CLIENT (read-only preference and cache gate)");
        println!("client-prefs-transform (bounded preference bytes on stdin/stdout; no file writes)");
        println!("client-maintenance-plan ROOT OFFLINE_CLIENT (read-only file and backup states)");
        println!("client-patch-plan ROOT OFFLINE_CLIENT (in-memory pinned binary generation; no writes)");
        println!("client-patch-generate ROOT OFFLINE_CLIENT REL (pinned generated bytes on stdout)");
        println!("portrait-summary ROOT BUNDLE STOPPED_WORLD (bounded counts only)");
        println!("bytecode-unpack ROOT OFFLINE_CLIENT FRESH_STAGE (inert pinned local data)");
        println!("client-restore-files ROOT OFFLINE_CLIENT confirm-closed-and-copy-write (original files only)");
        println!("bundle-verify-client ROOT OFFLINE_CLIENT (full bundle and client source verification)");
        println!("bundle-verify-sources ROOT OFFLINE_CLIENT (source provenance only)");
        println!("supervise-client ROOT OFFLINE_CLIENT DIAGNOSTICS_OR_EMPTY (credential via stdin)");
        println!("log-tail PATH LIMIT");
        println!("shutdown-next CLIENT BOTS BOTS_STOPPING SERVER SERVER_STOPPING PORTRAITS");
        println!("session-supervisor ROOT STOP SIGNUP DEV CONTROL_OR_EMPTY DIAGNOSTICS_OR_EMPTY LOG");
        println!("portrait-http-fixture ROOT BUNDLE STOPPED_WORLD (HTTP request on stdin)");
        println!("portrait-worker ROOT (private framed index and requests on stdin)");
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
    fn managed_paths_keep_markers_in_selected_world() {
        let root = Path::new("install");
        let id = "0123456789abcdef0123456789abcdef";
        let bad = under(root, "var/windows").join(format!("launcher-{id}.stop"));
        let log = under(root, "logs/windows").join(format!("server-{id}.log"));
        assert!(managed_paths(root, &bad, &log, true, false).is_err());
        assert!(managed_paths(root, &bad, &log, false, true).is_err());
        assert!(managed_paths(root, &bad, Path::new("wrong.log"), false, false).is_err());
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
