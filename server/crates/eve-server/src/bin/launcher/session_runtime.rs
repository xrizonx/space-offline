//! One owner for the server, bot worker and client. The verified GUI preflight
//! remains mandatory. No arbitrary executable or raw shell command is accepted.
//! EOF closes the owned client, waits for cooperative bots, then stops the server.
use super::{bot_plan, server_plan, managed_paths, request_stop, unlinked, optional_path, flag};
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::{self, TryRecvError}};
use std::time::Duration;

const MAX_FRAME: usize = 32768;
const NAMES: [&str; 3] = ["client", "bot", "server"];

struct Owned {
    child: Child,
    marker: Option<PathBuf>,
    stopping: bool,
}
impl Owned {
    fn stop(&mut self) -> Result<(), String> {
        if self.stopping { return Ok(()); }
        if let Some(path) = &self.marker {
            request_stop(path)?;
        } else {
            // Only the owned game client may be terminated. Never kill a server/bot.
            if self.child.try_wait().map_err(|e| e.to_string())?.is_none() {
                self.child.kill().map_err(|e| e.to_string())?;
            }
        }
        self.stopping = true;
        Ok(())
    }
}

fn logged(root: &Path, args: &[OsString], stop: &Path, log: &Path) -> Result<Owned, String> {
    let (exe, rest) = args.split_first().ok_or("Missing executable")?;
    unlinked(Path::new(exe))?;
    super::fresh(stop)?;
    super::fresh(log)?;
    let file = OpenOptions::new().write(true).create_new(true).open(log).map_err(|e| e.to_string())?;
    let err = file.try_clone().map_err(|e| e.to_string())?;
    let mut command = Command::new(exe);
    command.args(rest).current_dir(root).stdin(Stdio::null())
        .stdout(Stdio::from(file)).stderr(Stdio::from(err));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    Ok(Owned { child: command.spawn().map_err(|_| "Owned process could not start")?,
               marker: Some(stop.to_path_buf()), stopping: false })
}

fn emit(output: &mut impl Write, event: &str, role: usize, value: i64) -> bool {
    writeln!(output, "{event} {} {value}", NAMES[role]).and_then(|_| output.flush()).is_ok()
}

fn read_frame_with_start(input: &mut impl Read, initial:bool) -> Result<Option<Vec<String>>, ()> {
    let mut size = [0_u8; 4];
    if input.read(&mut size[..1]).map_err(|_| ())? == 0 { return Ok(None); }
    input.read_exact(&mut size[1..]).map_err(|_| ())?;
    // .NET redirected input can emit one UTF-8 preamble. It is not a
    // valid frame size and is accepted only before the very first command.
    if initial && size[..3]==[0xef,0xbb,0xbf] {
        size[0]=size[3];
        input.read_exact(&mut size[1..]).map_err(|_| ())?;
    }
    let size = u32::from_le_bytes(size) as usize;
    if size == 0 || size > MAX_FRAME { return Err(()); }
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes).map_err(|_| ())?;
    let text = String::from_utf8(bytes).map_err(|_| ())?;
    let fields: Vec<_> = text.split('\0').map(str::to_owned).collect();
    if fields.len() > 5 || fields[0].is_empty() { return Err(()); }
    Ok(Some(fields))
}
#[cfg(test)]
fn read_frame(input:&mut impl Read)->Result<Option<Vec<String>>,()>{
    read_frame_with_start(input,false)
}

struct Config {
    root: PathBuf,
    dev: bool,
    control: Option<PathBuf>,
    diagnostics: Option<PathBuf>,
    fixture: bool,
    desktop_client: Option<PathBuf>,
}
impl Config {
    fn bot(&self, stop: &Path, log: &Path) -> Result<Owned, String> {
        let control = self.control.as_deref().ok_or("No bot control directory")?;
        managed_paths(&self.root, stop, log, self.dev, true)?;
        unlinked(control)?;
        if !control.join("bot-control.token").is_file() { return Err("Bot control not ready".into()); }
        logged(&self.root, &bot_plan(&self.root, control, stop, self.dev)?, stop, log)
    }
    fn client(&self, dir: &Path, credential: &str) -> Result<Owned, String> {
        if !super::client_runtime::valid_token(credential) { return Err("Invalid credential".into()); }
        let mut command = super::client_runtime::client_command(&self.root, dir, self.diagnostics.as_deref(), credential)?;
        Ok(Owned { child: command.spawn().map_err(|_| "Client could not start")?, marker: None, stopping: false })
    }
}

