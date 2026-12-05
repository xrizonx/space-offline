//! Read-only verification of the already prepared pinned offline client.
//! The archive canonical hash follows tools/eve_patch.py's ccp_canon:
//! zero target slots and header CRC/size fields, then append raw member hashes.
//! No client bytes are included, no patch applied, no original file modified.
use super::{bundle_verify::{digest, rel_path}, sha256::Sha256, unlinked};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

const MANIFEST: &[u8] = include_bytes!("../../../../../../tools/patches/3720952.json");
pub(super) const FILES: &[(&str,&str,&str,bool)] = &[
    ("bin64/blue.dll", "b0f414928f17d745d0f84b21babdf81f3f80f37ff5ef5ccaf52111bd96989518", "6e7a147623aa5be03f856959b6ccb11c1111d0884953fd3ebd96b0f5c421da1a", false),
    ("start.ini", "37d10cbd7bfbb5d69b1f234afd72661bffe0a06b490083d6e712594d13ea2899", "474f46c83c735c316294d450571a9d3e8264c6c8b2c9419034dbbdcdf223a5d9", false),
    ("bin64/exefile.exe", "0576f516229b54fa20c38c2b2f08ba7543be2c99c85a5de30890597fa510bc0b", "3e28b2625083b490225fba08bf426b4ba38c364a0b2919bed5da7aa569d3bf13", false),
    ("bin64/launchdarkly_stackless_client_sdk.pyd", "638326cfa4b3939fc4bbe39355325070926c1a2583dbdf4155162d94b3b6b1ea", "7e34b8475f9283049ce26416baeb426ca468f5e3ca300a6a6c2de383ef06de7e", false),
    ("code.ccp", "bb7e901a198af51c8a5578e8689cc9bb8eab1497e97f80db165606aa9ba5c236", "198d353c15365848f6964deb3609f368cec47bf957528c0a5490bdca98b1a4b8", true),
    ("bin64/_trinity_dx12.dll", "7122458d26214e770919e2ca59fefa3628df82b11c13b45217cca2cf6dd7704f", "1ac433a2e97d72954415d551f7257369cdcef3d7a7a38a3125d189cc29a86a42", false),
];
struct Member<'a> { name: &'a str, slot: usize, raw_hash: &'a str }
const MEMBERS: &[Member<'static>] = &[
    Member { name: "autoexec_client_core.pyj", slot: 4263, raw_hash: "d9daabcbc95e43cb33604d7aaa3eaff4ec2532487d0d324b8c54a1272db1c988" },
    Member { name: "carbon/common/lib/autoexec_client_core.pyj", slot: 4263, raw_hash: "d9daabcbc95e43cb33604d7aaa3eaff4ec2532487d0d324b8c54a1272db1c988" },
    Member { name: "remotefilecache/__init__.pyj", slot: 2678, raw_hash: "028ccda6aa49c127574873b3c95c4e7112129c4082e3868426f42606f5d0e093" },
    Member { name: "monolithipify/__init__.pyj", slot: 578, raw_hash: "78822afe9d3671411343b33624aa81fbb44fc5997293700352b8ee9dcedc08b6" },
    Member { name: "charactercreator/client/characterCreationMetrics.pyj", slot: 3056, raw_hash: "e603d95f5f4e430ac3b41715d98675ae79aeaf065c4a5ac7ba768fa80810c3eb" },
    Member { name: "eve/client/script/ui/services/bugReporting.pyj", slot: 21882, raw_hash: "44d539980f597c035c5bc6382943a07c4ff5f8d6ce877d685c7b4dc0ec818dae" },
    Member { name: "victoriametrics/metrics_reporter.pyj", slot: 1844, raw_hash: "a380e9229749a231b473aeccaa01561b77df5d34e4e3d67efe3f54d24afd6149" },
    Member { name: "publicGateway/grpc/connectionConfig.pyj", slot: 993, raw_hash: "b6a18b7346638358c5d2313844df5b1d2962a5baf1f3b368a4a65f9786e2efa2" },
];
const RESOURCE_INDEXES: &[&str] = &["resfileindex.txt", "resfileindex_Windows.txt"];
const ARCHIVE_SIZE: usize = 32383830;
const MAX_RAW: usize = 16 * 1024 * 1024;
const MAX_ROW: u64 = 4 * 1024 * 1024;

