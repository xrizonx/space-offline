//! First bounded semantic cFSD reader. Layout facts from tools/fsd.py
//! CFSD_COLUMNS (pinned groups and categories); no client code is executed.
//! Outputs a separate operator-owned local staging directory, NOT a full
//! runtime content bundle. No extracted rows in source, tests or stdout.
use std::{collections::{BTreeMap,BTreeSet},fs::{self,File,OpenOptions},io::{BufRead,BufReader,Read,Write},path::Path};
use super::{unlinked,fresh,bundle_verify::rel_path};
const GROUPS:&str="res:/staticdata/groups.fsdbinary";
const CATEGORIES:&str="res:/staticdata/categories.fsdbinary";
const CAP:u64=32*1024*1024;
const MAX_ROWS:usize=500_000;
fn u32_at(data:&[u8],at:usize)->Result<u32,String>{
    let end=at.checked_add(4).ok_or("cFSD offset overflow")?;
    Ok(u32::from_le_bytes(data.get(at..end).ok_or("Truncated cFSD scalar")?.try_into().unwrap()))
}
fn usize_at(data:&[u8],at:usize)->Result<usize,String>{
    let end=at.checked_add(8).ok_or("cFSD offset overflow")?;
    let n=u64::from_le_bytes(data.get(at..end).ok_or("Truncated cFSD offset")?.try_into().unwrap());
    usize::try_from(n).map_err(|_|"cFSD integer exceeds platform bound".into())
}
#[derive(Clone,Copy)]
enum Kind{Group,Category}
impl Kind{
    fn layout(self)->(usize,usize,usize){match self{Self::Group=>(32,8,12),Self::Category=>(40,16,20)}}
}
#[derive(Debug,PartialEq,Eq)]
struct Row{id:u32,category:Option<u32>,name_id:u32}
fn parse(raw:&[u8],kind:Kind)->Result<Vec<Row>,String>{
    if raw.len() as u64>CAP||raw.len()<56{return Err("cFSD size outside bound".into());}
    let data=&raw[32..];
    if usize_at(raw,24)?!=data.len(){return Err("cFSD payload length mismatch".into());}
    let header=usize_at(data,0)?;
    let rows=usize_at(data,8)?;
    let buckets=usize_at(data,16)?;
    if !(24..=4096).contains(&header)||rows==0||rows>MAX_ROWS||buckets==0||buckets>(1<<22){return Err("Unsupported cFSD header or count".into());}
    let first=header.checked_add(buckets.checked_mul(8).ok_or("Bucket table overflow")?).and_then(|n|n.checked_add(8)).ok_or("Bucket table overflow")?;
    if first>data.len()||usize_at(data,header)?!=first{return Err("Invalid cFSD first bucket".into());}
    let (stride,repeated,name_at)=kind.layout();
    let mut out=Vec::with_capacity(rows);
    for b in 0..buckets{
        let offset=usize_at(data,header+b*8)?;
        let end=if b+1<buckets{usize_at(data,header+(b+1)*8)?}else{data.len()};
        if offset<first||offset>end||end>data.len(){return Err("Invalid cFSD bucket ordering".into());}
        let count=usize_at(data,offset-8)?;
        if count>rows-out.len(){return Err("cFSD bucket count exceeds row count".into());}
        let stop=offset.checked_add(count.checked_mul(stride).ok_or("cFSD row span overflow")?).ok_or("cFSD row span overflow")?;
        if stop>end||(count>0&&b+1<buckets&&stop>end.saturating_sub(8)){return Err("cFSD fixed records exceed bucket".into());}
        let mut previous=None;
        for i in 0..count{
            let row=offset+i*stride;
            let id=u32_at(data,row)?;
            if id as usize%buckets!=b||previous.is_some_and(|p|p>=id)||u32_at(data,row+repeated)?!=id{
                return Err("cFSD pinned stride or key invariant mismatch".into());
            }
            previous=Some(id);
            let category=match kind{Kind::Group=>Some(u32_at(data,row+4)?),Kind::Category=>None};
            out.push(Row{id,category,name_id:u32_at(data,row+name_at)?});
        }
    }
    if out.len()!=rows{return Err("cFSD row count mismatch".into());}
    out.sort_unstable_by_key(|r|r.id);
    Ok(out)
}
fn read_resources(client:&Path)->Result<(Vec<u8>,Vec<u8>),String>{
    let index=rel_path(client,"resfileindex.txt")?;
    let resources=client.parent().ok_or("Missing resource directory")?.join("ResFiles");
    unlinked(&resources)?;
    let mut reader=BufReader::with_capacity(65536,File::open(index).map_err(|e|e.to_string())?);
    let mut found=BTreeMap::new();
    let mut line=String::new();
    let mut count=0;
    loop{
        line.clear();
        let n=(&mut reader).take(65537).read_line(&mut line).map_err(|_|"Invalid resource index")?;
        if n==0{break;}
        count+=1;
        if n>65536||count>5_000_000{return Err("Resource index exceeds bound".into());}
        let fields:Vec<_>=line.trim().split(',').collect();
        if !fields.first().is_some_and(|s|matches!(*s,GROUPS|CATEGORIES)){continue;}
        if fields.len()!=5||fields[2].len()!=32||!fields[2].bytes().all(|b|b.is_ascii_hexdigit()){
            return Err("Invalid taxonomy resource index entry".into());
        }
        let size=fields[3].parse::<u64>().map_err(|_|"Invalid taxonomy resource size")?;
        if size==0||size>CAP{return Err("Taxonomy resource size exceeds bound".into());}
        let path=rel_path(&resources,fields[1])?;
        let mut bytes=Vec::new();
        File::open(path).map_err(|_|"Taxonomy resource unavailable")?.take(CAP+1).read_to_end(&mut bytes).map_err(|_|"Taxonomy resource read failed")?;
        if bytes.len() as u64!=size||!super::md5::digest(bytes.as_slice()).map_err(|_|"Taxonomy resource digest failed")?.eq_ignore_ascii_case(fields[2]){
            return Err("Taxonomy resource size or MD5 mismatch".into());
        }
        if found.insert(fields[0].to_owned(),bytes).is_some(){return Err("Duplicate taxonomy resource index entry".into());}
    }
    Ok((found.remove(GROUPS).ok_or("Groups resource missing")?,found.remove(CATEGORIES).ok_or("Categories resource missing")?))
}
fn output(path:&Path,header:&str,rows:&[Row])->Result<(),String>{
    fresh(path)?;
    let mut file=std::io::BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|e.to_string())?);
    writeln!(file,"#{header}").map_err(|e|e.to_string())?;
    for r in rows{
        if let Some(category)=r.category{writeln!(file,"{}\t{}\t{}",r.id,category,r.name_id)}
        else{writeln!(file,"{}\t{}",r.id,r.name_id)}.map_err(|e|e.to_string())?;
    }
    file.flush().map_err(|e|e.to_string())?;
    file.get_ref().sync_all().map_err(|e|e.to_string())
}
pub(super) fn run(root:&Path,client:&Path,id:&str)->Result<(),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid taxonomy stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;
    super::client_maintenance::closed_ports()?;
    let (groups_bytes,categories_bytes)=read_resources(client)?;
    let groups=parse(&groups_bytes,Kind::Group)?;
    let categories=parse(&categories_bytes,Kind::Category)?;
    let category_ids:BTreeSet<_>=categories.iter().map(|r|r.id).collect();
    if groups.iter().any(|r|r.category.is_none_or(|c|!category_ids.contains(&c))){return Err("Group category cross-reference mismatch".into());}
    unlinked(root)?;
    let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let stage=out.join(format!("semantic-taxonomy-{id}"));
    fresh(&stage)?;
    fs::create_dir(&stage).map_err(|e|e.to_string())?;
    output(&stage.join("groups.tsv"),"group_id\tcategory_id\tname_message_id",&groups)?;
    output(&stage.join("categories.tsv"),"category_id\tname_message_id",&categories)?;
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    writeln!(receipt,"taxonomy-1\nbuild\t3720952\ngroups\t{}\ncategories\t{}",groups.len(),categories.len()).and_then(|_|receipt.sync_all()).map_err(|e|e.to_string())?;
    println!("Native taxonomy staging verified: {} groups, {} categories. out/semantic-taxonomy-{id}; not a server-ready bundle.",groups.len(),categories.len());
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    fn put64(b:&mut[u8],at:usize,n:u64){b[at..at+8].copy_from_slice(&n.to_le_bytes());}
    fn put32(b:&mut[u8],at:usize,n:u32){b[at..at+4].copy_from_slice(&n.to_le_bytes());}
    fn synthetic(kind:Kind)->Vec<u8>{
        let (stride,repeat,name)=kind.layout();
        // Two buckets, one invented row each, exact key modulo and count.
        let offset=48;
        let next=offset+stride+8;
        let len=next+stride;
        let mut raw=vec![0;32+len];
        put64(&mut raw,24,len as u64);
        let data=&mut raw[32..];
        put64(data,0,24);put64(data,8,2);put64(data,16,2);
        put64(data,24,offset as u64);put64(data,32,next as u64);
        put64(data,offset-8,1);put64(data,next-8,1);
        for (at,id) in [(offset,100u32),(next,101u32)]{
            put32(data,at,id);put32(data,at+repeat,id);put32(data,at+name,id+1000);
            if matches!(kind,Kind::Group){put32(data,at+4,100);}
        }
        raw
    }
    #[test]fn taxonomy_reader_checks_layout_and_bounds(){
        for kind in [Kind::Group,Kind::Category]{
            let raw=synthetic(kind);
            let rows=parse(&raw,kind).unwrap();
            assert_eq!(rows.len(),2);assert_eq!(rows[0].id,100);assert_eq!(rows[1].name_id,1101);
            let mut corrupt=raw.clone();put32(&mut corrupt,32+48+kind.layout().1,999);
            assert!(parse(&corrupt,kind).is_err());
            let mut corrupt=raw.clone();put64(&mut corrupt,32+8,500001);
            assert!(parse(&corrupt,kind).is_err());
            let mut corrupt=raw.clone();put64(&mut corrupt,32+24,u64::MAX);
            assert!(parse(&corrupt,kind).is_err());
            assert!(parse(&raw[..raw.len()-1],kind).is_err());
        }
    }
}