fn fixture_child(root: &Path, role: usize) -> Result<Owned, String> {
    let exe = std::env::current_exe().map_err(|_| "Fixture executable unavailable")?;
    if role == 0 {
        let mut command = Command::new(exe);
        command.args(["client-fixture-child", "wait"]).stdin(Stdio::null())
            .stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        return Ok(Owned { child: command.spawn().map_err(|_| "Fixture client failed")?, marker: None, stopping: false });
    }
    let stop = root.join(format!("{}.stop", NAMES[role]));
    let log = root.join(format!("{}.log", NAMES[role]));
    logged(root, &[exe.into_os_string(), "fixture-child".into(), stop.clone().into_os_string()], &stop, &log)
}

fn stop_role(children: &mut [Option<Owned>; 3], role: usize, output: &mut impl Write) -> bool {
    if let Some(child) = &mut children[role] {
        if !child.stopping {
            match child.stop() {
                Ok(()) => return emit(output, "STOP", role, 0),
                Err(_) => return emit(output, "ERROR", role, 1),
            }
        }
    }
    true
}

fn session(config: Config, server: Owned) -> Result<(), String> {
    let mut children = [None, None, Some(server)];
    let (tx, rx) = mpsc::sync_channel(8);
    let disconnected = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&disconnected);
    let reader = std::thread::Builder::new().name("session-control".into()).spawn(move || {
        let mut input = io::stdin().lock();
        let mut initial=true;
        while let Ok(Some(fields)) = read_frame_with_start(&mut input,initial) {
            initial=false;
            // Never block the pipe reader behind a flooded command queue.
            // An unexpected overflow is a protocol fault and drains the session.
            if tx.try_send(fields).is_err() { break; }
        }
        // Mark EOF before queued start commands can be accepted.
        signal.store(true, Ordering::Release);
    });
    let mut out = io::stdout().lock();
    let mut draining = reader.is_err();
    let mut next_retry = eve_server::game_clock::clock::wall();
    draining |= !emit(&mut out, "START", 2, i64::from(children[2].as_ref().unwrap().child.id()));
    loop {
        for role in 0..3 {
            if let Some(child) = &mut children[role] {
                match child.child.try_wait() {
                    Ok(Some(status)) => {
                        let code = status.code().unwrap_or(1);
                        children[role] = None;
                        draining |= !emit(&mut out, "EXIT", role, i64::from(code));
                        if role == 2 { draining = true; }
                    }
                    Ok(None) => {}
                    Err(_) => { draining = true; }
                }
            }
        }
        if children.iter().all(Option::is_none) { return Ok(()); }
        draining |= disconnected.load(Ordering::Acquire);
        // Drain on GUI loss (or failed server). One role at a time, waiting
        // for actual child exit before proceeding; marker failures retry.
        if draining {
            if let Some(role) = children.iter().position(Option::is_some) {
                let now = eve_server::game_clock::clock::wall();
                if now >= next_retry {
                    let _ = stop_role(&mut children, role, &mut out);
                    next_retry = now + Duration::from_secs(1);
                }
            }
        } else {
            match rx.try_recv() {
                Ok(fields) => {
                    if disconnected.load(Ordering::Acquire) { draining = true; continue; }
                    let strings: Vec<_> = fields.iter().map(String::as_str).collect();
                    match strings.as_slice() {
                        ["start-bot", stop, log] if children[1].is_none() && children[2].as_ref().is_some_and(|c| !c.stopping) => {
                            let result = if config.fixture { fixture_child(&config.root, 1) } else {
                                let pid = children[2].as_ref().unwrap().child.id();
                                super::windows_control::owned_cancellable(26000, pid, || disconnected.load(Ordering::Acquire)).and_then(|_| {
                                    if disconnected.load(Ordering::Acquire) { return Err("Session closing".into()); }
                                    config.bot(Path::new(stop), Path::new(log))
                                })
                            };
                            match result {
                                Ok(child) => {
                                    let pid = child.child.id();
                                    children[1] = Some(child);
                                    draining |= !emit(&mut out, "START", 1, i64::from(pid));
                                }
                                Err(_) => draining |= !emit(&mut out, "FAIL", 1, 2),
                            }
                        }
                        ["start-client", directory, credential] if children[0].is_none() && children[2].as_ref().is_some_and(|c| !c.stopping) => {
                            let result = if config.fixture { fixture_child(&config.root, 0) } else {
                                let pid = children[2].as_ref().unwrap().child.id();
                                super::windows_control::owned_cancellable(26000, pid, || disconnected.load(Ordering::Acquire)).and_then(|_| {
                                    if disconnected.load(Ordering::Acquire) { return Err("Session closing".into()); }
                                    if let Some(selected) = &config.desktop_client {
                                        if selected != Path::new(directory) || !super::client_runtime::valid_token(credential) {
                                            return Err("Invalid selected client or credential".into());
                                        }
                                        super::client_settings::verify_launch(&config.root, selected)?;
                                        if disconnected.load(Ordering::Acquire) { return Err("Session closing".into()); }
                                        super::windows_control::owned_cancellable(26000,pid,|| disconnected.load(Ordering::Acquire))?;
                                        if disconnected.load(Ordering::Acquire) { return Err("Session closing".into()); }
                                    }
                                    config.client(Path::new(directory), credential)
                                })
                            };
                            match result {
                                Ok(child) => {
                                    let pid = child.child.id();
                                    children[0] = Some(child);
                                    draining |= !emit(&mut out, "START", 0, i64::from(pid));
                                }
                                Err(_) => draining |= !emit(&mut out, "FAIL", 0, 2),
                            }
                        }
                        ["stop-client"] => draining |= !stop_role(&mut children, 0, &mut out),
                        ["stop-bot"] => draining |= !stop_role(&mut children, 1, &mut out),
                        ["stop-server"] if children[0].is_none() && children[1].is_none() =>
                            draining |= !stop_role(&mut children, 2, &mut out),
                        // A command that races with state change never starts a
                        // new process or bypasses shutdown ordering.
                        ["start-bot", ..] => draining |= !emit(&mut out, "FAIL", 1, 2),
                        ["start-client", ..] => draining |= !emit(&mut out, "FAIL", 0, 2),
                        ["stop-server"] => draining |= !emit(&mut out, "ERROR", 2, 1),
                        _ => draining = true,
                    }
                }
                Err(TryRecvError::Disconnected) => draining = true,
                Err(TryRecvError::Empty) => {}
            }
        }
        eve_server::game_clock::clock::wall_sleep(Duration::from_millis(200));
    }
}

