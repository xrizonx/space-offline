//! Stopped private-control backup/restore. Confidential bytes and their
//! hashes stay inside ACL-verified local profile directories. World accounts
//! live in world.dat; transient control links are regenerated on startup.
use super::{unlinked,fresh,bundle_verify::digest};
use eve_server::private_acl;
use std::{fs::{self,File,OpenOptions},io::{Read,Write},path::{Path,PathBuf}};
const NAMES:[&str;3]=["accounts.tsv","bots.tsv","admin.token"];
const CAP:u64=64*1024*1024;
fn valid_id(s:&str)->bool{s.len()==32&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn hash(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn exists(p:&Path)->Result<bool,String>{
    match fs::symlink_metadata(p){Ok(_)=>{unlinked(p)?;Ok(true)},Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),Err(_)=>Err("Cannot inspect private snapshot path".into())}
}
fn acl<T>(r:std::io::Result<T>)->Result<T,String>{r.map_err(|_|"Private snapshot ACL/lease check refused".into())}
fn file_hash(dir:&Path,name:&str)->Result<Option<String>,String>{
    let path=dir.join(name);
    if !exists(&path)?{return Ok(None);}
    acl(private_acl::verify_file(&path))?;
    if !path.is_file()||path.metadata().map_err(|_|"Private file metadata unavailable")?.len()>CAP{return Err("Private file is invalid or exceeds limit".into());}
    digest(dir,name).map(Some).map_err(|_|"Private file hash failed".into())
}
fn copy(src:&Path,dst:&Path,name:&str,expected:&str)->Result<(),String>{
    if file_hash(src,name)?.as_deref()!=Some(expected){return Err("Private source changed".into());}
    let to=dst.join(name);
    fresh(&to).map_err(|_|"Private destination occupied")?;
    acl(private_acl::create_maintenance_file(&to))?;
    let mut input=File::open(src.join(name)).map_err(|_|"Private source unavailable")?.take(CAP+1);
    let mut output=OpenOptions::new().write(true).open(&to).map_err(|_|"Private destination unavailable")?;
    let n=std::io::copy(&mut input,&mut output).map_err(|_|"Private copy interrupted")?;
    if n>CAP{return Err("Private file grew beyond limit".into());}
    output.sync_all().map_err(|_|"Private copy sync failed")?;
    drop(output);
    if file_hash(dst,name)?.as_deref()!=Some(expected)||file_hash(src,name)?.as_deref()!=Some(expected){return Err("Private copy verification failed".into());}
    Ok(())
}
#[derive(Debug,PartialEq,Eq)]
struct Pin{mode:String,control:String,world:String,files:[Option<String>;3]}
impl Pin{
    fn encode(&self)->String{
        let mut out=format!("private-snapshot-1\nmode\t{}\ncontrol\t{}\nworld\t{}\n",self.mode,self.control,self.world);
        for (name,pin) in NAMES.iter().zip(&self.files){out.push_str(&format!("file\t{name}\t{}\n",pin.as_deref().unwrap_or("-")));}
        out
    }
    fn parse(s:&str)->Result<Self,String>{
        let mut lines=s.lines();
        if lines.next()!=Some("private-snapshot-1"){return Err("Private receipt version refused".into());}
        let mode=lines.next().and_then(|s|s.strip_prefix("mode\t")).filter(|s|matches!(*s,"prod"|"dev")).ok_or("Invalid snapshot mode")?.to_owned();
        let control=lines.next().and_then(|s|s.strip_prefix("control\t")).filter(|s|s.starts_with("SpaceOffline-Control-")&&s.len()<=70&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')).ok_or("Invalid private control identity")?.to_owned();
        let world=lines.next().and_then(|s|s.strip_prefix("world\t")).filter(|s|hash(s)).ok_or("Invalid world snapshot pin")?.to_owned();
        let mut files=[None,None,None];
        for (i,name) in NAMES.iter().enumerate(){
            let line=lines.next().ok_or("Missing private snapshot pin")?;
            let mut fields=line.split('\t');
            if fields.next()!=Some("file")||fields.next()!=Some(*name){return Err("Invalid private snapshot file".into());}
            let pin=fields.next().ok_or("Missing private snapshot hash")?;
            if pin!="-"{if !hash(pin){return Err("Invalid private snapshot hash".into());}files[i]=Some(pin.to_owned());}
            if fields.next().is_some(){return Err("Unexpected private snapshot fields".into());}
        }
        if lines.next().is_some(){return Err("Unexpected private snapshot rows".into());}
        Ok(Self{mode,control,world,files})
    }
}
fn world_hash(root:&Path,dev:bool)->Result<String,String>{
    let world=super::world(root,dev);
    digest(world.parent().ok_or("Missing world directory")?,"world.dat")
}
fn mode(dev:bool)->&'static str{if dev{"dev"}else{"prod"}}
fn control_name(control:&Path)->Result<&str,String>{control.file_name().and_then(|s|s.to_str()).ok_or("Invalid private control name".into())}
fn snapshot_dir(control:&Path,id:&str)->Result<PathBuf,String>{
    if !valid_id(id){return Err("Invalid private snapshot identifier".into());}
    Ok(control.parent().ok_or("Missing private profile parent")?.join(format!("SpaceOffline-Control-backup-{id}")))
}
fn inspect(dir:&Path)->Result<Pin,String>{
    let receipt=dir.join("snapshot.tsv");
    acl(private_acl::verify_file(&receipt))?;
    let mut text=String::new();
    File::open(&receipt).map_err(|_|"Private snapshot receipt unavailable")?.take(2049).read_to_string(&mut text).map_err(|_|"Invalid private snapshot receipt")?;
    if text.len()>2048{return Err("Private receipt exceeds limit".into());}
    let pin=Pin::parse(&text)?;
    for (i,name) in NAMES.iter().enumerate(){if file_hash(dir,name)?!=pin.files[i]{return Err("Private snapshot file verification failed".into());}}
    Ok(pin)
}
fn capture(control:&Path,dir:&Path,dev:bool,world:&str)->Result<Pin,String>{
    fresh(dir).map_err(|_|"Private snapshot already exists; preserve it")?;
    acl(private_acl::prepare_dir(dir))?;
    let mut pin=Pin{mode:mode(dev).into(),control:control_name(control)?.into(),world:world.into(),files:[None,None,None]};
    for (i,name) in NAMES.iter().enumerate(){
        pin.files[i]=file_hash(control,name)?;
        if let Some(expected)=&pin.files[i]{copy(control,dir,name,expected)?;}
    }
    for (i,name) in NAMES.iter().enumerate(){if file_hash(control,name)?!=pin.files[i]{return Err("Private state changed while capturing; preserve incomplete snapshot".into());}}
    let receipt=dir.join("snapshot.tsv");
    acl(private_acl::create_maintenance_file(&receipt))?;
    let mut file=OpenOptions::new().write(true).open(&receipt).map_err(|_|"Private receipt unavailable")?;
    file.write_all(pin.encode().as_bytes()).and_then(|_|file.sync_all()).map_err(|_|"Private receipt write failed")?;
    drop(file);
    if inspect(dir)?!=pin{return Err("Private snapshot verification failed".into());}
    Ok(pin)
}
fn require_identity(pin:&Pin,control:&Path,dev:bool,world:&str)->Result<(),String>{
    if pin.control!=control_name(control)?||pin.mode!=mode(dev)||pin.world!=world{return Err("Private snapshot belongs to another control directory, mode or world version".into());}
    Ok(())
}
fn backup(root:&Path,dev:bool,id:&str)->Result<(),String>{
    super::client_maintenance::closed_ports()?;
    let control=super::session_runtime::desktop_control_path(root,dev)?;
    if !exists(&control)?{return Err("No private control directory yet; world-only snapshot remains available".into());}
    let _lease=acl(private_acl::lock_dir(&control))?;
    let world=world_hash(root,dev)?;
    let saved=super::world(root,dev);
    let saved=saved.parent().ok_or("Missing world parent")?.join("world-backups").join(id);
    if digest(&saved,"world.dat")?!=world{return Err("Create a matching stopped-world snapshot first".into());}
    let dir=snapshot_dir(&control,id)?;
    capture(&control,&dir,dev,&world)?;
    super::client_maintenance::closed_ports()?;
    if world_hash(root,dev)?!=world{return Err("World changed; do not use this snapshot pair".into());}
    println!("Private snapshot {id} verified in the protected Windows profile. Transient link credentials excluded.");
    Ok(())
}
fn restore(root:&Path,dev:bool,id:&str,safety:&str)->Result<(),String>{
    if !valid_id(id)||!valid_id(safety)||id==safety{return Err("Distinct snapshot and safety IDs required".into());}
    super::client_maintenance::closed_ports()?;
    let control=super::session_runtime::desktop_control_path(root,dev)?;
    if !exists(&control)?{return Err("Original control directory missing; recovery needs operator review".into());}
    let _lease=acl(private_acl::lock_dir(&control))?;
    let world=world_hash(root,dev)?;
    let dir=snapshot_dir(&control,id)?;
    let target=inspect(&dir)?;
    require_identity(&target,&control,dev,&world)?;
    let safe_dir=snapshot_dir(&control,safety)?;
    let before=if exists(&safe_dir)?{let p=inspect(&safe_dir)?;require_identity(&p,&control,dev,&world)?;p}else{
        capture(&control,&safe_dir,dev,&world)?
    };
    println!("Private safety snapshot {safety} retained; reuse this identifier for retries.");
    let stage=control.parent().ok_or("Missing private profile parent")?.join(format!("SpaceOffline-Control-stage-{safety}"));
    acl(private_acl::prepare_dir(&stage))?;
    // No publication until every live value and stage is known.
    for (i,name) in NAMES.iter().enumerate(){
        let current=file_hash(&control,name)?;
        if current!=before.files[i]&&current!=target.files[i]{return Err("Private state changed externally; preserve safety snapshot".into());}
        if let Some(expected)=&target.files[i]{
            if current.as_ref()!=Some(expected){
                match file_hash(&stage,name)?{
                    None=>copy(&dir,&stage,name,expected)?,
                    Some(h) if h==*expected=>{},
                    _=>return Err("Unknown private restore stage; preserve it".into())
                }
            }
        }
    }
    super::client_maintenance::closed_ports()?;
    if world_hash(root,dev)?!=world{return Err("World changed during private restore".into());}
    for (i,name) in NAMES.iter().enumerate(){
        let current=file_hash(&control,name)?;
        if current==target.files[i]{continue;}
        if current!=before.files[i]{return Err("Private live file changed before publication".into());}
        let path=control.join(name);
        if let Some(expected)=&target.files[i]{
            if file_hash(&stage,name)?.as_ref()!=Some(expected){return Err("Private restore stage hash mismatch".into());}
            fs::rename(stage.join(name),&path).map_err(|_|"Private publication interrupted; retry same safety ID")?;
        }else{
            fs::remove_file(&path).map_err(|_|"Private removal interrupted; retry same safety ID")?;
        }
        if file_hash(&control,name)?!=target.files[i]{return Err("Private restore verification failed; preserve safety snapshot".into());}
    }
    for (i,name) in NAMES.iter().enumerate(){if file_hash(&control,name)?!=target.files[i]{return Err("Private state verification failed".into());}}
    // Only the known staged files may be removed; retain stage directory
    // and all snapshots, never recursively delete profile data.
    for (i,name) in NAMES.iter().enumerate(){
        if let Some(pin)=file_hash(&stage,name)?{
            if target.files[i].as_ref()!=Some(&pin){return Err("Unknown private stage retained".into());}
            fs::remove_file(stage.join(name)).map_err(|_|"Verified private stage cleanup failed")?;
        }
    }
    println!("Private state restored for matching world {id}; safety snapshot {safety} retained.");
    Ok(())
}
pub(super) fn run(args:&[std::ffi::OsString])->Option<Result<(),String>>{
    let cmd=args.first()?.to_str()?;
    if !matches!(cmd,"private-backup"|"private-restore"){return None;}
    Some((||{
        let root=Path::new(args.get(1).ok_or("Missing root")?);
        let dev=match args.get(2).and_then(|s|s.to_str()){Some("prod")=>false,Some("dev")=>true,_=>return Err("Invalid world mode".into())};
        let id=args.get(3).and_then(|s|s.to_str()).filter(|s|valid_id(s)).ok_or("Invalid private snapshot ID")?;
        match cmd{
            "private-backup" if args.len()==5&&args[4]=="confirm-stopped-private-snapshot"=>backup(root,dev,id),
            "private-restore" if args.len()==6&&args[5]=="confirm-matching-world-private-restore"=>restore(root,dev,id,args[4].to_str().ok_or("Invalid safety ID")?),
            _=>Err("Explicit stopped private-state operation consent required".into())
        }
    })())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn protected_capture_detects_changed_private_file(){
        let id=format!("{:016x}{:016x}",u64::from(std::process::id()),eve_server::game_clock::clock::wall_unix_secs());
        let parent=private_acl::control_root().unwrap();
        let control=parent.join(format!("SpaceOffline-Control-test-{id}"));
        let snapshot=parent.join(format!("SpaceOffline-Control-backup-{id}"));
        // Both names must be fresh; do not remove any preexisting folder.
        assert!(!control.exists()&&!snapshot.exists());
        private_acl::prepare_dir(&control).unwrap();
        let file=control.join("bots.tsv");
        private_acl::create_maintenance_file(&file).unwrap();
        fs::write(&file,b"synthetic-test-only\n").unwrap();
        let pin=capture(&control,&snapshot,true,&"a".repeat(64)).unwrap();
        assert_eq!(inspect(&snapshot).unwrap(),pin);
        fs::write(snapshot.join("bots.tsv"),b"changed-fixture\n").unwrap();
        assert!(inspect(&snapshot).is_err());
        fs::remove_dir_all(&snapshot).unwrap();
        fs::remove_dir_all(&control).unwrap();
    }
    #[test]fn receipt_is_exact_and_mode_bound(){
        let p=Pin{mode:"prod".into(),control:"SpaceOffline-Control-prod-0123456789abcdef".into(),world:"a".repeat(64),files:[None,Some("b".repeat(64)),Some("c".repeat(64))]};
        assert_eq!(Pin::parse(&p.encode()).unwrap(),p);
        assert!(Pin::parse(&p.encode().replace("accounts.tsv","../accounts.tsv")).is_err());
        assert!(Pin::parse(&(p.encode()+"extra\n")).is_err());
        assert!(require_identity(&p,Path::new(&p.control),true,&p.world).is_err());
    }
}
