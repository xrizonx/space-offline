//! Stopped-world snapshots, non-secret bot presets and managed log inventory.
use std::{fs::{self,File,OpenOptions},io::{Read,Write},path::{Path,PathBuf}};
use super::{under,unlinked,fresh,bundle_verify::digest};
fn mode(s:&str)->Result<bool,String>{match s{"prod"=>Ok(false),"dev"=>Ok(true),_=>Err("Invalid world mode".into())}}
fn id(s:&str)->bool{s.len()==32&&s.bytes().all(|b|b.is_ascii_hexdigit())}
fn directory(path:&Path)->Result<(),String>{
    unlinked(path.parent().ok_or("Missing directory parent")?)?;
    match fs::create_dir(path){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(path)?;
    if !path.is_dir(){return Err("Expected a directory".into());}
    Ok(())
}
fn backup(root:&Path,dev:bool,label:&str)->Result<(),String>{
    if !id(label){return Err("Invalid snapshot identifier".into());}
    super::client_maintenance::closed_ports()?;
    let world=super::world(root,dev);
    unlinked(&world)?;
    let parent=world.parent().ok_or("Missing world parent")?;
    let dir=parent.join("world-backups");
    directory(&dir)?;
    let stage=dir.join(format!("{label}.pending"));
    let final_dir=dir.join(label);
    fresh(&stage)?;fresh(&final_dir)?;
    fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let file=stage.join("world.dat");
    let before=digest(parent,"world.dat")?;
    let mut src=File::open(&world).map_err(|e|e.to_string())?;
    let mut out=OpenOptions::new().write(true).create_new(true).open(&file).map_err(|e|e.to_string())?;
    std::io::copy(&mut src,&mut out).map_err(|e|e.to_string())?;
    out.sync_all().map_err(|e|e.to_string())?;
    drop(out);
    super::client_maintenance::closed_ports()?;
    if digest(parent,"world.dat")?!=before||digest(&stage,"world.dat")?!=before{return Err("World changed during snapshot; pending directory retained".into());}
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(stage.join("sha256.txt")).map_err(|e|e.to_string())?;
    writeln!(receipt,"{before}").and_then(|_|receipt.sync_all()).map_err(|e|e.to_string())?;
    drop(receipt);
    fresh(&final_dir)?;
    fs::rename(stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Verified world.dat snapshot: {label}. This excludes private control folders and logs.");
    Ok(())
}
fn restore(root:&Path,dev:bool,label:&str,safety:&str,confirm:&str)->Result<(),String>{
    if !id(label)||!id(safety)||label==safety||confirm!="confirm-stopped-world-restore"{return Err("Explicit stopped-world restore required".into());}
    super::client_maintenance::closed_ports()?;
    let world=super::world(root,dev);
    let parent=world.parent().ok_or("Missing world parent")?;
    let dir=parent.join("world-backups").join(label);
    unlinked(&dir.join("sha256.txt"))?;
    let mut pin=String::new();
    File::open(dir.join("sha256.txt")).map_err(|e|e.to_string())?.take(80).read_to_string(&mut pin).map_err(|e|e.to_string())?;
    let pin=pin.trim();
    if pin.len()!=64||!pin.bytes().all(|b|b.is_ascii_hexdigit())||digest(&dir,"world.dat")?!=pin{return Err("Snapshot hash mismatch".into());}
    backup(root,dev,safety)?;
    let old=digest(parent,"world.dat")?;
    let tmp=parent.join("world.dat.native-restore-tmp");
    fresh(&tmp)?;
    let mut input=File::open(dir.join("world.dat")).map_err(|e|e.to_string())?;
    let mut output=OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e|e.to_string())?;
    std::io::copy(&mut input,&mut output).map_err(|e|e.to_string())?;
    output.sync_all().map_err(|e|e.to_string())?;
    drop(output);
    super::client_maintenance::closed_ports()?;
    if digest(parent,"world.dat.native-restore-tmp")?!=pin||digest(parent,"world.dat")?!=old{return Err("Restore inputs changed; preserve temporary file and snapshots".into());}
    fs::rename(&tmp,&world).map_err(|e|e.to_string())?;
    if digest(parent,"world.dat")?!=pin{return Err("Restore verification failed; preserve safety snapshot".into());}
    println!("Restored world.dat snapshot {label}; pre-restore snapshot {safety} retained.");
    Ok(())
}
fn list(root:&Path,dev:bool)->Result<(),String>{
    let world=super::world(root,dev);
    let dir=world.parent().ok_or("Missing parent")?.join("world-backups");
    if !dir.exists(){println!("No snapshots");return Ok(());}
    unlinked(&dir)?;
    let mut names=Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e|e.to_string())?.take(10001){
        let entry=entry.map_err(|e|e.to_string())?;
        if names.len()>=10000{return Err("Snapshot listing limit".into());}
        if let Some(name)=entry.file_name().to_str(){if id(name)&&unlinked(&entry.path()).is_ok()&&entry.path().is_dir(){names.push(name.to_owned());}}
    }
    names.sort();for name in names{println!("{name}");}
    Ok(())
}
fn log_name(name:&str)->bool{
    ["server-","bots-"].iter().any(|p|name.strip_prefix(p).and_then(|s|s.strip_suffix(".log")).is_some_and(id))
}
fn logs(root:&Path)->Result<(),String>{
    let dir=under(root,"logs/windows");
    if !dir.exists(){println!("No session logs");return Ok(());}
    unlinked(&dir)?;
    let mut count=0;let mut bytes=0u64;
    for entry in fs::read_dir(&dir).map_err(|e|e.to_string())?.take(10001){
        let entry=entry.map_err(|e|e.to_string())?;
        if entry.file_name().to_str().is_some_and(log_name)&&unlinked(&entry.path()).is_ok()&&entry.path().is_file(){
            let size=entry.metadata().map_err(|e|e.to_string())?.len();bytes=bytes.saturating_add(size);count+=1;
            if count<=100{println!("{}: {} bytes",entry.file_name().to_string_lossy(),size);}
        }
    }
    println!("Managed session logs (up to 10001 entries inspected): {count}, {bytes} bytes. Archive preserves data.");
    Ok(())
}
fn archive_log(root:&Path,name:&str)->Result<(),String>{
    if !log_name(name){return Err("Only named managed session logs may be archived".into());}
    super::client_maintenance::closed_ports()?;
    let dir=under(root,"logs/windows");
    unlinked(&dir)?;
    let src=dir.join(name);unlinked(&src)?;
    if !src.is_file(){return Err("Not a regular log".into());}
    let archive=dir.join("archive");directory(&archive)?;
    let dst=archive.join(name);fresh(&dst)?;
    // No replacement even if another process creates the archive name.
    fs::hard_link(&src,&dst).map_err(|e|e.to_string())?;
    fs::remove_file(&src).map_err(|e|format!("Archive retained; original also remains: {e}"))?;
    println!("Archived {name}; no log bytes deleted. Move archive to another drive to reclaim space.");
    Ok(())
}
// A configurable, non-destructive retention policy. Keep the most recent
// N logs per role regardless of age; archive older eligible logs only.
fn retention(root:&Path,days:u64,keep:usize,apply:bool)->Result<(),String>{
    if !(1..=3650).contains(&days)||!(1..=1000).contains(&keep){return Err("Retention requires 1-3650 days and 1-1000 recent logs per role".into());}
    super::client_maintenance::closed_ports()?;
    let dir=under(root,"logs/windows");
    if !dir.exists(){println!("No managed logs");return Ok(());}
    unlinked(&dir)?;
    let now=eve_server::game_clock::clock::wall_system();
    let mut roles:[Vec<(std::time::SystemTime,String,u64)>;2]=[Vec::new(),Vec::new()];
    for (i,row) in fs::read_dir(&dir).map_err(|e|e.to_string())?.enumerate(){
        if i>=10000{return Err("Too many logs for complete retention plan; no changes".into());}
        let row=row.map_err(|e|e.to_string())?;
        let name=row.file_name();
        let Some(name)=name.to_str() else{continue;};
        if !log_name(name){continue;}
        unlinked(&row.path())?;
        let meta=row.metadata().map_err(|e|e.to_string())?;
        if !meta.is_file(){return Err("Managed log is not a regular file".into());}
        let role=usize::from(name.starts_with("bots-"));
        roles[role].push((meta.modified().map_err(|e|e.to_string())?,name.to_owned(),meta.len()));
    }
    let mut selected=Vec::new();
    for role in &mut roles{
        role.sort_by(|a,b|b.0.cmp(&a.0).then_with(||a.1.cmp(&b.1)));
        for (stamp,name,bytes) in role.iter().skip(keep){
            if now.duration_since(*stamp).is_ok_and(|d|d.as_secs()>=days*86400){
                let dst=dir.join("archive").join(name);
                if dst.exists(){return Err("Archive destination collision; no changes".into());}
                selected.push((*stamp,name.clone(),*bytes));
            }
        }
    }
    let total=selected.iter().fold(0u64,|n,x|n.saturating_add(x.2));
    println!("Retention plan: {} log(s), {total} bytes; retain newest {keep} per role and all logs younger than {days} days.",selected.len());
    if !apply{for (_,name,_) in selected.iter().take(100){println!("{name}");}return Ok(());}
    for (stamp,name,bytes) in selected{
        let path=dir.join(&name);unlinked(&path)?;
        let m=path.metadata().map_err(|e|e.to_string())?;
        if !m.is_file()||m.len()!=bytes||m.modified().map_err(|e|e.to_string())?!=stamp{return Err("Log changed during retention; stop and review".into());}
        archive_log(root,&name)?;
    }
    println!("Retention complete; no log contents deleted. Archive remains on the same drive.");
    Ok(())
}
fn preset_path(root:&Path,dev:bool)->Result<PathBuf,String>{
    let root=std::path::absolute(root).map_err(|e|e.to_string())?;
    let var=root.join("var");directory(&var)?;
    let win=var.join("windows");directory(&win)?;
    Ok(win.join(if dev{"bot-preset-dev.tsv"}else{"bot-preset-prod.tsv"}))
}
fn preset_valid(dev:bool,fields:&[&str])->bool{
    let word=|s:&str|!s.is_empty()&&s.len()<=48&&s.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'_'|b'-'));
    if dev{
        fields.len()==7&&fields[..6].iter().all(|s|word(s))&&fields[3].parse::<u32>().is_ok_and(|n|(1..=1000).contains(&n))&&(fields[6].is_empty()||fields[6].parse::<u64>().is_ok_and(|n|n>0))&&!fields[0].eq_ignore_ascii_case("all")
    }else{fields.len()==1&&(3..=16).contains(&fields[0].len())&&fields[0].bytes().all(|b|b.is_ascii_alphabetic())&&!fields[0].eq_ignore_ascii_case("all")}
}
fn preset(root:&Path,dev:bool,write:bool,fields:&[&str])->Result<(),String>{
    let path=preset_path(root,dev)?;
    if write{
        if !preset_valid(dev,fields){return Err("Invalid bot preset".into());}
        let data=format!("preset-1\n{}\n",fields.join("\t"));
        if path.exists(){unlinked(&path)?;if !path.is_file(){return Err("Invalid preset file".into());}
            if fs::read(&path).map_err(|e|e.to_string())?==data.as_bytes(){return Ok(());}
        }
        let tmp=path.with_extension("native-tmp");fresh(&tmp)?;
        let mut file=OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e|e.to_string())?;
        file.write_all(data.as_bytes()).and_then(|_|file.sync_all()).map_err(|e|e.to_string())?;
        drop(file);fs::rename(tmp,path).map_err(|e|e.to_string())?;
        println!("Preset saved. No credentials stored.");
    }else{
        unlinked(&path)?;
        let mut text=String::new();File::open(path).map_err(|e|e.to_string())?.take(1025).read_to_string(&mut text).map_err(|e|e.to_string())?;
        let raw=text.strip_prefix("preset-1\n").and_then(|s|s.strip_suffix('\n')).ok_or("Invalid preset format")?;
        if text.len()>1024||!preset_valid(dev,&raw.split('\t').collect::<Vec<_>>()){return Err("Invalid preset".into());}
        println!("{raw}");
    }
    Ok(())
}
pub(super) fn run(args:&[std::ffi::OsString])->Option<Result<(),String>>{
    let cmd=args.first()?.to_str()?;
    if !matches!(cmd,"world-backup"|"world-restore"|"world-backups"|"log-inventory"|"log-archive"|"log-retention-plan"|"log-retention-apply"|"bot-preset-read"|"bot-preset-write"){return None;}
    Some((||{
        let root=Path::new(args.get(1).ok_or("Missing root")?);
        unlinked(root)?;
        let fields=args[2..].iter().map(|s|s.to_str().ok_or("Invalid field")).collect::<Result<Vec<_>,_>>()?;
        match (cmd,fields.as_slice()){
            ("world-backup",[m,label])=>backup(root,mode(m)?,label),
            ("world-restore",[m,label,safety,confirm])=>restore(root,mode(m)?,label,safety,confirm),
            ("world-backups",[m])=>list(root,mode(m)?),
            ("log-inventory",[])=>logs(root),
            ("log-archive",[name])=>archive_log(root,name),
            ("log-retention-plan",[days,keep])=>retention(root,days.parse().map_err(|_|"Invalid days")?,keep.parse().map_err(|_|"Invalid keep count")?,false),
            ("log-retention-apply",[days,keep,"confirm-stopped-log-archive"])=>retention(root,days.parse().map_err(|_|"Invalid days")?,keep.parse().map_err(|_|"Invalid keep count")?,true),
            ("bot-preset-read",[m])=>preset(root,mode(m)?,false,&[]),
            ("bot-preset-write",[m,rest @ ..])=>preset(root,mode(m)?,true,rest),
            _=>Err("Invalid maintenance request".into()),
        }
    })())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn fixed_names_and_presets(){
        assert!(log_name("server-0123456789abcdef0123456789abcdef.log"));
        assert!(!log_name("../server.log"));
        assert!(preset_valid(true,&["Miners","red","mine","3","role","Hulk",""]));
        assert!(!preset_valid(false,&["all"]));
        assert!(!preset_valid(true,&["Miners","red","mine","1001","role","Hulk",""]));
    }
}
