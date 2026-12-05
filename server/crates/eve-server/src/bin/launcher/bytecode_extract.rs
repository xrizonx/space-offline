//! Inert local bytecode extraction from the pinned stored ZIP / zlib archive.
//! Output is data only: nothing is imported or executed. The caller owns a
//! fresh disposable stage, verifies source provenance, and publishes it.
use super::{client_verify::{crc32,le16,le32,span,verify_manifest},unlinked};
use std::collections::{BTreeMap,BTreeSet};
use std::fs::{self,File,OpenOptions};
use std::io::{Read,Write};
use std::path::{Path,PathBuf};

const MAX_ARCHIVE:u64=64*1024*1024;
const MAX_MEMBER:usize=32*1024*1024;
const MAX_TOTAL:u64=2*1024*1024*1024;
const MAX_FILES:usize=30000;

#[derive(Debug)]
struct Entry{rel:String,offset:usize,length:usize,crc:u32}

fn portable(name:&str)->Result<String,String>{
    if !name.is_ascii() || !name.ends_with(".pyj") || name.len()>1024 {
        return Err("Unsupported or unsafe archive member name".into());
    }
    for part in name.split('/'){
        let stem=part.split('.').next().unwrap_or("").to_ascii_uppercase();
        let reserved=matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")
            || (stem.len()==4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && matches!(stem.as_bytes()[3],b'1'..=b'9'));
        if part.is_empty() || part=="." || part==".." || part.ends_with([' ','.'])
            || part.len()>255 || reserved
            || part.bytes().any(|b|b<32 || b==127 || b"\\<>:\"|?*".contains(&b)){
            return Err("Unsafe Windows archive path".into());
        }
    }
    Ok(format!("{}.pyc",&name[..name.len()-4]))
}

fn inventory(data:&[u8])->Result<(BTreeMap<String,Entry>,usize),String>{
    let end=data.windows(4).rposition(|w|w==b"PK\x05\x06").ok_or("Archive end record missing")?;
    span(data,end,22)?;
    if le16(data,end+4)?!=0 || le16(data,end+6)?!=0 || le16(data,end+8)?!=le16(data,end+10)?
        || end+22+le16(data,end+20)?!=data.len(){
        return Err("Unsupported multi-disk or malformed ZIP archive".into());
    }
    let n=le16(data,end+10)?;
    let start=le32(data,end+16)?;
    let finish=start.checked_add(le32(data,end+12)?).ok_or("Archive directory overflow")?;
    if finish>end{return Err("Archive directory outside archive".into());}
    let mut p=start;
    let mut selected=BTreeMap::<String,Entry>::new();
    let mut dirs=BTreeSet::new();
    let mut spelling=BTreeMap::<String,String>::new();
    let mut entries=0;
    for _ in 0..n{
        if p.checked_add(46).is_none_or(|x|x>finish) || span(data,p,4)?!=b"PK\x01\x02"{
            return Err("Invalid central directory record".into());
        }
        let nl=le16(data,p+28)?;
        let next=p.checked_add(46+nl+le16(data,p+30)?+le16(data,p+32)?).ok_or("Central directory overflow")?;
        if next>finish{return Err("Truncated central directory".into());}
        let name=span(data,p+46,nl)?;
        if name.ends_with(b".pyj"){
            entries+=1;
            if entries>MAX_FILES{return Err("Too many archive bytecode entries".into());}
            let name=std::str::from_utf8(name).map_err(|_|"Unsupported bytecode filename encoding")?;
            let rel=portable(name)?;
            // The pinned archive uses ZIP_STORED containing a zlib stream.
            // Refuse encrypted, ZIP64, data descriptor or unsupported methods.
            let flags=le16(data,p+8)?;
            let length=le32(data,p+20)?;
            let crc=le32(data,p+16)? as u32;
            let mode=(le32(data,p+38)?>>16)&0o170000;
            if flags&!0x800!=0 || le16(data,p+10)?!=0 || le16(data,p+34)?!=0
                || length==0 || length>MAX_MEMBER || le32(data,p+24)?!=length
                || !matches!(mode,0|0o100000){
                return Err(format!("Unsupported or nonregular archive member: {name}"));
            }
            let lo=le32(data,p+42)?;
            if lo.checked_add(30).is_none_or(|x|x>start) || span(data,lo,4)?!=b"PK\x03\x04"
                || le16(data,lo+6)?!=flags || le16(data,lo+8)?!=0
                || le32(data,lo+14)? as u32!=crc || le32(data,lo+18)?!=length || le32(data,lo+22)?!=length{
                return Err(format!("Archive local/central headers disagree: {name}"));
            }
            let local_len=le16(data,lo+26)?;
            if span(data,lo+30,local_len)?!=name.as_bytes(){return Err("Local member filename mismatch".into());}
            let offset=lo.checked_add(30+local_len+le16(data,lo+28)?).ok_or("Archive member offset overflow")?;
            if offset.checked_add(length).is_none_or(|x|x>start){return Err("Member overlaps central directory".into());}
            let folded=rel.to_ascii_lowercase();
            let parts:Vec<_>=rel.split('/').collect();
            if dirs.contains(&folded){return Err("Archive file/directory collision".into());}
            let mut parent=String::new();
            let mut canonical=String::new();
            for part in &parts[..parts.len()-1]{
                if !parent.is_empty(){parent.push('/');canonical.push('/');}
                parent.push_str(&part.to_ascii_lowercase());
                if selected.contains_key(&parent){return Err("Archive file/directory collision".into());}
                dirs.insert(parent.clone());
                let spelling=spelling.entry(parent.clone()).or_insert_with(||(*part).to_owned());
                canonical.push_str(spelling);
            }
            if !canonical.is_empty(){canonical.push('/');}
            canonical.push_str(parts.last().unwrap());
            // Final exact/case alias wins, matching the existing Windows extractor.
            selected.insert(folded,Entry{rel:canonical,offset,length,crc});
        }
        p=next;
    }
    if p!=finish || selected.is_empty(){return Err("Invalid or empty bytecode inventory".into());}
    // No chosen member may overlap another chosen member's body.
    let mut ranges:Vec<_>=selected.values().map(|e|(e.offset,e.offset+e.length)).collect();
    ranges.sort_unstable();
    if ranges.windows(2).any(|w|w[0].1>w[1].0){return Err("Overlapping selected archive members".into());}
    Ok((selected,entries))
}