fn desktop_paths(root: &Path, id: &str, dev: bool) -> Result<(PathBuf, PathBuf), String> {
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid desktop session identifier".into());
    }
    Ok((super::under(root,if dev {"var/windows/dev"} else {"var/windows"}).join(format!("launcher-{id}.stop")),
        super::under(root,"logs/windows").join(format!("server-{id}.log"))))
}

fn desktop_mode(mode: &str) -> Result<(bool,bool), String> {
    match mode {
        "solo" => Ok((false,false)),
        "admin" => Ok((false,true)),
        "dev" => Ok((true,true)),
        _ => Err("Unknown desktop session mode".into()),
    }
}

#[cfg(windows)]
pub(super) fn desktop_control_path(root: &Path, dev: bool) -> Result<PathBuf,String> {
    let canonical = std::fs::canonicalize(root).map_err(|e|e.to_string())?;
    let text=canonical.to_str().ok_or("Invalid control root encoding")?;
    let desktop_id=super::client_verify::sha(text.to_lowercase().as_bytes());
    let parent=eve_server::private_acl::control_root().map_err(|e|e.to_string())?;
    let mode=if dev{"dev"}else{"prod"};
    let desktop=parent.join(format!("SpaceOffline-Control-desktop-{mode}-{}",&desktop_id[..16]));
    let plain=text.strip_prefix(r"\\?\").unwrap_or(text);
    // Python used resolve().casefold(), not canonicalize() with a verbatim
    // prefix. For ASCII local paths the identity can be reproduced exactly.
    // Do not guess at Unicode casefold differences or network shares.
    if !plain.is_ascii()||plain.as_bytes().get(1)!=Some(&b':'){
        return Err("Native administration needs an ASCII local installation path to match legacy control identity".into());
    }
    let legacy_id=super::client_verify::sha(plain.to_ascii_lowercase().as_bytes());
    let legacy=parent.join(format!("SpaceOffline-Control-{mode}-{}",&legacy_id[..16]));
    let exists=|path:&Path|->Result<bool,String>{
        match std::fs::symlink_metadata(path){
            Ok(_)=>{unlinked(path)?;if !path.is_dir(){return Err("Invalid private control directory".into());}Ok(true)}
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),
            Err(e)=>Err(e.to_string()),
        }
    };
    match (exists(&legacy)?,exists(&desktop)?){
        (true,true)=>Err("Both legacy and desktop control directories exist; preserve both and resolve ownership before startup".into()),
        (false,true)=>Ok(desktop), // preserve previously created desktop state
        _=>Ok(legacy),
    }
}
#[cfg(windows)]
fn desktop_control(root:&Path,dev:bool)->Result<PathBuf,String>{
    let path=desktop_control_path(root,dev)?;
    eve_server::private_acl::prepare_dir(&path).map_err(|e|e.to_string())?;
    Ok(path)
}

