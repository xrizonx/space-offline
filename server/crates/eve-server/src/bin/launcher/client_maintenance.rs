//! Pinned offline-copy maintenance. Read-only plan and backup-based file
//! restoration only. Never creates patched client bytes, changes preferences,
//! edits the registry, touches saves, or deletes an original backup.
use super::{bundle_verify::{digest,rel_path},client_verify::{canonical_file,verify_manifest,FILES},sha256::Sha256,unlinked,fresh};
use std::fs::{self,File,OpenOptions};
use std::io::{Read,Write};
use std::path::{Path,PathBuf};
#[cfg(not(windows))]
use std::net::{SocketAddr,Ipv4Addr};
#[cfg(not(windows))]
use std::time::Duration;

type Pin<'a>=(&'a str,&'a str,&'a str,bool);
const RESTORE_TEMP:&str=".eveoffline-native-restore-tmp";
const BACKUP:&str=".eveoffline-orig";
const MAX_FILE:u64=64*1024*1024;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum State { Stock, Prepared }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Backup { Absent, Verified }
struct Item<'a>{pin:Pin<'a>,state:State,backup:Backup}

fn classify(client:&Path,pin:Pin<'_>)->Result<State,String>{
    let (rel,stock,prepared,archive)=pin;
    let path=rel_path(client,rel)?;
    if path.metadata().map_err(|e|e.to_string())?.len()>MAX_FILE {
        return Err(format!("Pinned client file exceeds size bound: {rel}"));
    }
    let hash=digest(client,rel)?;
    if hash==stock {return Ok(State::Stock);}
    let actual=if archive{canonical_file(&path).map_err(|_|format!("Unknown archive state: {rel}"))?}else{hash};
    if actual==prepared {Ok(State::Prepared)}else{Err(format!("Unknown client file state: {rel}; nothing may be guessed"))}
}

fn audit<'a>(client:&Path,pins:&[Pin<'a>])->Result<Vec<Item<'a>>,String>{
    unlinked(client)?;
    let mut items=Vec::with_capacity(pins.len());
    for &pin in pins{
        let (rel,stock,_,_)=pin;
        let state=classify(client,pin)?;
        let name=format!("{rel}{BACKUP}");
        let backup=match fs::symlink_metadata(client.join(&name)){
            Ok(_) => {
                let path=rel_path(client,&name)?;
                if path.metadata().map_err(|e|e.to_string())?.len()>MAX_FILE || digest(client,&name)?!=stock{
                    return Err(format!("Original backup is not the pinned stock file: {rel}"));
                }
                Backup::Verified
            }
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Backup::Absent,
            Err(e)=>return Err(e.to_string()),
        };
        if state==State::Prepared && backup!=Backup::Verified{
            return Err(format!("Prepared file has no verified original backup: {rel}"));
        }
        // Never unlink a pre-existing interrupted transaction or temp file.
        for suffix in [RESTORE_TEMP,".eveoffline-tmp",".eveoffline-native-apply-tmp",".eveoffline-native-backup-tmp"]{
            fresh(&client.join(format!("{rel}{suffix}"))).map_err(|_|format!("Interrupted or occupied maintenance staging path: {rel}; inspect before retry"))?;
        }
        items.push(Item{pin,state,backup});
    }
    Ok(items)
}

pub(super) fn closed_ports()->Result<(),String>{
    #[cfg(windows)]
    { super::windows_control::maintenance_ports() }
    #[cfg(not(windows))]
    {
    for port in [26000,5222,8443,8090]{
        let addr=SocketAddr::from((Ipv4Addr::LOCALHOST,port));
        match eve_server::game_clock::clock::wall_tcp_connect(&addr,Duration::from_millis(400)){
            Ok(_)=>return Err(format!("Local server port {port} occupied; stop all local servers")),
            Err(e) if e.kind()==std::io::ErrorKind::ConnectionRefused=>{},
            Err(_)=>return Err(format!("Cannot confirm local port {port} is closed")),
        }
    }
    Ok(())
    }
}