pub(super) fn le16(data: &[u8], p: usize) -> Result<usize,String> {
    Ok(u16::from_le_bytes(data.get(p..p+2).ok_or("Truncated archive field")?.try_into().unwrap()) as usize)
}
pub(super) fn le32(data: &[u8], p: usize) -> Result<usize,String> {
    Ok(u32::from_le_bytes(data.get(p..p+4).ok_or("Truncated archive field")?.try_into().unwrap()) as usize)
}
pub(super) fn span(data: &[u8], p: usize, n: usize) -> Result<&[u8],String> {
    data.get(p..p.checked_add(n).ok_or("Archive offset overflow")?).ok_or("Truncated archive range".into())
}
pub(super) fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 { crc = (crc >> 1) ^ (0xedb88320 & 0_u32.wrapping_sub(crc & 1)); }
    }
    !crc
}
fn hex_bytes(s: &str) -> Result<Vec<u8>,String> {
    if s.len()!=64 || !s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err("Invalid SHA-256 digest".into());
    }
    (0..64).step_by(2).map(|i|u8::from_str_radix(&s[i..i+2],16).map_err(|_|"Invalid digest".into())).collect()
}
pub(super) fn sha(data: &[u8])->String { let mut h=Sha256::new();h.update(data);h.finish() }