#[cfg(windows)]
fn desktop_start(root: &Path, client: &Path, signup: bool, id: &str, mode: &str, portrait: Option<&Path>) -> Result<(), String> {
    let root = std::path::absolute(root).map_err(|e|e.to_string())?;
    unlinked(&root)?;
    let (dev,admin) = desktop_mode(mode)?;
    let (stop, log) = desktop_paths(&root,id,dev)?;
    // All verification precedes directory creation and any owned child.
    super::client_runtime::check_client(&root,client)?;
    super::client_verify::verify_manifest(&root,client)?;
    super::client_maintenance::closed_ports()?;
    super::bundle_verify::verify(&root,Some(client),true)?;
    super::client_maintenance::closed_ports()?;
    for rel in ["var","var/windows","logs","logs/windows","var/windows/dev"] {
        if rel == "var/windows/dev" && !dev { continue; }
        let path=super::under(&root,rel);
        match std::fs::create_dir(&path) {
            Ok(()) => {},
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists => {},
            Err(e) => return Err(e.to_string()),
        }
        unlinked(&path)?;
        if !path.is_dir() {return Err("Desktop runtime directory is not a directory".into());}
    }
    managed_paths(&root,&stop,&log,dev,false)?;
    let control = if admin { Some(desktop_control(&root,dev)?) } else { None };
    super::client_maintenance::closed_ports()?;
    let _portrait=portrait.and_then(|folder|match super::portrait_transport::start(&root,folder,&super::world(&root,dev)){
        Ok(service)=>{println!("PORTRAIT READY {}",service.pid());Some(service)},
        Err(_)=>{println!("PORTRAIT UNAVAILABLE 0");None}
    });
    super::client_maintenance::closed_ports()?;
    let args=server_plan(&root,&stop,signup,dev,control.as_deref(),None)?;
    let config=Config { root:root.clone(),dev,control,diagnostics:None,fixture:false,desktop_client:Some(client.to_path_buf()) };
    session(config,logged(&root,&args,&stop,&log)?)
}
#[cfg(not(windows))]
fn desktop_start(_root: &Path,_client: &Path,_signup:bool,_id:&str,_mode:&str,_portrait:Option<&Path>)->Result<(),String>{
    Err("Windows desktop session required".into())
}