// Only files actually created by this invocation are removed on failure.
// Already-committed destinations are never rolled back by guessing.
struct Staged{path:PathBuf,rel:String,stock:String,committed:bool}
impl Drop for Staged{
    fn drop(&mut self){
        if !self.committed {let _=fs::remove_file(&self.path);}
    }
}
fn stage(client:&Path,item:&Item<'_>)->Result<Staged,String>{
    let (rel,stock,_,_)=item.pin;
    let backup=rel_path(client,&format!("{rel}{BACKUP}"))?;
    let path=client.join(format!("{rel}{RESTORE_TEMP}"));
    fresh(&path)?;
    let file=OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e|e.to_string())?;
    let staged=Staged{path,rel:rel.into(),stock:stock.into(),committed:false};
    let mut out=file;
    // A bounded one-pass copy and hash: never allocate a whole client binary.
    let mut input=File::open(backup).map_err(|e|e.to_string())?;
    let mut h=Sha256::new();
    let mut buffer=[0_u8;65536];
    let mut size=0_u64;
    loop{
        let n=input.read(&mut buffer).map_err(|e|e.to_string())?;
        if n==0{break;}
        size=size.checked_add(n as u64).ok_or("Backup size overflow")?;
        if size>MAX_FILE{return Err("Backup exceeds size limit".into());}
        h.update(&buffer[..n]);out.write_all(&buffer[..n]).map_err(|e|e.to_string())?;
    }
    out.sync_all().map_err(|e|e.to_string())?;
    drop(out);
    if h.finish()!=stock{return Err(format!("Backup changed during staging: {rel}"));}
    if digest(client,&format!("{rel}{RESTORE_TEMP}"))?!=stock{return Err(format!("Staged restore hash mismatch: {rel}"));}
    Ok(staged)
}

