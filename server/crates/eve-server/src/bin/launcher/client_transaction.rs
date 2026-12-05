//! Resumable pinned-file publication. Every target is stock or verified
//! prepared. No guesswork on unknown bytes; no preference or registry writes.
use super::{client_verify::{FILES,verify_manifest,canonical_file,sha},bundle_verify::{digest,rel_path},fresh,unlinked};
use std::{fs::{self,File,OpenOptions},io::{Read,Write},path::{Path,PathBuf}};
const STAGE:&str=".eveoffline-native-apply-tmp";
const BACKUP_STAGE:&str=".eveoffline-native-backup-tmp";
const BACKUP:&str=".eveoffline-orig";
const CAP:u64=64*1024*1024;

fn exists(path:&Path)->Result<bool,String>{
    match fs::symlink_metadata(path){
        Ok(_)=>{unlinked(path)?;if !path.is_file(){return Err("Transaction path not regular".into());}Ok(true)}
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),
        Err(e)=>Err(e.to_string())
    }
}
fn bounded(path:&Path)->Result<(),String>{
    unlinked(path)?;
    if !path.is_file()||path.metadata().map_err(|e|e.to_string())?.len()>CAP{return Err("Invalid transaction file".into());}
    Ok(())
}
fn verified(client:&Path,rel:&str,hash:&str,archive:bool)->Result<(),String>{
    let path=rel_path(client,rel)?;
    bounded(&path)?;
    let actual=if archive{canonical_file(&path)?}else{digest(client,rel)?};
    if actual!=hash{return Err(format!("Unexpected bytes at {rel}; preserve and inspect before retry"));}
    Ok(())
}
fn put(path:&Path,data:&[u8])->Result<(),String>{
    fresh(path)?;
    let mut file=OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|e.to_string())?;
    file.write_all(data).and_then(|_|file.sync_all()).map_err(|e|format!("Staging interrupted: {e}; keep staging files and inspect"))
}
fn read(path:&Path)->Result<Vec<u8>,String>{
    bounded(path)?;
    let mut v=Vec::new();
    File::open(path).map_err(|e|e.to_string())?.take(CAP+1).read_to_end(&mut v).map_err(|e|e.to_string())?;
    if v.len() as u64>CAP{return Err("File grew beyond bound".into());}
    Ok(v)
}
struct Item { rel:&'static str, stock:&'static str, patched:&'static str, archive:bool, stock_now:bool, backup:PathBuf, stage:PathBuf, backup_stage:PathBuf }
#[cfg(windows)]
pub(super) fn apply(root:&Path,client:&Path,confirm:&str)->Result<(),String>{
    if confirm!="confirm-closed-and-copy-write"{return Err("Confirm closed processes and separate offline copy".into());}
    verify_manifest(root,client)?;
    super::client_maintenance::closed_ports()?;
    // OS lock is released on exit, including crashes. Keep marker, never
    // remove a possibly live lock file. Only this native transaction uses it.
    let lock_path=client.join(".eveoffline-native-transaction.lock");
    if exists(&lock_path)? && lock_path.metadata().map_err(|e|e.to_string())?.len()!=0{return Err("Unexpected transaction lock contents".into());}
    let lock=OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lock_path).map_err(|e|e.to_string())?;
    unlinked(&lock_path)?;
    lock.try_lock().map_err(|_|"Another native transaction is active")?;
    let mut items=Vec::new();
    for &(rel,stock,patched,archive) in FILES{
        let target=rel_path(client,rel)?;
        bounded(&target)?;
        let stock_now=digest(client,rel)?==stock;
        if !stock_now{verified(client,rel,patched,archive)?;}
        let backup=client.join(format!("{rel}{BACKUP}"));
        let stage=client.join(format!("{rel}{STAGE}"));
        let backup_stage=client.join(format!("{rel}{BACKUP_STAGE}"));
        for suffix in [".eveoffline-tmp",".eveoffline-native-restore-tmp"]{fresh(&client.join(format!("{rel}{suffix}")))?;}
        let has_backup=exists(&backup)?;
        if has_backup{verified(client,&format!("{rel}{BACKUP}"),stock,false)?;}
        if !stock_now&&!has_backup{return Err("Prepared file has no verified original backup".into());}
        if exists(&stage)?{verified(client,&format!("{rel}{STAGE}"),patched,archive)?;}
        if exists(&backup_stage)?{verified(client,&format!("{rel}{BACKUP_STAGE}"),stock,false)?;}
        items.push(Item{rel,stock,patched,archive,stock_now,backup,stage,backup_stage});
    }
    // Stage all outputs before touching any live destination. Existing valid
    // staged files can be reused following an interrupted run.
    for item in &items{
        if !item.stock_now{continue;}
        let rel=item.rel;
        if !exists(&item.stage)?{
            let (data,changed)=super::client_patch::generated(root,client,rel)?;
            if !changed{return Err("Client changed during transaction".into());}
            put(&item.stage,&data)?;
        }
        verified(client,&format!("{rel}{STAGE}"),item.patched,item.archive)?;
        if !exists(&item.backup)?&&!exists(&item.backup_stage)?{
            let data=read(&rel_path(client,rel)?)?;
            if sha(&data)!=item.stock{return Err("Stock changed while staging backup".into());}
            put(&item.backup_stage,&data)?;
        }
    }
    super::client_maintenance::closed_ports()?;
    for item in &items{
        let rel=item.rel;
        verified(client,rel,if item.stock_now{item.stock}else{item.patched},if item.stock_now{false}else{item.archive})?;
        if item.stock_now{
            verified(client,&format!("{rel}{STAGE}"),item.patched,item.archive)?;
            if !exists(&item.backup)?{verified(client,&format!("{rel}{BACKUP_STAGE}"),item.stock,false)?;}
        }
    }
    // Publish verified originals without replacing a preexisting backup.
    for item in &items{
        if item.stock_now&&!exists(&item.backup)?{
            fresh(&item.backup)?;
            fs::hard_link(&item.backup_stage,&item.backup).map_err(|e|format!("Cannot publish original backup: {e}"))?;
            // Do not leave a duplicate hard link during normal operation.
            fs::remove_file(&item.backup_stage).map_err(|e|format!("Original published; preserve both names and inspect: {e}"))?;
            verified(client,&format!("{}{BACKUP}",item.rel),item.stock,false)?;
        }
    }
    for item in &items{
        super::client_maintenance::closed_ports()?;
        let rel=item.rel;
        verified(client,&format!("{rel}{BACKUP}"),item.stock,false)?;
        if item.stock_now{
            verified(client,rel,item.stock,false)?;
            verified(client,&format!("{rel}{STAGE}"),item.patched,item.archive)?;
            fs::rename(&item.stage,rel_path(client,rel)?).map_err(|e|format!("Publication interrupted: {e}; rerun native prepare to resume"))?;
            verified(client,rel,item.patched,item.archive)?;
        }
        if exists(&item.stage)?{verified(client,&format!("{rel}{STAGE}"),item.patched,item.archive)?;fs::remove_file(&item.stage).map_err(|e|e.to_string())?;}
        if exists(&item.backup_stage)?{verified(client,&format!("{rel}{BACKUP_STAGE}"),item.stock,false)?;fs::remove_file(&item.backup_stage).map_err(|e|e.to_string())?;}
        println!("Verified prepared file and original: {rel}");
    }
    println!("Pinned file transaction complete. Preferences, cache registry and content must pass their separate checks.");
    Ok(())
}
#[cfg(not(windows))]
pub(super) fn apply(_root:&Path,_client:&Path,_confirm:&str)->Result<(),String>{Err("Windows offline client required".into())}
