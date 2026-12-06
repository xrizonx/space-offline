//! Read-only pinned content integrity. Matches tools/content.py manifest
//! rules and selected client source provenance; patch verification stays separate.
use super::{under, unlinked, sha256::Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
const MAX_MANIFEST: u64 = 16 * 1024 * 1024;
const MAX_LINE: u64 = 4 * 1024 * 1024;
const MAX_RECORDS: usize = 200_000;
const CORE: [&str;5] = ["universe/celestials.tsv","belts/rocks.tsv","planets/pi-statics.tsv","types/typedata.tsv","types/skills.tsv"];
const READERS: [&str;9] = ["fsd","dogma","pyd_schema","loctable","celestials","asteroids","pi_statics","typedata","skills"];

fn hex(s: &str, n: usize) -> bool {
    s.len()==n && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
pub(super) fn rel_path(root: &Path, rel: &str) -> Result<PathBuf,String> {
    if rel.is_empty() || rel.contains(['\\', ':']) || rel.split('/').any(|part|
        part.is_empty() || part=="." || part==".." || part.ends_with([' ', '.']) ||
        part.chars().any(|c| c.is_control())) {
        return Err("Invalid relative manifest path".into());
    }
    let path=under(root,rel);
    unlinked(&path)?;
    if !path.is_file() { return Err("Manifest file missing or nonregular".into()); }
    Ok(path)
}
fn open(root: &Path, rel: &str) -> Result<File,String> {
    File::open(rel_path(root,rel)?).map_err(|e|e.to_string())
}
pub(super) fn digest(root: &Path, rel: &str) -> Result<String,String> {
    let mut h=Sha256::new(); h.reader(open(root,rel)?).map_err(|e|e.to_string())?;
    Ok(h.finish())
}
fn extractor(root: &Path) -> Result<String,String> {
    let tools=root.join("tools");
    unlinked(&tools)?;
    let mut paths=BTreeSet::new();
    for entry in fs::read_dir(&tools).map_err(|e|e.to_string())? {
        let entry=entry.map_err(|e|e.to_string())?;
        let name=entry.file_name();
        if let Some(name)=name.to_str() {
            if name.starts_with("content") && name.ends_with(".py") && entry.path().is_file() {
                paths.insert(format!("tools/{name}"));
            }
        }
    }
    for reader in READERS {
        let name=format!("tools/{reader}.py");
        if root.join(&name).is_file() { paths.insert(name); }
    }
    if !paths.contains("tools/content.py") { return Err("Content extractor missing".into()); }
    let mut h=Sha256::new();
    for rel in paths { h.reader(open(root,&rel)?).map_err(|e|e.to_string())?; }
    Ok(h.finish())
}
pub(super) fn file_rows(root: &Path, rel: &str) -> Result<(u64,String),String> {
    let mut reader=BufReader::with_capacity(65536,open(root,rel)?);
    let mut buf=Vec::new();
    let mut hash=Sha256::new();
    let mut rows=0_u64;
    loop {
        buf.clear();
        let n=(&mut reader).take(MAX_LINE+1).read_until(b'\n',&mut buf).map_err(|e|e.to_string())?;
        if n==0 { break; }
        if n as u64>MAX_LINE { return Err("Bundle data row exceeds limit".into()); }
        hash.update(&buf);
        let row=std::str::from_utf8(&buf).map_err(|_|"Invalid bundle UTF-8")?;
        // Generated bundles use LF; accept CRLF as Python universal newline does.
        let row=row.strip_suffix('\n').unwrap_or(row);
        let row=row.strip_suffix('\r').unwrap_or(row);
        if row.contains('\r') { return Err("Unexpected bare CR in bundle row".into()); }
        if !row.is_empty() && !row.starts_with('#') { rows=rows.checked_add(1).ok_or("Row count overflow")?; }
    }
    Ok((rows,hash.finish()))
}

fn client_sources(root: &Path, client: &Path, sources: &BTreeMap<&str,&str>) -> Result<(),String> {
    super::client_runtime::check_client(root,client)?;
    let provenance=under(root,"out/pyc-source.sha256");
    match fs::symlink_metadata(&provenance) {
        Ok(_) => {
            let mut expected=String::new();
            open(root,"out/pyc-source.sha256")?.take(257).read_to_string(&mut expected).map_err(|_|"Invalid bytecode provenance")?;
            let expected=expected.trim();
            if !hex(expected,64) || digest(client,"code.ccp")?!=expected {
                return Err("Local code.ccp changed since extraction; prepare content again".into());
            }
        }
        Err(e) if e.kind()==std::io::ErrorKind::NotFound => {
            if sources.keys().any(|name|name.starts_with("pyc:")) {
                return Err("Missing local bytecode provenance; prepare content again".into());
            }
        }
        Err(e) => return Err(e.to_string()),
    }
    let resources=client.parent().ok_or("Missing resource parent")?.join("ResFiles");
    unlinked(&resources)?;
    let mut reader=BufReader::with_capacity(65536,open(client,"resfileindex.txt")?);
    let mut row=String::new();
    let mut matched=BTreeSet::new();
    // Match the recorded resource MD5 against the selected local index.
    // This is not a full resource-cache hash scan, just as in the legacy tool.
    loop {
        row.clear();
        let n=(&mut reader).take(MAX_LINE+1).read_line(&mut row).map_err(|e|e.to_string())?;
        if n==0 { break; }
        if n as u64>MAX_LINE { return Err("Resource index line exceeds limit".into()); }
        let cols: Vec<_>=row.trim().split(',').collect();
        if cols.len()<5 { continue; }
        if let Some(checksum)=sources.get(cols[0]) {
            if !matched.insert(cols[0].to_owned()) || !cols[2].eq_ignore_ascii_case(checksum) {
                return Err("Duplicate or changed selected client resource index record".into());
            }
            rel_path(&resources,cols[1])?;
        }
    }
    for (resource,checksum) in sources {
        if let Some(rel)=resource.strip_prefix("pyc:") {
            let actual=super::md5::digest(open(&under(root,"out/pyc"),rel)?).map_err(|e|e.to_string())?;
            if !actual.eq_ignore_ascii_case(checksum) {
                return Err("Unpacked client code changed; re-extract".into());
            }
        } else if !matched.contains(*resource) {
            return Err("Selected client resource index differs from the bundle".into());
        }
    }
    Ok(())
}

pub(super) fn verified_inventory(root: &Path, client: Option<&Path>, full: bool) -> Result<BTreeSet<String>,String> {
    let root=std::path::absolute(root).map_err(|e|e.to_string())?;
    let bundle=under(&root,"out/content");
    unlinked(&bundle)?;
    let pending=under(&root,"out/content-preparation.pending");
    match fs::symlink_metadata(&pending) {
        Ok(_) => return Err("Content preparation is pending; run Prepare / repair first".into()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound => {},
        Err(e) => return Err(e.to_string()),
    }
    let mut manifest=String::new();
    open(&bundle,"MANIFEST.tsv")?.take(MAX_MANIFEST+1).read_to_string(&mut manifest).map_err(|e|e.to_string())?;
    if manifest.len() as u64>MAX_MANIFEST { return Err("Content manifest exceeds limit".into()); }
    let mut meta=BTreeMap::new();
    let mut files=BTreeMap::new();
    let mut inputs=BTreeMap::new();
    let mut sources=BTreeMap::new();
    let mut casefold=BTreeSet::new();
    let mut record_count=0;
    for line in manifest.lines() {
        if line.is_empty() || line.starts_with('#') { continue; }
        record_count+=1;
        if record_count>MAX_RECORDS || line.len()>MAX_LINE as usize { return Err("Manifest record limit exceeded".into()); }
        let cols: Vec<_>=line.split('\t').collect();
        match cols.as_slice() {
            [name,value] if ["format","client_build","extractor","systems","data_hash"].contains(name) => {
                if meta.insert(*name,*value).is_some() { return Err("Duplicate manifest metadata".into()); }
            }
            ["file",rel,count,checksum,_sources] => {
                if !hex(checksum,64) || !casefold.insert(rel.to_lowercase()) ||
                    count.is_empty() || !count.bytes().all(|b|b.is_ascii_digit()) {
                    return Err("Invalid or duplicate manifest file".into());
                }
                let rows=count.parse::<u64>().map_err(|_|"Invalid file row count")?;
                files.insert(*rel,(rows,*checksum));
            }
            ["input",rel,checksum] => {
                if !hex(checksum,64) || inputs.insert(*rel,*checksum).is_some() { return Err("Invalid or duplicate authored input".into()); }
            }
            ["source",name,checksum] => {
                if name.is_empty() || !hex(&checksum.to_ascii_lowercase(),32) || sources.insert(*name,*checksum).is_some() {
                    return Err("Invalid or duplicate content source".into());
                }
            }
            _ => return Err("Unknown or malformed content manifest record".into()),
        }
    }
    if meta.get("format").and_then(|x|x.split('.').next())!=Some("1") ||
       meta.get("client_build")!=Some(&"3720952") || meta.get("systems")!=Some(&"all") ||
       meta.get("extractor").is_none_or(|v|!hex(v,64)) ||
       CORE.iter().any(|name|!files.contains_key(name)) {
        return Err("Missing, partial or stale pinned content manifest".into());
    }
    if extractor(&root)?!=meta["extractor"] { return Err("Content extractor changed; re-extract".into()); }
    let mut combined=Sha256::new();
    for (rel,(count,checksum)) in &files {
        if full {
            let (actual_rows,actual_hash)=file_rows(&bundle,rel)?;
            if actual_rows!=*count || actual_hash!=*checksum {
                return Err(format!("Content file integrity mismatch: {rel}"));
            }
        }
        combined.update(rel.as_bytes()); combined.update(b"\t"); combined.update(checksum.as_bytes()); combined.update(b"\n");
    }
    if let Some(checksum)=meta.get("data_hash") {
        if !hex(checksum,64) || combined.finish()!=*checksum { return Err("Content data_hash mismatch".into()); }
    }
    for (rel,checksum) in inputs {
        if digest(&root,rel)?!=checksum { return Err("Authored input changed; re-extract".into()); }
    }
    if let Some(client)=client { client_sources(&root,client,&sources)?; }
    Ok(files.keys().map(|rel|(*rel).to_owned()).collect())
}
pub(super) fn verify(root: &Path, client: Option<&Path>, full: bool) -> Result<usize,String> {
    Ok(verified_inventory(root,client,full)?.len())
}
pub(super) fn run(root: &Path) -> Result<(),String> {
    let count=verify(root,None,true)?;
    println!("Verified {count} pinned content files, rows, hashes and authored inputs");
    Ok(())
}
pub(super) fn run_client(root: &Path, client: &Path, full: bool) -> Result<(),String> {
    verify(root,Some(client),full)?;
    println!("Verified pinned client source provenance and authored inputs");
    Ok(())
}
