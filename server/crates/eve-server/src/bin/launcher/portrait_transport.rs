//! Own only the fixed Windows portrait adapter. No unsafe sockets or extra crates.
use std::{io::{BufRead,BufReader,Read},path::Path,process::{Child,Command,Stdio},sync::mpsc,time::Duration};
use std::os::windows::process::CommandExt;
use eve_server::game_clock::clock::{wall,wall_sleep};

pub(super) struct Transport(Child);
impl Transport { pub(super) fn pid(&self)->u32{self.0.id()} }
impl Drop for Transport {
    fn drop(&mut self){
        drop(self.0.stdin.take());
        let deadline=wall()+Duration::from_secs(12);
        loop{
            match self.0.try_wait(){
                Ok(Some(_))=>return,
                Ok(None) if wall()<deadline=>wall_sleep(Duration::from_millis(100)),
                _=>{let _=self.0.kill();let _=self.0.wait();return;}
            }
        }
    }
}
pub(super) fn start(root:&Path,folder:&Path,world:&Path)->Result<Transport,String>{
    super::unlinked(folder)?;
    if !folder.is_absolute() || !folder.is_dir(){return Err("Invalid portrait folder".into());}
    let script=super::under(root,"tools/windows/native_portrait_transport.ps1");
    super::unlinked(&script)?;
    let system=std::env::var_os("SystemRoot").map(std::path::PathBuf::from).filter(|p|p.is_absolute()).ok_or("Windows SystemRoot unavailable")?;
    let exe=std::env::current_exe().map_err(|e|e.to_string())?;
    let mut child=Transport(Command::new(system.join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .args(["-NoLogo","-NoProfile","-NonInteractive","-File"]).arg(script)
        .env("SPACE_OFFLINE_PORTRAIT_BINARY",exe)
        .env("SPACE_OFFLINE_PORTRAIT_FOLDER",folder)
        .env("SPACE_OFFLINE_PORTRAIT_BUNDLE",super::under(root,"out/content"))
        .env("SPACE_OFFLINE_PORTRAIT_WORLD",world)
        .current_dir(root).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit())
        .creation_flags(0x0800_0000).spawn().map_err(|e|e.to_string())?);
    let output=child.0.stdout.take().ok_or("Missing portrait status pipe")?;
    let (tx,rx)=mpsc::sync_channel(1);
    std::thread::Builder::new().name("portrait-ready".into()).spawn(move||{
        let mut line=String::new();
        let ok=BufReader::new(output).take(128).read_line(&mut line).is_ok() && line.trim()=="READY 8091";
        let _=tx.send(ok);
    }).map_err(|e|e.to_string())?;
    match eve_server::game_clock::clock::wall_channel_receive(&rx,Duration::from_secs(180)){
        Ok(true)=>Ok(child),
        _=>Err("Portrait scan or exclusive listener unavailable".into()),
    }
}