fn restore(client:&Path,pins:&[Pin<'_>],guard:impl Fn()->Result<(),String>)->Result<usize,String>{
    guard()?;
    let plan=audit(client,pins)?;
    let mut staged=Vec::new();
    // Stage *all* files before replacing any destination. A prepared file
    // must have a verified original; stock files are not rewritten.
    for item in plan.iter().rev().filter(|item|item.state==State::Prepared){
        staged.push(stage(client,item)?);
    }
    guard()?;
    for item in &plan{
        if classify(client,item.pin)?!=item.state{return Err("Client files changed during restore staging".into());}
        if item.backup==Backup::Verified && digest(client,&format!("{}{}",item.pin.0,BACKUP))?!=item.pin.1{
            return Err("Original backup changed during restore staging".into());
        }
    }
    let mut count=0;
    for item in &mut staged{
        guard()?;
        let pin=*pins.iter().find(|p|p.0==item.rel.as_str()).ok_or("Missing restore pin")?;
        if classify(client,pin)?!=State::Prepared || digest(client,&format!("{}{}",item.rel,RESTORE_TEMP))?!=item.stock{
            return Err("Client or staged original changed; restore stopped; keep all backups".into());
        }
        // Same-directory rename replaces the directory entry, not the
        // target inode; never modify a hard-linked file in place.
        let target=rel_path(client,&item.rel)?;
        unlinked(&item.path)?;
        fs::rename(&item.path,&target).map_err(|e|format!("Restore stopped after {count} files: {e}. Keep backups; rerun Plan."))?;
        item.committed=true;
        count+=1;
        if digest(client,&item.rel)?!=item.stock{
            return Err("Post-restore hash mismatch; keep backups and inspect client".into());
        }
        println!("Restored pinned original: {}",item.rel);
    }
    for &pin in pins{
        if classify(client,pin)?!=State::Stock{return Err("Restore did not reach stock state".into());}
    }
    Ok(count)
}

pub(super) fn plan(root:&Path,client:&Path)->Result<(),String>{
    verify_manifest(root,client)?;
    let items=audit(client,FILES)?;
    for item in &items{
        println!("{}: {:?}; original backup {:?}",item.pin.0,item.state,item.backup);
    }
    let needs=items.iter().filter(|x|x.state==State::Prepared).count();
    println!("Native plan: {needs} file(s) restorable, {} already stock. No files changed.",items.len()-needs);
    Ok(())
}

pub(super) fn restore_files(root:&Path,client:&Path,confirm:&str)->Result<(),String>{
    if confirm!="confirm-closed-and-copy-write"{return Err("Explicit offline-copy write and closed-process confirmation required".into());}
    #[cfg(not(windows))]
    {let _=(root,client);Err("Client restore requires Windows".into())}
    #[cfg(windows)]
    {
        verify_manifest(root,client)?;
        let count=restore(client,FILES,closed_ports)?;
        println!("Native original-file restoration complete: {count} changed. Preferences and registry require their existing separate restoration step.");
        Ok(())
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::client_verify::sha;
    use std::sync::atomic::{AtomicUsize,Ordering};
    static NEXT:AtomicUsize=AtomicUsize::new(0);
    struct Temp(PathBuf);
    impl Temp{
        fn new()->Self{
            let path=std::env::temp_dir().join(format!("eve-launcher-restore-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            fs::create_dir(&path).unwrap();Self(path)
        }
    }
    impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    #[test]
    fn restores_only_verified_backups_and_is_idempotent(){
        let temp=Temp::new();let root=&temp.0;
        let stock=sha(b"stock synthetic");
        let prepared=sha(b"prepared synthetic");
        let pins=[("a",&*stock,&*prepared,false),("b",&*stock,&*prepared,false)];
        for name in ["a","b"]{
            fs::write(root.join(name),b"prepared synthetic").unwrap();
            fs::write(root.join(format!("{name}{BACKUP}")),b"stock synthetic").unwrap();
        }
        fs::write(root.join("b.eveoffline-orig"),b"corrupt").unwrap();
        assert!(restore(root,&pins,||Ok(())).is_err());
        assert_eq!(fs::read(root.join("a")).unwrap(),b"prepared synthetic");
        fs::write(root.join("b.eveoffline-orig"),b"stock synthetic").unwrap();
        fs::write(root.join(format!("b{RESTORE_TEMP}")),b"do not remove").unwrap();
        assert!(restore(root,&pins,||Ok(())).is_err());
        assert_eq!(fs::read(root.join(format!("b{RESTORE_TEMP}"))).unwrap(),b"do not remove");
        fs::remove_file(root.join(format!("b{RESTORE_TEMP}"))).unwrap();
        assert_eq!(restore(root,&pins,||Ok(())).unwrap(),2);
        for name in ["a","b"]{
            assert_eq!(fs::read(root.join(name)).unwrap(),b"stock synthetic");
            assert_eq!(fs::read(root.join(format!("{name}{BACKUP}"))).unwrap(),b"stock synthetic");
            assert!(!root.join(format!("{name}{RESTORE_TEMP}")).exists());
        }
        assert_eq!(restore(root,&pins,||Ok(())).unwrap(),0);
    }
    #[test]
    fn staging_refusal_cleans_only_own_temporary_files(){
        let temp=Temp::new();let root=&temp.0;
        let stock=sha(b"original");let prepared=sha(b"changed");
        let pins=[("a",&*stock,&*prepared,false)];
        fs::write(root.join("a"),b"changed").unwrap();
        fs::write(root.join("a.eveoffline-orig"),b"original").unwrap();
        let checks=std::cell::Cell::new(0);
        let result=restore(root,&pins,||{
            checks.set(checks.get()+1);
            if checks.get()>1{Err("synthetic late refusal".into())}else{Ok(())}
        });
        assert!(result.is_err());
        assert_eq!(fs::read(root.join("a")).unwrap(),b"changed");
        assert_eq!(fs::read(root.join("a.eveoffline-orig")).unwrap(),b"original");
        assert!(!root.join(format!("a{RESTORE_TEMP}")).exists());
    }
}
