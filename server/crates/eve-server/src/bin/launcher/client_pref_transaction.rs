//! Native receipt-backed offline preferences. Full-file originals are private
//! local data; never logged. Refuse legacy receipts or later external edits.
use std::{fs::{self,File,OpenOptions},io::{Read,Write},path::{Path,PathBuf}};
use super::{unlinked,fresh,client_verify::sha};
const CAP:u64=4*1024*1024;
const RECEIPT:&str="prefs.ini.eveoffline-native-prior";
const STAGE:&str="prefs.ini.eveoffline-native-tmp";
const MAGIC:&[u8]=b"SO-PREF-1\n";
fn exists(path:&Path)->Result<bool,String>{
    match fs::symlink_metadata(path){
        Ok(_)=>{unlinked(path)?;if !path.is_file(){return Err("Preference path not a regular file".into());}Ok(true)}
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),
        Err(e)=>Err(e.to_string())
    }
}
fn read(path:&Path,cap:u64)->Result<Vec<u8>,String>{
    unlinked(path)?;
    if !path.is_file(){return Err("Invalid preference file".into());}
    let mut bytes=Vec::new();
    File::open(path).map_err(|e|e.to_string())?.take(cap+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len() as u64>cap{return Err("Preference file exceeds bound".into());}
    Ok(bytes)
}
fn put(path:&Path,bytes:&[u8])->Result<(),String>{
    fresh(path)?;
    let mut file=OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|e.to_string())?;
    file.write_all(bytes).and_then(|_|file.sync_all()).map_err(|e|format!("Preference staging interrupted: {e}; keep receipts"))
}
fn dirs(path:&Path)->Result<(),String>{
    if path.exists(){unlinked(path)?;if !path.is_dir(){return Err("Invalid settings directory".into());}return Ok(());}
    dirs(path.parent().ok_or("Missing settings parent")?)?;
    match fs::create_dir(path){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(path)?;
    if !path.is_dir(){return Err("Invalid settings directory".into());}
    Ok(())
}
fn record(old:Option<&[u8]>)->Result<Vec<u8>,String>{
    let bytes=old.unwrap_or_default();
    let new=super::client_settings::rewrite_prefs(bytes)?;
    let mut result=MAGIC.to_vec();
    result.push(if old.is_some(){1}else{0});
    result.extend_from_slice(sha(bytes).as_bytes());
    result.extend_from_slice(sha(&new).as_bytes());
    result.extend_from_slice(bytes);
    Ok(result)
}
fn decode(data:&[u8])->Result<(Option<Vec<u8>>,Vec<u8>),String>{
    let rest=data.strip_prefix(MAGIC).ok_or("Unknown preference receipt")?;
    if rest.len()<129{return Err("Truncated preference receipt".into());}
    let bytes=&rest[129..];
    if bytes.len() as u64>CAP||sha(bytes).as_bytes()!=&rest[1..65]{return Err("Original preference receipt hash mismatch".into());}
    let old=match rest[0]{0 if bytes.is_empty()=>None,1=>Some(bytes.to_vec()),_=>return Err("Invalid preference receipt state".into())};
    let new=super::client_settings::rewrite_prefs(bytes)?;
    if sha(&new).as_bytes()!=&rest[65..129]{return Err("Prepared preference receipt mismatch".into());}
    Ok((old,new))
}
fn current(path:&Path)->Result<Option<Vec<u8>>,String>{
    if exists(path)?{Ok(Some(read(path,CAP)?))}else{Ok(None)}
}
struct Change{path:PathBuf,receipt:PathBuf,stage:PathBuf,old:Option<Vec<u8>>,new:Vec<u8>,create_receipt:bool}
fn inspect(dir:&Path,restore:bool)->Result<Option<Change>,String>{
    let path=dir.join("prefs.ini");
    let receipt=dir.join(RECEIPT);
    let stage=dir.join(STAGE);
    let now=current(&path)?;
    if exists(&dir.join("prefs.ini.eveoffline-prior.json"))?{
        if restore{return Err("Legacy receipt must be handled by legacy restore planner".into());}
        if exists(&receipt)?||exists(&stage)?{return Err("Mixed native and legacy preference receipts; preserve both".into());}
        // Upgrade compatibility: keep a correct legacy-prepared profile
        // unchanged. Never reinterpret its prior-value receipt as native.
        if let Some(bytes)=&now{
            if super::client_settings::validate_prefs(bytes).is_ok(){return Ok(None);}
        }
        return Err("Legacy preference receipt needs established repair before native preparation".into());
    }
    let has_receipt=exists(&receipt)?;
    if restore&&!has_receipt{
        if exists(&stage)?{return Err("Orphaned preference staging file; inspect before retry".into());}
        return Ok(None);
    }
    let (old,new)=if has_receipt{decode(&read(&receipt,CAP+256)?)?}else{
        let new=super::client_settings::rewrite_prefs(now.as_deref().unwrap_or_default())?;
        (now.clone(),new)
    };
    if now.as_ref()!=old.as_ref()&&now.as_deref()!=Some(new.as_slice()){return Err("Preferences changed externally; preserve prior receipt; no overwrite".into());}
    if !has_receipt&&now.as_deref()==Some(new.as_slice()){return Ok(None);}
    if exists(&stage)?{
        let staged=read(&stage,CAP)?;
        let valid=if restore{old.as_deref()==Some(staged.as_slice())}else{staged==new};
        if !valid{return Err("Unknown or opposite-direction preference stage; inspect before retry".into());}
    }
    Ok(Some(Change{path,receipt,stage,old,new,create_receipt:!has_receipt}))
}
const LEGACY:&str="prefs.ini.eveoffline-prior.json";
const LEGACY_STAGE:&str="prefs.ini.eveoffline-native-legacy-restore-tmp";
struct LegacyChange{path:PathBuf,receipt:PathBuf,stage:PathBuf,receipt_bytes:Vec<u8>,before:Vec<u8>,after:Vec<u8>}
fn inspect_legacy(dir:&Path)->Result<LegacyChange,String>{
    let path=dir.join("prefs.ini");let receipt=dir.join(LEGACY);let stage=dir.join(LEGACY_STAGE);
    if exists(&dir.join(RECEIPT))?||exists(&dir.join(STAGE))?||exists(&dir.join("prefs.ini.eveoffline-tmp"))?{
        return Err("Mixed or interrupted preference transaction; preserve all receipts".into());
    }
    let receipt_bytes=read(&receipt,256*1024)?;
    let before=read(&path,CAP)?;
    let after=super::client_settings::restore_legacy_prefs(&before,std::str::from_utf8(&receipt_bytes).map_err(|_|"Invalid legacy receipt encoding")?)?;
    if exists(&stage)?&&read(&stage,CAP)?!=after{return Err("Unknown legacy restore stage; preserve it".into());}
    Ok(LegacyChange{path,receipt,stage,receipt_bytes,before,after})
}
fn publish_legacy(c:&LegacyChange)->Result<bool,String>{
    if read(&c.receipt,256*1024)?!=c.receipt_bytes||read(&c.path,CAP)?!=c.before{return Err("Legacy preferences or receipt changed during restore".into());}
    let changed=c.before!=c.after;
    if changed{
        if !exists(&c.stage)?{put(&c.stage,&c.after)?;}
        if read(&c.stage,CAP)?!=c.after||read(&c.path,CAP)?!=c.before{return Err("Legacy restore staging changed".into());}
        fs::rename(&c.stage,&c.path).map_err(|e|e.to_string())?;
    }
    if read(&c.path,CAP)?!=c.after||read(&c.receipt,256*1024)?!=c.receipt_bytes{return Err("Legacy restore verification failed; keep receipt".into());}
    if exists(&c.stage)?{if read(&c.stage,CAP)?!=c.after{return Err("Legacy restore stage changed".into());}fs::remove_file(&c.stage).map_err(|e|e.to_string())?;}
    fs::remove_file(&c.receipt).map_err(|e|e.to_string())?;
    Ok(changed)
}
fn change(profile:&Path,restore:bool)->Result<usize,String>{
    if !profile.exists(){
        if restore{return Ok(0);}
        dirs(profile)?;
    }
    unlinked(profile)?;
    let lock_path=profile.join(".eveoffline-native-prefs.lock");
    if exists(&lock_path)? && lock_path.metadata().map_err(|e|e.to_string())?.len()!=0{return Err("Unexpected preference lock contents".into());}
    let lock=OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&lock_path).map_err(|e|e.to_string())?;
    unlinked(&lock_path)?;
    lock.try_lock().map_err(|_|"Another native preference operation is active")?;
    let mut selected=Vec::new();
    for (i,row) in fs::read_dir(profile).map_err(|e|e.to_string())?.enumerate(){
        if i>=4096{return Err("Too many settings entries".into());}
        let row=row.map_err(|e|e.to_string())?;
        if !row.file_name().to_str().is_some_and(|s|s.to_ascii_lowercase().starts_with("settings")){continue;}
        let dir=row.path();unlinked(&dir)?;
        if !dir.is_dir(){return Err("Invalid settings directory".into());}
        if exists(&dir.join("prefs.ini"))?||exists(&dir.join(RECEIPT))?||exists(&dir.join(STAGE))?||exists(&dir.join(LEGACY))?||exists(&dir.join(LEGACY_STAGE))?{selected.push(dir);}
    }
    if selected.is_empty()&&!restore{let dir=profile.join("settings");dirs(&dir)?;selected.push(dir);}
    let mut plan=Vec::new();
    let mut legacy=Vec::new();
    let mut total=0usize;
    for dir in selected{
        let has_legacy=exists(&dir.join(LEGACY))?;
        if restore&&has_legacy{
            let c=inspect_legacy(&dir)?;
            total=total.checked_add(c.before.len()+c.after.len()+c.receipt_bytes.len()).ok_or("Preference plan size overflow")?;
            if total>64*1024*1024{return Err("Preference plan exceeds 64 MiB memory budget".into());}
            legacy.push(c);continue;
        }
        if exists(&dir.join(LEGACY_STAGE))?{return Err("Interrupted legacy restore; repeat restore before preparation".into());}
        if let Some(c)=inspect(&dir,restore)?{
            total=total.checked_add(c.old.as_ref().map_or(0,Vec::len)).and_then(|n|n.checked_add(c.new.len())).ok_or("Preference plan size overflow")?;
            if total>64*1024*1024{return Err("Preference plan exceeds 64 MiB memory budget".into());}
            plan.push(c);
        }
    }
    // All input states checked before publishing any file. No new receipt
    // for already-correct settings or no-op restores.
    for c in &plan{
        if c.create_receipt{put(&c.receipt,&record(c.old.as_deref())?)?;}
        if decode(&read(&c.receipt,CAP+256)?)? != (c.old.clone(),c.new.clone()){return Err("Preference receipt changed".into());}
    }
    let mut count=0;
    for c in &plan{
        let now=current(&c.path)?;
        if now.as_ref()!=c.old.as_ref()&&now.as_deref()!=Some(c.new.as_slice()){return Err("Preference changed during transaction".into());}
        let target=if restore{c.old.as_deref()}else{Some(c.new.as_slice())};
        if now.as_deref()!=target{
            if let Some(bytes)=target{
                if !exists(&c.stage)?{put(&c.stage,bytes)?;}
                if read(&c.stage,CAP)?!=bytes||current(&c.path)?!=now{return Err("Preference stage or source changed".into());}
                fs::rename(&c.stage,&c.path).map_err(|e|format!("Preference publication interrupted: {e}; retry same action"))?;
            }else{
                if current(&c.path)?!=now{return Err("Preference changed before removal".into());}
                fs::remove_file(&c.path).map_err(|e|e.to_string())?;
            }
            count+=1;
        }
        if current(&c.path)?.as_deref()!=target{return Err("Preference result mismatch; keep receipt".into());}
        if exists(&c.stage)?{
            if Some(read(&c.stage,CAP)?.as_slice())!=target{return Err("Unknown preference stage".into());}
            fs::remove_file(&c.stage).map_err(|e|e.to_string())?;
        }
        if restore{fs::remove_file(&c.receipt).map_err(|e|e.to_string())?;}
    }
    for c in &legacy{if publish_legacy(c)?{count+=1;}}
    Ok(count)
}
#[cfg(windows)]
pub(super) fn run(root:&Path,client:&Path,restore:bool,confirm:&str)->Result<(),String>{
    if confirm!="confirm-closed-and-copy-write"{return Err("Explicit offline-copy consent required".into());}
    super::client_verify::verify_manifest(root,client)?;
    super::client_maintenance::closed_ports()?;
    let profile=super::client_settings::selected_profile(client)?;
    if !restore{super::client_settings::inspect_profile(&profile,false)?;}
    let n=change(&profile,restore)?;
    println!("Native preference transaction: {n} changed. Registry and content are separate.");
    Ok(())
}
#[cfg(not(windows))]
pub(super) fn run(_root:&Path,_client:&Path,_restore:bool,_confirm:&str)->Result<(),String>{Err("Windows settings required".into())}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn receipt_roundtrip_and_external_change(){
        let root=std::env::temp_dir().join(format!("eve-native-pref-test-{}",std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir=root.join("settings");fs::create_dir(&dir).unwrap();
        let p=dir.join("prefs.ini");let old=b"unrelated=keep\r\nbreakpadUpload=1\r\n";
        fs::write(&p,old).unwrap();
        assert_eq!(change(&root,false).unwrap(),1);
        let prepared=fs::read(&p).unwrap();
        assert_eq!(change(&root,false).unwrap(),0);
        fs::write(&p,b"external=change").unwrap();
        assert!(change(&root,true).is_err());
        fs::write(&p,&prepared).unwrap();
        assert_eq!(change(&root,true).unwrap(),1);
        assert_eq!(fs::read(&p).unwrap(),old);
        assert_eq!(change(&root,true).unwrap(),0);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]fn legacy_restore_preserves_unrelated_edits_and_refuses_conflict(){
        let root=std::env::temp_dir().join(format!("eve-native-legacy-restore-{}",std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir=root.join("settings");fs::create_dir(&dir).unwrap();
        let p=dir.join("prefs.ini");let receipt=dir.join(LEGACY);
        let record=br#"{"schema":1,"created":false,"prior":{"breakpadUpload":"1","sentry_io_dsn":null,"chatserver_disable_tls":null}}"#;
        let prepared=super::super::client_settings::rewrite_prefs(b"unrelated=changed\r\nbreakpadUpload=1\r\n").unwrap();
        fs::write(&receipt,record).unwrap();fs::write(&p,b"breakpadUpload=9\r\n").unwrap();
        assert!(change(&root,true).is_err());
        assert_eq!(fs::read(&receipt).unwrap(),record);
        fs::write(&p,&prepared).unwrap();
        assert_eq!(change(&root,true).unwrap(),1);
        assert_eq!(fs::read(&p).unwrap(),b"unrelated=changed\r\nbreakpadUpload=1\r\n");
        assert!(!receipt.exists());
        assert_eq!(change(&root,true).unwrap(),0);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]fn prepared_legacy_profile_is_preserved(){
        let root=std::env::temp_dir().join(format!("eve-native-pref-legacy-{}",std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir=root.join("settings");fs::create_dir(&dir).unwrap();
        let p=dir.join("prefs.ini");let receipt=dir.join("prefs.ini.eveoffline-prior.json");
        let prepared=super::super::client_settings::rewrite_prefs(b"unrelated=keep\r\n").unwrap();
        fs::write(&p,&prepared).unwrap();fs::write(&receipt,b"legacy receipt fixture").unwrap();
        assert_eq!(change(&root,false).unwrap(),0);
        assert_eq!(fs::read(&p).unwrap(),prepared);
        assert!(change(&root,true).is_err());
        assert_eq!(fs::read(&receipt).unwrap(),b"legacy receipt fixture");
        assert!(!dir.join(RECEIPT).exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]fn receipt_rejects_corruption(){
        let mut bytes=record(Some(b"unrelated=keep")).unwrap();
        *bytes.last_mut().unwrap()=b'X';
        assert!(decode(&bytes).is_err());
    }
}