fn canonical(data: &[u8], members: &[Member<'_>]) -> Result<String,String> {
    let end = data.windows(4).rposition(|w|w==b"PK\x05\x06").ok_or("Missing archive end record")?;
    span(data,end,22)?;
    if le16(data,end+4)?!=0 || le16(data,end+6)?!=0 || le16(data,end+8)?!=le16(data,end+10)?
        || le16(data,end+20)?!=0 || end+22!=data.len() {
        return Err("Unsupported archive end record".into());
    }
    let n=le16(data,end+10)?;
    let cd_start=le32(data,end+16)?;
    let cd_end=cd_start.checked_add(le32(data,end+12)?).ok_or("Archive directory overflow")?;
    if cd_end>end { return Err("Invalid archive directory".into()); }
    let mut p=cd_start;
    let mut found:BTreeMap<&str,usize>=BTreeMap::new();
    for _ in 0..n {
        if p.checked_add(46).is_none_or(|x|x>cd_end) || span(data,p,4)?!=b"PK\x01\x02" {
            return Err("Invalid archive central record".into());
        }
        let nl=le16(data,p+28)?;
        let next=p.checked_add(46+nl+le16(data,p+30)?+le16(data,p+32)?).ok_or("Archive offset overflow")?;
        if next>cd_end { return Err("Truncated archive central record".into()); }
        let name=span(data,p+46,nl)?;
        for m in members {
            if name==m.name.as_bytes() && found.insert(m.name,p).is_some() {
                return Err("Duplicate target archive member".into());
            }
        }
        p=next;
    }
    if p!=cd_end { return Err("Archive directory length mismatch".into()); }
    let mut zero=Vec::with_capacity(members.len()*3);
    let mut tails=Vec::with_capacity(members.len()*32);
    for m in members {
        let cd=*found.get(m.name).ok_or("Target archive member missing")?;
        let lo=le32(data,cd+42)?;
        if lo.checked_add(30).is_none_or(|x|x>cd_start) || span(data,lo,4)?!=b"PK\x03\x04"
            || le16(data,cd+8)?!=0 || le16(data,cd+10)?!=0 || le16(data,lo+6)?!=0 || le16(data,lo+8)?!=0 {
            return Err("Invalid target archive local record".into());
        }
        let nl=le16(data,lo+26)?;
        if span(data,lo+30,nl)?!=m.name.as_bytes() { return Err("Archive member name mismatch".into()); }
        let body=lo.checked_add(30+nl+le16(data,lo+28)?).ok_or("Archive body overflow")?;
        let end_slot=body.checked_add(m.slot).ok_or("Archive slot overflow")?;
        let cs=le32(data,cd+20)?;
        let crc=le32(data,cd+16)?;
        if end_slot>cd_start || cs==0 || cs>m.slot || le32(data,cd+24)?!=cs
            || le32(data,lo+18)?!=cs || le32(data,lo+22)?!=cs || le32(data,lo+14)?!=crc {
            return Err("Target archive member sizes or headers disagree".into());
        }
        let compressed=span(data,body,cs)?;
        if span(data,body+cs,m.slot-cs)?.iter().any(|&b|b!=0) || crc32(compressed) as usize!=crc {
            return Err("Target archive member CRC or slot padding mismatch".into());
        }
        let raw=eve_inflate::inflate_zlib_capped(compressed,MAX_RAW).map_err(|_|"Invalid target zlib stream")?;
        if sha(&raw)!=m.raw_hash { return Err("Inflated archive member hash mismatch".into()); }
        tails.extend(hex_bytes(m.raw_hash)?);
        zero.extend([(lo+14,lo+26),(cd+16,cd+28),(body,end_slot)]);
    }
    zero.sort_unstable();
    let mut h=Sha256::new();
    let mut last=0;
    const Z:[u8;4096]=[0;4096];
    for (start,end) in zero {
        if start<last || end<start || end>data.len() { return Err("Overlapping archive canonical ranges".into()); }
        h.update(&data[last..start]);
        let mut n=end-start;
        while n>0 { let chunk=n.min(Z.len());h.update(&Z[..chunk]);n-=chunk; }
        last=end;
    }
    h.update(&data[last..]); h.update(&tails);
    Ok(h.finish())
}
fn read_archive(path: &Path, expected: usize) -> Result<Vec<u8>,String> {
    unlinked(path)?;
    if !path.is_file() { return Err("Archive not regular".into()); }
    let mut data=Vec::new();
    File::open(path).map_err(|e|e.to_string())?.take(expected as u64+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
    if data.len()!=expected { return Err("Archive size mismatch".into()); }
    Ok(data)
}
fn verify_resources(client: &Path)->Result<u64,String> {
    let root=client.parent().ok_or("Missing resource parent")?.join("ResFiles");
    unlinked(&root)?;
    let mut count=0_u64;
    for index in RESOURCE_INDEXES {
        let mut reader=BufReader::new(File::open(rel_path(client,index)?).map_err(|e|e.to_string())?);
        let mut row=String::new();
        loop {
            row.clear();
            let n=(&mut reader).take(MAX_ROW+1).read_line(&mut row).map_err(|e|e.to_string())?;
            if n==0 {break;}
            if n as u64>MAX_ROW {return Err("Resource index line exceeds limit".into());}
            let fields:Vec<_>=row.trim_end_matches(['\r','\n']).split(',').collect();
            if fields.len()<4 {continue;}
            let size=fields[3].parse::<u64>().map_err(|_|"Invalid resource size record")?;
            let path=rel_path(&root,fields[1])?;
            if path.metadata().map_err(|e|e.to_string())?.len()!=size {
                return Err("Local resource cache file size mismatch".into());
            }
            count=count.checked_add(1).ok_or("Resource count overflow")?;
        }
    }
    if count==0 { return Err("Empty resource indexes".into()); }
    Ok(count)
}

pub(super) fn verify_manifest(root: &Path, client: &Path)->Result<(),String> {
    super::client_runtime::check_client(root,client)?;
    let local=rel_path(root,"tools/patches/3720952.json")?;
    let mut bytes=Vec::new();
    File::open(local).map_err(|e|e.to_string())?.take(MANIFEST.len() as u64+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes!=MANIFEST {return Err("Pinned client manifest differs from compiled contract".into());}
    Ok(())
}
pub(super) fn canonical_bytes(data:&[u8])->Result<String,String>{
    if data.len()!=ARCHIVE_SIZE{return Err("Archive size mismatch".into());}
    canonical(data,MEMBERS)
}
pub(super) fn canonical_file(path:&Path)->Result<String,String> {
    canonical(&read_archive(path,ARCHIVE_SIZE)?,MEMBERS)
}
pub(super) fn verify(root: &Path, client: &Path)->Result<u64,String> {
    verify_manifest(root,client)?;
    for &(rel,stock,patched,archive) in FILES {
        let current=rel_path(client,rel)?;
        let backup=format!("{rel}.eveoffline-orig");
        if digest(client,&backup)?!=stock {return Err(format!("Original backup hash mismatch: {rel}"));}
        let actual=if archive {canonical_file(&current)?} else {digest(client,rel)?};
        if actual!=patched {return Err(format!("Prepared client hash mismatch: {rel}"));}
    }
    verify_resources(client)
}
pub(super) fn run(root: &Path, client: &Path)->Result<(),String> {
    let count=verify(root,client)?;
    println!("Verified pinned client files, original backups and {count} local resource records");
    Ok(())
}

// Synthetic archive test interface only; production always uses compiled pins.
pub(super) fn fixture(path:&Path,name:&str,slot:usize,raw_hash:&str,expected:&str)->Result<(),String>{
    if slot==0 || slot>65536 {return Err("Invalid fixture slot".into());}
    unlinked(path)?;
    let len=path.metadata().map_err(|e|e.to_string())?.len();
    if len==0 || len>1024*1024 {return Err("Fixture archive too large".into());}
    let data=read_archive(path,len as usize)?;
    if canonical(&data,&[Member{name,slot,raw_hash}])?!=expected {return Err("Fixture canonical hash mismatch".into());}
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn crc_and_sha_vectors(){
        assert_eq!(crc32(b"123456789"),0xcbf43926);
        assert_eq!(sha(b"abc"),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(canonical(b"not an archive",&[]).is_err());
    }
}
