//! First bounded semantic cFSD reader. Layout facts from tools/fsd.py
//! CFSD_COLUMNS (pinned groups, categories and types); no client code is executed.
//! Outputs a separate operator-owned local staging directory, NOT a full
//! runtime content bundle. No extracted rows in source, tests or stdout.
use std::{collections::{BTreeMap,BTreeSet},fs::{self,File,OpenOptions},io::{BufRead,BufReader,Read,Write},path::Path};
use super::{unlinked,fresh,bundle_verify::rel_path};
const GROUPS:&str="res:/staticdata/groups.fsdbinary";
const CATEGORIES:&str="res:/staticdata/categories.fsdbinary";
const TYPES:&str="res:/staticdata/types.fsdbinary";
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
enum Kind{Group,Category,Type}
impl Kind{
    fn layout(self)->(usize,usize,usize){match self{Self::Group=>(32,8,12),Self::Category=>(40,16,20),Self::Type=>(152,128,132)}}
}
#[derive(Debug,PartialEq)]
struct TypeFields{published:Option<bool>,volume:Option<f64>,capacity:Option<f64>,mass:Option<f64>,radius:Option<f64>,portion:Option<i64>,base_price:Option<f64>,meta:Option<u32>,graphic:Option<u32>}
#[derive(Debug,PartialEq)]
struct Row{id:u32,parent:Option<u32>,name_id:u32,details:Option<TypeFields>}
fn optional_float(data:&[u8],row:usize,off:usize,pres:u32,bit:u32)->Result<Option<f64>,String>{
    if pres&bit==0{return Ok(None);}
    let start=row.checked_add(off).ok_or("Type field offset overflow")?;
    let end=start.checked_add(8).ok_or("Type field offset overflow")?;
    let value=f64::from_le_bytes(data.get(start..end).ok_or("Truncated type field")?.try_into().unwrap());
    if !value.is_finite(){return Err("Non-finite pinned type scalar".into());}
    Ok(Some(value))
}
fn type_fields(data:&[u8],row:usize)->Result<TypeFields,String>{
    let pres=u32_at(data,row+148)?;
    let published=if pres&0x8000!=0 {
        match data.get(row+145){Some(0)=>Some(false),Some(1)=>Some(true),_=>return Err("Invalid type published value".into())}
    }else{None};
    let portion=if pres&0x4000!=0{
        Some(i64::from_le_bytes(data.get(row+40..row+48).ok_or("Truncated type portion")?.try_into().unwrap()))
    }else{None};
    Ok(TypeFields{published,volume:optional_float(data,row,56,pres,0x800000)?,capacity:optional_float(data,row,16,pres,0x2)?,mass:optional_float(data,row,32,pres,0x800)?,radius:optional_float(data,row,48,pres,0x80000)?,portion,base_price:optional_float(data,row,8,pres,1)?,meta:if pres&0x2000!=0{Some(u32_at(data,row+104)?)}else{None},graphic:if pres&0x40!=0{Some(u32_at(data,row+80)?)}else{None}})
}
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
            let parent=match kind{Kind::Group=>Some(u32_at(data,row+4)?),Kind::Category=>None,Kind::Type=>Some(u32_at(data,row+84)?)};
            let details=if matches!(kind,Kind::Type){Some(type_fields(data,row)?)}else{None};
            out.push(Row{id,parent,name_id:u32_at(data,row+name_at)?,details});
        }
    }
    if out.len()!=rows{return Err("cFSD row count mismatch".into());}
    out.sort_unstable_by_key(|r|r.id);
    Ok(out)
}
// Parse each selected resource as it is encountered; do not retain all raw
// tables in memory. Store the index pin alongside the decoded rows.
fn read_resources(client:&Path)->Result<BTreeMap<String,(String,Vec<Row>)>,String>{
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
        if !fields.first().is_some_and(|s|matches!(*s,GROUPS|CATEGORIES|TYPES)){continue;}
        if found.contains_key(fields[0]){return Err("Duplicate taxonomy resource index entry".into());}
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
        let kind=match fields[0]{GROUPS=>Kind::Group,CATEGORIES=>Kind::Category,TYPES=>Kind::Type,_=>unreachable!()};
        let rows=parse(&bytes,kind)?;
        found.insert(fields[0].to_owned(),(fields[2].to_ascii_lowercase(),rows));
    }
    if [GROUPS,CATEGORIES,TYPES].iter().any(|name|!found.contains_key(*name)){return Err("Required taxonomy resource missing".into());}
    Ok(found)
}
pub(super) fn type_radii(client:&Path)->Result<(BTreeMap<u32,f64>,String),String>{
    let mut parsed=read_resources(client)?;
    let (md5,rows)=parsed.remove(TYPES).ok_or("Types resource missing")?;
    Ok((rows.into_iter().map(|r|(r.id,r.details.and_then(|d|d.radius).unwrap_or(0.0))).collect(),md5))
}
pub(super) fn dock_locator_rows(client:&Path)->Result<(Vec<String>,Vec<(String,String)>),String>{
    let mut parsed=read_resources(client)?;
    let(type_md5,rows)=parsed.remove(TYPES).ok_or("Types resource missing")?;
    let selected=rows.iter().filter_map(|r|{
        if !r.parent.is_some_and(|g|[15,1657,1404,1406].contains(&g)){return None;}
        r.details.as_ref()?.graphic.filter(|&id|id!=0).map(|g|(r.id,g))
    }).collect::<Vec<_>>();
    let wanted=selected.iter().map(|r|r.1).collect::<BTreeSet<_>>();
    let graphics=super::semantic_dogma::graphic_locations(client,&wanted)?;
    let mut lines=Vec::new();
    for(t,g) in selected{
        let Some(lid)=graphics.ids.get(&g)else{continue;};
        let Some(loc)=graphics.locations.get(lid)else{continue;};
        for d in &loc.locators{
            if lines.len()>=100_000{return Err("Dock locator output limit".into());}
            let [px,py,pz]=d.position;let [dx,dy,dz]=d.direction;
            lines.push(format!("{t}\t{g}\t{lid}\t{}\t{}\t{px}\t{py}\t{pz}\t{dx}\t{dy}\t{dz}\t{}",d.category,d.name,loc.hull));
        }
    }
    let mut pins=graphics.pins;pins.push(("types".into(),type_md5));Ok((lines,pins))
}
pub(super) struct DeployTypes{
    pub(super) groups:BTreeMap<u32,u32>,
    pub(super) injectors:Vec<String>,
    pub(super) pins:Vec<(String,String)>,
}
pub(super) fn deploy_types(client:&Path)->Result<DeployTypes,String>{
    let mut parsed=read_resources(client)?;
    let(type_md5,types)=parsed.remove(TYPES).ok_or("Types missing")?;
    let(group_md5,groups)=parsed.remove(GROUPS).ok_or("Groups missing")?;
    let cats=groups.iter().filter_map(|r|r.parent.map(|c|(r.id,c))).collect::<BTreeMap<_,_>>();
    let selected=types.iter().filter(|r|[40519,40520,45635].contains(&r.id)).collect::<Vec<_>>();
    if selected.len()!=3{return Err("Missing skill injector or extractor type".into());}
    let mids=selected.iter().map(|r|r.name_id).collect::<BTreeSet<_>>();
    let(names,loc_md5,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let mut injectors=Vec::new();
    for id in [40519,40520,45635]{
        let row=selected.iter().find(|r|r.id==id).ok_or("Missing injector")?;
        let group=row.parent.ok_or("Missing injector group")?;
        let cat=cats.get(&group).ok_or("Unknown injector category")?;
        let volume=row.details.as_ref().and_then(|d|d.volume).unwrap_or(0.0);
        let name=names.get(&row.name_id).map(|s|s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        injectors.push(format!("{id}\t{group}\t{cat}\t0\t{volume}\t{name}"));
    }
    Ok(DeployTypes{groups:types.iter().filter_map(|r|r.parent.map(|g|(r.id,g))).collect(),injectors,
        pins:vec![("types".into(),type_md5),("groups".into(),group_md5),("en-us".into(),loc_md5)]})
}
pub(super) fn skin_rows(client:&Path)->Result<(Vec<String>,Vec<String>,Vec<(String,String)>),String>{
    let mut parsed=read_resources(client)?;
    let(type_md5,types)=parsed.remove(TYPES).ok_or("Types missing")?;
    let(group_md5,groups)=parsed.remove(GROUPS).ok_or("Groups missing")?;
    let cats=groups.iter().filter_map(|r|r.parent.map(|c|(r.id,c))).collect::<BTreeMap<_,_>>();
    let types=types.iter().map(|r|(r.id,r)).collect::<BTreeMap<_,_>>();
    let mut licences=BTreeMap::new();let mut used=BTreeSet::new();let mut mids=BTreeSet::new();
    let license_md5=super::semantic_sqlite::cache_rows(client,"skinlicenses",|id,raw|{
        let Some(r)=types.get(&id)else{return Ok(());};
        let group=r.parent.ok_or("Missing SKIN licence group")?;
        if cats.get(&group)!=Some(&91){return Err("SKIN licence has unexpected category".into());}
        let j=super::semantic_sqlite::json(raw)?;
        let sid=j.id("skinID")?;let duration=j.signed("duration")?;let single=j.flag("isSingleUse")?;
        licences.insert(id,(group,sid,duration,single,r.details.as_ref().and_then(|d|d.volume).unwrap_or(0.0),r.name_id));
        mids.insert(r.name_id);used.insert(sid);Ok(())
    })?;
    let mut skins=BTreeMap::new();
    let skin_md5=super::semantic_sqlite::cache_rows(client,"skins",|id,raw|{
        if !used.contains(&id){return Ok(());}
        let j=super::semantic_sqlite::json(raw)?;
        let hulls=j.ids("types")?.into_iter().map(|v|v.to_string()).collect::<Vec<_>>().join(",");
        skins.insert(id,format!("{id}\t{}\t{}\t{hulls}",j.flag("visibleTranquility")?,j.flag("isStructureSkin")?));Ok(())
    })?;
    if used.iter().any(|id|!skins.contains_key(id)){return Err("SKIN licence references missing skin".into());}
    let(names,loc_md5,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let mut lines=Vec::new();
    for(id,(group,sid,duration,single,volume,mid)) in licences{
        let name=names.get(&mid).map(|s|s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        lines.push(format!("{id}\t{group}\t{sid}\t{duration}\t{single}\t{volume}\t{name}"));
    }
    Ok((lines,skins.into_values().collect(),vec![("types".into(),type_md5),("groups".into(),group_md5),("en-us".into(),loc_md5),("res:/staticdata/skinlicenses.static".into(),license_md5),("res:/staticdata/skins.static".into(),skin_md5)]))
}
fn output(path:&Path,header:&str,rows:&[Row])->Result<(),String>{
    fresh(path)?;
    let mut file=std::io::BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|e.to_string())?);
    writeln!(file,"#{header}").map_err(|e|e.to_string())?;
    for r in rows{
        if let Some(details)=&r.details{
            let optional=|v:Option<f64>|v.map(|n|n.to_string()).unwrap_or_default();
            writeln!(file,"{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",r.id,r.parent.ok_or("Missing type group")?,r.name_id,
                details.published.map(|b|u8::from(b).to_string()).unwrap_or_default(),
                optional(details.volume),optional(details.capacity),optional(details.mass),
                details.portion.map(|n|n.to_string()).unwrap_or_default())
        }else if let Some(parent)=r.parent{writeln!(file,"{}\t{}\t{}",r.id,parent,r.name_id)}
        else{writeln!(file,"{}\t{}",r.id,r.name_id)}.map_err(|e|e.to_string())?;
    }
    file.flush().map_err(|e|e.to_string())?;
    file.get_ref().sync_all().map_err(|e|e.to_string())
}
pub(super) fn run(root:&Path,client:&Path,id:&str)->Result<(),String>{
    run_impl(root,client,id,false)
}
pub(super) fn run_localized(root:&Path,client:&Path,id:&str)->Result<(),String>{
    run_impl(root,client,id,true)
}
fn run_impl(root:&Path,client:&Path,id:&str,localized:bool)->Result<(),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid taxonomy stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;
    super::client_maintenance::closed_ports()?;
    let mut parsed=read_resources(client)?;
    let (group_md5,groups)=parsed.remove(GROUPS).ok_or("Groups resource missing")?;
    let (category_md5,categories)=parsed.remove(CATEGORIES).ok_or("Categories resource missing")?;
    let (type_md5,types)=parsed.remove(TYPES).ok_or("Types resource missing")?;
    let category_ids:BTreeSet<_>=categories.iter().map(|r|r.id).collect();
    let group_ids:BTreeSet<_>=groups.iter().map(|r|r.id).collect();
    if groups.iter().any(|r|r.parent.is_none_or(|c|!category_ids.contains(&c))){return Err("Group category cross-reference mismatch".into());}
    if types.iter().any(|r|r.parent.is_none_or(|g|!group_ids.contains(&g))){return Err("Type group cross-reference mismatch".into());}
    let names=if localized{
        let wanted=groups.iter().chain(&categories).chain(&types).filter_map(|r|(r.name_id!=0).then_some(r.name_id)).collect::<BTreeSet<_>>();
        Some(super::semantic_localization::selected_messages(client,&wanted)?)
    }else{None};
    unlinked(root)?;
    let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let name=if localized{format!("semantic-localized-{id}")}else{format!("semantic-taxonomy-{id}")};
    let final_dir=out.join(&name);
    let stage=out.join(format!("{name}.pending"));
    fresh(&final_dir)?;
    fresh(&stage)?;
    fs::create_dir(&stage).map_err(|e|e.to_string())?;
    output(&stage.join("groups.tsv"),"group_id\tcategory_id\tname_message_id",&groups)?;
    output(&stage.join("categories.tsv"),"category_id\tname_message_id",&categories)?;
    output(&stage.join("types.tsv"),"type_id\tgroup_id\tname_message_id\tpublished\tvolume\tcapacity\tmass\tportion_size",&types)?;
    let name_counts=if let Some((map,_,_))=&names{
        Some(write_names(&stage,&categories,&groups,&types,map)?)
    }else{None};
    // Record exact input pins and output digests. This is a preview only;
    // the existing runtime bundle is untouched.
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    writeln!(receipt,"{}\nbuild\t3720952",if localized{"taxonomy-localized-1"}else{"taxonomy-2"}).map_err(|e|e.to_string())?;
    for (name,md5,rows) in [("groups.tsv",group_md5,groups.len()),("categories.tsv",category_md5,categories.len()),("types.tsv",type_md5,types.len())]{
        let sha=super::bundle_verify::digest(&stage,name)?;
        writeln!(receipt,"file\t{name}\t{rows}\t{sha}\t{md5}").map_err(|e|e.to_string())?;
    }
    if let (Some((_,md5,size)),Some((resolved,missing)))=(&names,name_counts){
        writeln!(receipt,"localization\t{size}\t{md5}\nfile\tnames.tsv\t{}\t{}\t{md5}\nresolved\t{resolved}\nmissing\t{missing}",
            resolved+missing,super::bundle_verify::digest(&stage,"names.tsv")?).map_err(|e|e.to_string())?;
    }
    receipt.sync_all().map_err(|e|e.to_string())?;drop(receipt);
    fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Native taxonomy staging verified: {} groups, {} categories, {} types. out/{name}; not a server-ready bundle.",groups.len(),categories.len(),types.len());
    if let Some((resolved,missing))=name_counts{println!("English taxonomy names: {resolved} resolved, {missing} missing or empty. No invented fallback names.");}
    Ok(())
}
// Runtime-format skill section: mirror tools/skills.py's selected published
// category, fallback defaults and name truncation. Do not publish out/content.
fn skill_name(id:u32,mid:u32,names:&BTreeMap<u32,String>)->String{
    let value=names.get(&mid).map(|s|s.replace('\n'," ").chars().take(80).collect::<String>()).filter(|s|!s.is_empty()).unwrap_or_else(||format!("type {id}"));
    value.replace('\t'," ").replace('\r'," ")
}
fn skill_line(row:&Row,stats:[f64;3],required:&BTreeMap<u32,u32>,name:&str)->Result<String,String>{
    let d=row.details.as_ref().ok_or("Missing skill type details")?;
    let group=row.parent.ok_or("Missing skill group")?;
    let volume=d.volume.unwrap_or(0.0);
    if stats.iter().any(|x|!x.is_finite())||!volume.is_finite()||name.contains(['\r','\n','\t']){
        return Err("Invalid skill runtime row".into());
    }
    let req=required.iter().map(|(id,level)|format!("{id}={level}")).collect::<Vec<_>>().join(";");
    Ok(format!("skill\t{}\t{group}\t{}\t{}\t{}\t{volume}\t{req}\t{name}",row.id,stats[0],stats[1],stats[2]))
}
pub(super) fn run_skills(root:&Path,client:&Path,id:&str)->Result<(),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid skills stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;
    super::client_maintenance::closed_ports()?;
    let mut parsed=read_resources(client)?;
    let (group_md5,groups)=parsed.remove(GROUPS).ok_or("Groups resource missing")?;
    let (type_md5,types)=parsed.remove(TYPES).ok_or("Types resource missing")?;
    let category_groups=groups.iter().filter(|r|r.parent==Some(16)).map(|r|r.id).collect::<BTreeSet<_>>();
    let all_types=types.iter().map(|r|r.id).collect::<BTreeSet<_>>();
    let skills=types.iter().filter(|r|r.parent.is_some_and(|g|category_groups.contains(&g))&&r.details.as_ref().and_then(|d|d.published)==Some(true)).collect::<Vec<_>>();
    if skills.is_empty(){return Err("No published skill types found".into());}
    let wanted=skills.iter().map(|r|r.id).collect::<BTreeSet<_>>();
    let messages=skills.iter().map(|r|r.name_id).collect::<BTreeSet<_>>();
    let (names,loc_md5,_)=super::semantic_localization::selected_messages(client,&messages)?;
    let dogma=super::semantic_dogma::skill_inputs(client,&wanted,&all_types)?;
    unlinked(root)?;
    let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let name=format!("semantic-skills-{id}");
    let final_dir=out.join(&name);let stage=out.join(format!("{name}.pending"));
    fresh(&final_dir)?;fresh(&stage)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let folder=stage.join("types");fs::create_dir(&folder).map_err(|e|e.to_string())?;
    let mut w=std::io::BufWriter::new(OpenOptions::new().write(true).create_new(true).open(folder.join("skills.tsv")).map_err(|e|e.to_string())?);
    writeln!(w,"# eve-offline skills, native Rust preview from the player's own\n# client install. CCP's data: never commit this file.").map_err(|e|e.to_string())?;
    let empty=BTreeMap::new();
    for row in &skills{
        let values=dogma.values.get(&row.id).copied().unwrap_or([None;3]);
        let stats=std::array::from_fn(|i|values[i].unwrap_or(dogma.defaults[i]));
        let req=dogma.required.get(&row.id).unwrap_or(&empty);
        writeln!(w,"{}",skill_line(row,stats,req,&skill_name(row.id,row.name_id,&names))?).map_err(|e|e.to_string())?;
    }
    w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    writeln!(receipt,"runtime-skills-preview-1\nbuild\t3720952\nfile\ttypes/skills.tsv\t{}\t{}",skills.len(),super::bundle_verify::digest(&stage,"types/skills.tsv")?).map_err(|e|e.to_string())?;
    for (stem,md5) in dogma.pins.iter().chain([("groups".to_owned(),group_md5),("types".to_owned(),type_md5),("en-us".to_owned(),loc_md5)].iter()){
        writeln!(receipt,"input\t{stem}\t{md5}").map_err(|e|e.to_string())?;
    }
    receipt.sync_all().map_err(|e|e.to_string())?;drop(receipt);
    fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Native runtime-format skills preview: {} rows. out/{name}; independent parity required before runtime publication.",skills.len());Ok(())
}
const RUNTIME_CATEGORIES:[u32;19]=[3,4,6,7,8,9,11,16,17,18,20,22,25,32,34,35,65,66,87];
const RUNTIME_GROUPS:[u32;31]=[12,186,314,340,448,526,649,711,920,988,1012,1194,1246,1250,1818,1886,1971,1977,1981,1983,1991,4086,4729,4736,4745,4768,4772,4838,4839,1915,1940];
fn type_line(row:&Row,category:u32,dogma:Option<&super::semantic_dogma::TypeDogmaRow>,name:&str)->Result<String,String>{
    let d=row.details.as_ref().ok_or("Missing type details")?;
    let group=row.parent.ok_or("Missing type group")?;
    let portion=d.portion.filter(|n|*n!=0).unwrap_or(1);
    let radius=d.radius.filter(|n|*n!=0.0).unwrap_or(1.0);
    let published=u8::from(d.published==Some(true));
    let effects=dogma.map(|d|d.effects.iter().map(u32::to_string).collect::<Vec<_>>().join(",")).unwrap_or_default();
    let attrs=dogma.map(|d|d.attributes.iter().map(|(k,v)|format!("{k}={v}")).collect::<Vec<_>>().join(";")).unwrap_or_default();
    Ok(format!("type\t{}\t{group}\t{category}\t{published}\t{portion}\t{}\t{}\t{}\t{radius}\t{}\t{effects}\t{attrs}\t{}",
        row.id,d.volume.unwrap_or(0.0),d.capacity.unwrap_or(0.0),d.mass.unwrap_or(0.0),dogma.map_or(0,|d|d.default),name.replace(['\r','\n','\t']," ")))
}
pub(super) fn run_types(root:&Path,client:&Path,id:&str)->Result<(),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid types stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let mut parsed=read_resources(client)?;
    let (group_md5,groups)=parsed.remove(GROUPS).ok_or("Groups resource missing")?;
    let (type_md5,types)=parsed.remove(TYPES).ok_or("Types resource missing")?;
    let categories=groups.iter().filter_map(|r|r.parent.map(|c|(r.id,c))).collect::<BTreeMap<_,_>>();
    let mut selected=Vec::new();
    for row in &types{
        let group=row.parent.ok_or("Missing type group")?;
        let category=*categories.get(&group).ok_or("Unknown type group")?;
        if RUNTIME_GROUPS.contains(&group)||RUNTIME_CATEGORIES.contains(&category){selected.push((row,category));}
    }
    if selected.is_empty(){return Err("No runtime item types selected".into());}
    let wanted=selected.iter().map(|(r,_)|r.id).collect::<BTreeSet<_>>();
    let mids=selected.iter().map(|(r,_)|r.name_id).collect::<BTreeSet<_>>();
    let (names,loc_md5,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let dogma=super::semantic_dogma::type_inputs(client,&wanted)?;
    unlinked(root)?;
    let out=root.join("out");match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let name=format!("semantic-types-{id}");let final_dir=out.join(&name);let stage=out.join(format!("{name}.pending"));
    fresh(&final_dir)?;fresh(&stage)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let folder=stage.join("types");fs::create_dir(&folder).map_err(|e|e.to_string())?;
    let mut w=std::io::BufWriter::new(OpenOptions::new().write(true).create_new(true).open(folder.join("typedata.tsv")).map_err(|e|e.to_string())?);
    writeln!(w,"# eve-offline type data, native Rust preview from the player's own\n# client install. CCP's data: never commit this file.").map_err(|e|e.to_string())?;
    let mut bytes=0usize;let mut count=0usize;
    let mut line=|s:&str|->Result<(),String>{
        bytes=bytes.checked_add(s.len()+1).ok_or("Type preview size overflow")?;
        if bytes>256*1024*1024{return Err("Runtime type preview exceeds output bound".into());}
        writeln!(w,"{s}").map_err(|e|e.to_string())?;count+=1;Ok(())
    };
    for (row,cat) in selected{line(&type_line(row,cat,dogma.rows.get(&row.id),&skill_name(row.id,row.name_id,&names))?)?;}
    for s in dogma.attribute_lines.iter().chain(&dogma.meta_lines).chain(&dogma.effect_lines){line(s)?;}
    w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    writeln!(receipt,"runtime-types-preview-1\nbuild\t3720952\nfile\ttypes/typedata.tsv\t{count}\t{}",super::bundle_verify::digest(&stage,"types/typedata.tsv")?).map_err(|e|e.to_string())?;
    for (stem,md5) in dogma.pins.iter().chain([("groups".to_owned(),group_md5),("types".to_owned(),type_md5),("en-us".to_owned(),loc_md5)].iter()){
        writeln!(receipt,"input\t{stem}\t{md5}").map_err(|e|e.to_string())?;
    }
    receipt.sync_all().map_err(|e|e.to_string())?;drop(receipt);fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Native runtime-format type data: {count} records in out/{name}; parity required before runtime publication.");Ok(())
}
const PI_PINS:[u32;7]=[1026,1027,1028,1029,1030,1036,1063];
const PI_ATTRS:[u32;27]=[11,15,48,49,709,1631,1632,1633,1634,1635,1636,1638,1639,1640,1641,1642,1643,1644,1645,1683,1684,1685,1687,1689,1690,1691,1780];
pub(super) fn run_planets(root:&Path,client:&Path,id:&str)->Result<(),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid PI stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let mut parsed=read_resources(client)?;
    let (group_md5,groups)=parsed.remove(GROUPS).ok_or("Groups resource missing")?;
    let (type_md5,types)=parsed.remove(TYPES).ok_or("Types resource missing")?;
    let categories=groups.iter().filter_map(|r|r.parent.map(|c|(r.id,c))).collect::<BTreeMap<_,_>>();
    let all_types=types.iter().map(|r|r.id).collect::<BTreeSet<_>>();
    let mut pins=Vec::new();let mut items=Vec::new();let mut wanted=BTreeSet::from([4318]);
    for row in &types{
        let group=row.parent.ok_or("Missing PI type group")?;
        let cat=*categories.get(&group).ok_or("Unknown PI group")?;
        if PI_PINS.contains(&group){pins.push(row);wanted.insert(row.id);}
        if group==1027||[42,43].contains(&cat){items.push((row,cat));wanted.insert(row.id);}
    }
    if pins.is_empty()||items.is_empty(){return Err("PI type selection empty".into());}
    let mids=items.iter().map(|(r,_)|r.name_id).collect::<BTreeSet<_>>();
    let(names,loc_md5,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let attrs=super::semantic_dogma::selected_attrs(client,&wanted,&PI_ATTRS)?;
    let (schematics,distribution,extra)=super::semantic_dogma::pi_rows(client,&all_types)?;
    unlinked(root)?;let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let label=format!("semantic-planets-{id}");let stage=out.join(format!("{label}.pending"));let final_dir=out.join(&label);
    fresh(&stage)?;fresh(&final_dir)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let dir=stage.join("planets");fs::create_dir(&dir).map_err(|e|e.to_string())?;
    let mut w=std::io::BufWriter::new(OpenOptions::new().write(true).create_new(true).open(dir.join("pi-statics.tsv")).map_err(|e|e.to_string())?);
    writeln!(w,"# eve-offline PI statics, native Rust preview from the player's own\n# client install. CCP's data: never commit this file.").map_err(|e|e.to_string())?;
    let mut n=0usize;
    let mut line=|s:&str|->Result<(),String>{if s.len()>1024*1024||n>=100_000{return Err("PI output limit".into());}writeln!(w,"{s}").map_err(|e|e.to_string())?;n+=1;Ok(())};
    for r in pins{
        let d=r.details.as_ref().ok_or("Missing PI pin fields")?;
        let values=PI_ATTRS.iter().filter(|&&a|a!=1780).map(|&a|format!("{a}={}",attrs.value(r.id,a,0.0))).collect::<Vec<_>>().join(";");
        line(&format!("pintype\t{}\t{}\t{}\t{}\t{}\t{values}",r.id,r.parent.ok_or("Missing PI group")?,d.capacity.unwrap_or(0.0),d.base_price.unwrap_or(0.0),d.meta.unwrap_or(0)))?;
    }
    for s in schematics.iter().chain(&distribution){line(s)?;}
    for (r,cat) in &items{
        let d=r.details.as_ref().ok_or("Missing PI item fields")?;
        line(&format!("itemtype\t{}\t{}\t{cat}\t{}\t{}\t{}",r.id,r.parent.ok_or("Missing PI group")?,d.volume.unwrap_or(0.0),d.capacity.unwrap_or(0.0),skill_name(r.id,r.name_id,&names)))?;
    }
    for(r,_) in items{line(&format!("taxmult\t{}\t{}",r.id,attrs.value(r.id,1640,1.0)))?;}
    if let Some(r)=types.iter().find(|r|r.id==4318){
        let d=r.details.as_ref().ok_or("Missing customs office fields")?;
        line(&format!("customsoffice\t4318\t{}\t{}\t{}",d.capacity.unwrap_or(0.0),d.radius.unwrap_or(0.0),attrs.value(4318,1780,0.0)))?;
    }
    w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    writeln!(receipt,"runtime-planets-preview-1\nbuild\t3720952\nfile\tplanets/pi-statics.tsv\t{n}\t{}",super::bundle_verify::digest(&stage,"planets/pi-statics.tsv")?).map_err(|e|e.to_string())?;
    for(stem,md5) in attrs.pins.iter().chain(&extra).chain([("groups".to_owned(),group_md5),("types".to_owned(),type_md5),("en-us".to_owned(),loc_md5)].iter()){
        writeln!(receipt,"input\t{stem}\t{md5}").map_err(|e|e.to_string())?;
    }
    receipt.sync_all().map_err(|e|e.to_string())?;drop(receipt);fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Native PI runtime section: {n} rows in out/{label}. Parity required before publication.");Ok(())
}
fn write_names(stage:&Path,categories:&[Row],groups:&[Row],types:&[Row],names:&BTreeMap<u32,String>)->Result<(usize,usize),String>{
    let path=stage.join("names.tsv");fresh(&path)?;
    let mut out=std::io::BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|e.to_string())?);
    writeln!(out,"#kind\tid\tmessage_id\tstatus\tname").map_err(|e|e.to_string())?;
    let mut resolved=0usize;let mut missing=0usize;let mut bytes=0usize;
    for (kind,rows) in [("category",categories),("group",groups),("type",types)]{
        for row in rows{
            let text=names.get(&row.name_id).filter(|s|!s.is_empty()&&row.name_id!=0);
            let (state,name)=if let Some(s)=text{resolved+=1;("resolved",super::semantic_localization::escape(s))}else{missing+=1;("missing",String::new())};
            bytes=bytes.checked_add(name.len()+80).ok_or("Localized taxonomy output overflow")?;
            if bytes>128*1024*1024{return Err("Localized taxonomy output limit".into());}
            writeln!(out,"{kind}\t{}\t{}\t{state}\t{name}",row.id,row.name_id).map_err(|e|e.to_string())?;
        }
    }
    out.flush().and_then(|_|out.get_ref().sync_all()).map_err(|e|e.to_string())?;Ok((resolved,missing))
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
            if matches!(kind,Kind::Type){
                put32(data,at+84,100);
                put32(data,at+148,0x8000|0x800000|0x2|0x800|0x4000);
                data[at+145]=1;
                put64(data,at+56,3.5f64.to_bits());
                put64(data,at+16,7.0f64.to_bits());
                put64(data,at+32,11.0f64.to_bits());
                put64(data,at+40,2);
            }
        }
        raw
    }
    #[test]fn type_runtime_format(){
        let row=Row{id:990001,parent:Some(9999),name_id:1,details:Some(TypeFields{published:Some(true),volume:Some(0.5),capacity:None,mass:None,radius:Some(4.0),portion:None,base_price:None,meta:None,graphic:None})};
        let dogma=super::super::semantic_dogma::TypeDogmaRow{attributes:BTreeMap::from([(1,2.5)]),effects:vec![3,4],default:4};
        assert_eq!(type_line(&row,6,Some(&dogma),"Synthetic\tShip").unwrap(),"type\t990001\t9999\t6\t1\t1\t0.5\t0\t0\t4\t4\t3,4\t1=2.5\tSynthetic Ship");
    }
    #[test]fn skill_runtime_format(){
        let row=Row{id:990001,parent:Some(9999),name_id:1,details:Some(TypeFields{published:Some(true),volume:Some(0.5),capacity:None,mass:None,radius:None,portion:None,base_price:None,meta:None,graphic:None})};
        let req=BTreeMap::from([(990002,3)]);
        assert_eq!(skill_line(&row,[2.0,180.0,181.0],&req,"Synthetic Skill").unwrap(),"skill\t990001\t9999\t2\t180\t181\t0.5\t990002=3\tSynthetic Skill");
        assert_eq!(skill_name(990001,1,&BTreeMap::from([(1,"One\tTwo\nThree".into())])),"One Two Three");
        assert_eq!(skill_name(990001,1,&BTreeMap::new()),"type 990001");
    }
    #[test]fn localized_join_reports_missing_and_escapes(){
        let stage=std::env::temp_dir().join(format!("so-semantic-name-test-{}",std::process::id()));
        fs::create_dir(&stage).unwrap();
        let rows=vec![Row{id:100,parent:None,name_id:10,details:None},Row{id:101,parent:None,name_id:11,details:None}];
        let names=BTreeMap::from([(10,"Synthetic\tname".into())]);
        assert_eq!(write_names(&stage,&rows,&[],&[],&names).unwrap(),(1,1));
        let text=fs::read_to_string(stage.join("names.tsv")).unwrap();
        assert!(text.contains("category\t100\t10\tresolved\tSynthetic\\tname\n"));
        assert!(text.contains("category\t101\t11\tmissing\t\n"));
        fs::remove_file(stage.join("names.tsv")).unwrap();fs::remove_dir(stage).unwrap();
    }
    #[test]fn type_reader_respects_presence_and_rejects_nan(){
        let mut raw=synthetic(Kind::Type);
        let rows=parse(&raw,Kind::Type).unwrap();
        assert_eq!(rows[0].parent,Some(100));
        assert_eq!(rows[0].details.as_ref().unwrap().volume,Some(3.5));
        assert_eq!(rows[0].details.as_ref().unwrap().published,Some(true));
        put64(&mut raw,32+48+56,f64::NAN.to_bits());
        assert!(parse(&raw,Kind::Type).is_err());
        put32(&mut raw,32+48+148,0);
        let rows=parse(&raw,Kind::Type).unwrap();
        let d=rows[0].details.as_ref().unwrap();
        assert_eq!(d.volume,None);assert_eq!(d.published,None);
    }
    #[test]fn taxonomy_reader_checks_layout_and_bounds(){
        for kind in [Kind::Group,Kind::Category,Kind::Type]{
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