pub(super) fn run(args: &[OsString]) -> Option<Result<(), String>> {
    let result = || -> Result<(), String> {
        match args {
            [cmd, root, stop, signup, dev, control, diagnostics, log] if cmd == "session-supervisor" => {
                let (root, stop, log) = (Path::new(root), Path::new(stop), Path::new(log));
                let dev = flag(dev)?;
                managed_paths(root, stop, log, dev, false)?;
                let control = optional_path(control);
                let diagnostics = optional_path(diagnostics);
                let args = server_plan(root, stop, flag(signup)?, dev, control, diagnostics)?;
                let config = Config { root: root.to_path_buf(), dev, control: control.map(Path::to_path_buf),
                    diagnostics: diagnostics.map(Path::to_path_buf), fixture: false, desktop_client:None };
                session(config, logged(root, &args, stop, log)?)
            }
            [cmd,root,client,signup,id] if cmd=="desktop-session" => {
                desktop_start(Path::new(root),Path::new(client),flag(signup)?,id.to_str().ok_or("Invalid desktop session identifier")?,"solo",None)
            }
            [cmd,root,client,signup,id,mode] if cmd=="desktop-session" => {
                desktop_start(Path::new(root),Path::new(client),flag(signup)?,id.to_str().ok_or("Invalid desktop session identifier")?,mode.to_str().ok_or("Invalid mode")?,None)
            }
            [cmd,root,client,signup,id,mode,portrait] if cmd=="desktop-session" => {
                desktop_start(Path::new(root),Path::new(client),flag(signup)?,id.to_str().ok_or("Invalid desktop session identifier")?,mode.to_str().ok_or("Invalid mode")?,optional_path(portrait))
            }
            [cmd, root] if cmd == "session-fixture" => {
                let root = Path::new(root);
                unlinked(root)?;
                let config = Config { root: root.to_path_buf(), dev: false, control: None, diagnostics: None, fixture: true, desktop_client:None };
                session(config, fixture_child(root, 2)?)
            }
            _ => Err("Invalid integrated session request".into()),
        }
    };
    match args.first().and_then(|x| x.to_str()) {
        Some("session-supervisor" | "session-fixture" | "desktop-session") => Some(result()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_session_paths_are_bounded_and_separate() {
        let root=Path::new("install");
        let (stop,log)=desktop_paths(root,"0123456789abcdef0123456789abcdef",false).unwrap();
        assert_eq!(stop,super::super::under(root,"var/windows/launcher-0123456789abcdef0123456789abcdef.stop"));
        assert_eq!(log,super::super::under(root,"logs/windows/server-0123456789abcdef0123456789abcdef.log"));
        assert!(desktop_paths(root,"../escape",false).is_err());
        assert_eq!(desktop_mode("solo").unwrap(),(false,false));
        assert_eq!(desktop_mode("admin").unwrap(),(false,true));
        assert_eq!(desktop_mode("dev").unwrap(),(true,true));
        assert!(desktop_mode("other").is_err());
        let (dev_stop,_) = desktop_paths(root,"0123456789abcdef0123456789abcdef",true).unwrap();
        assert_ne!(stop.parent(),dev_stop.parent());
    }
    #[test]
    fn bounded_commands_and_truncation() {
        let mut input = Vec::new();
        let message = b"start-bot\0path\0log";
        input.extend_from_slice(&(message.len() as u32).to_le_bytes());
        input.extend_from_slice(message);
        assert_eq!(read_frame(&mut input.as_slice()).unwrap().unwrap(), ["start-bot", "path", "log"]);
        assert!(read_frame(&mut &b"\xff\xff\xff\xff"[..]).is_err());
        assert!(read_frame(&mut &b"\x03\x00\x00\x00x"[..]).is_err());
        assert!(read_frame(&mut &b""[..]).unwrap().is_none());
        let mut with_bom=b"\xef\xbb\xbf".to_vec();
        with_bom.extend_from_slice(&input);
        let mut reader=with_bom.as_slice();
        assert_eq!(read_frame_with_start(&mut reader,true).unwrap().unwrap(),["start-bot","path","log"]);
        assert!(read_frame_with_start(&mut with_bom.as_slice(),false).is_err());
    }
}