fn unpack(source:&Path,stage:&Path)->Result<usize,String>{
    unlinked(source)?;unlinked(stage)?;
    if !source.is_file() || !stage.is_dir() || fs::read_dir(stage).map_err(|e|e.to_string())?.next().is_some(){
        return Err("Archive must be regular and bytecode stage fresh and empty".into());
    }
    let mut data=Vec::new();
    File::open(source).map_err(|e|e.to_string())?.take(MAX_ARCHIVE+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
    if data.len() as u64>MAX_ARCHIVE{return Err("Archive exceeds extraction bound".into());}
    let (selected,entries)=inventory(&data)?;
    eprintln!("Native inventory: {entries} bytecode entries, {} unique, {} shadowed",selected.len(),entries-selected.len());
    let mut total=0_u64;
    for (i,entry) in selected.values().enumerate(){
        let compressed=span(&data,entry.offset,entry.length)?;
        if crc32(compressed)!=entry.crc{return Err(format!("Archive CRC mismatch: {}",entry.rel));}
        let raw=eve_inflate::inflate_zlib_capped(compressed,MAX_MEMBER)
            .map_err(|_|format!("Invalid local bytecode stream: {}",entry.rel))?;
        if raw.is_empty(){return Err(format!("Empty local bytecode: {}",entry.rel));}
        total=total.checked_add(raw.len() as u64).ok_or("Bytecode size overflow")?;
        if total>MAX_TOTAL{return Err("Total extracted bytecode exceeds bound".into());}
        let target=stage.join(&entry.rel);
        let mut parent=PathBuf::from(stage);
        let parts:Vec<_>=entry.rel.split('/').collect();
        for part in &parts[..parts.len()-1]{
            parent.push(part);
            match fs::create_dir(&parent){
                Ok(())=>{},
                Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},
                Err(e)=>return Err(e.to_string()),
            }
            unlinked(&parent)?;
            if !parent.is_dir(){return Err("Extraction parent is not a directory".into());}
        }
        let mut file=OpenOptions::new().write(true).create_new(true).open(target).map_err(|e|e.to_string())?;
        file.write_all(&raw).map_err(|e|e.to_string())?;
        if (i+1)%1000==0{eprintln!("Native bytecode: {}/{} files",i+1,selected.len());}
    }
    Ok(selected.len())
}

pub(super) fn run(root:&Path,client:&Path,stage:&Path)->Result<(),String>{
    verify_manifest(root,client)?;
    unlinked(stage)?;
    let stage=stage.canonicalize().map_err(|e|e.to_string())?;
    let out=root.join("out");
    unlinked(&out)?;
    let out=out.canonicalize().map_err(|e|e.to_string())?;
    let parent=stage.parent().ok_or("Missing stage parent")?;
    if stage.file_name().and_then(|n|n.to_str())!=Some("pyc")
        || !parent.file_name().and_then(|n|n.to_str()).is_some_and(|s|s.starts_with(".pyc-stage-"))
        || parent.parent()!=Some(out.as_path()){
        return Err("Native extraction requires the existing disposable local stage".into());
    }
    // Pin archive identity before extraction. The wrapper also rechecks the
    // whole archive immediately before publishing the staged directory.
    let archive=client.join("code.ccp");
    let hash=super::bundle_verify::digest(client,"code.ccp")?;
    let pin=super::client_verify::FILES.iter().find(|p|p.0=="code.ccp").ok_or("Archive pin missing")?;
    if hash!=pin.1 && super::client_verify::canonical_file(&archive)?!=pin.2{
        return Err("Local archive is not a pinned stock or prepared copy".into());
    }
    println!("{}",unpack(&archive,&stage)?);
    Ok(())
}

// Fixture operates on synthetic archive and a caller-created empty stage only.
pub(super) fn fixture(source:&Path,stage:&Path)->Result<(),String>{
    println!("{}",unpack(source,stage)?);
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn windows_path_rules(){
        assert_eq!(portable("folder/A.pyj").unwrap(),"folder/A.pyc");
        for name in ["../escape.pyj","C:/escape.pyj","a//b.pyj","a/./b.pyj","CON.pyj","dir./x.pyj","a\\b.pyj","/a.pyj","COM1/a.pyj","a/é.pyj"]{
            assert!(portable(name).is_err(),"{name}");
        }
    }
}
