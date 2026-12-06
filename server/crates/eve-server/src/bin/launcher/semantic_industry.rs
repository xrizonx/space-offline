//! Runtime projections of selected SQLite-backed static tables.
//! Complete section-format writers, not active bundle publication.
use std::{collections::{BTreeMap,BTreeSet},fs::{self,OpenOptions},io::{BufWriter,Write},path::Path};
use super::{unlinked,fresh,bundle_verify::digest,semantic_sqlite::{self,Json},semantic_localization};
type R<T>=Result<T,String>;
fn clean(s:&str)->String{s.replace(['\r','\n','\t']," ")}
fn opt<T:ToString>(x:Option<T>)->String{x.map(|v|v.to_string()).unwrap_or_default()}
fn optional_id(j:&Json,k:&str)->R<u32>{match j.opt_int(k)?{None=>Ok(0),Some(v)=>u32::try_from(v).map_err(|_|"Invalid static ID".into())}}
fn named(names:&BTreeMap<u32,String>,id:u32)->String{names.get(&id).map(|s|clean(s)).unwrap_or_default()}
fn effect(id:u32)->R<u32>{
    Ok(match id{
        17|22|23|24|25|26|27|44|45=>6465,
        14|29|30|31|32|33|34|35|36|18|19|20|21=>6431,
        2=>6435,10=>6436,11=>6434,12=>6437,4=>6441,9=>6440,5=>6442,13=>6439,
        7=>6485,16=>6464,38=>6554,1=>6430,3=>6419,6=>6420,
        _=>return Err("Unknown fighter ability effect mapping".into())
    })
}
fn activity(name:&str)->R<u32>{Ok(match name{"manufacturing"=>1,"research_time"=>3,"research_material"=>4,"copying"=>5,"invention"=>8,"reaction"=>9,_=>return Err("Unknown blueprint activity".into())})}
fn bp_rows(id:u32,j:&Json)->R<Vec<String>>{
    let runs=j.opt_int("maxProductionLimit")?.unwrap_or(0);
    let Some(acts)=j.field("activities")? else{return Ok(Vec::new());};
    if matches!(acts,Json::Null){return Ok(Vec::new());}
    let mut sorted=BTreeMap::new();
    for(name,act) in acts.object()?{sorted.insert(activity(name)?,act);}
    let mut rows=Vec::new();
    for(aid,act) in sorted{
        let time=act.opt_int("time")?.unwrap_or(0);
        rows.push(format!("{id}\t{aid}\tactivity\t0\t0\t\t{time}\t{runs}"));
        for(kind,key,qty) in [("material","materials","quantity"),("product","products","quantity"),("skill","skills","level")]{
            for e in act.list(key)?{
                let t=e.id("typeID")?;let q=e.signed(qty)?;let p=opt(e.opt_number("probability")?);
                if q<0||rows.len()>=250000{return Err("Invalid blueprint quantity or row budget".into());}
                rows.push(format!("{id}\t{aid}\t{kind}\t{t}\t{q}\t{p}\t{time}\t{runs}"));
            }
        }
    }Ok(rows)
}
struct Table{rel:&'static str,header:&'static str,rows:Vec<String>}
fn table(rel:&'static str,header:&'static str,rows:Vec<String>)->Table{Table{rel,header,rows}}
fn push_pin(pins:&mut Vec<(String,String)>,stem:&str,hash:String){pins.push((format!("res:/staticdata/{stem}.static"),hash));}
fn generate(client:&Path)->R<(Vec<Table>,Vec<(String,String)>)>{
    let mut pins=Vec::new();let mut abilities=BTreeMap::new();let mut slots=BTreeMap::new();
    let mut mids=BTreeSet::new();
    push_pin(&mut pins,"fighterabilities",semantic_sqlite::cache_rows(client,"fighterabilities",|id,raw|{
        let j=semantic_sqlite::json(raw)?;let mode=j.string("targetMode")?;
        if !["untargeted","itemTargeted","pointTargeted"].contains(&mode){return Err("Unsupported fighter target mode".into());}
        let mid=optional_id(&j,"displayNameID")?;mids.insert(mid);
        abilities.insert(id,(format!("{id}\t{mode}\t{}\t{}\t{}\t{}\t{}",j.flag("disallowInLowSec")?,j.flag("disallowInHighSec")?,effect(id)?,optional_id(&j,"iconID")?,opt(j.opt_int("turretGraphicID")?)),mid));Ok(())
    })?);
    push_pin(&mut pins,"fighterabilitiesbytype",semantic_sqlite::cache_rows(client,"fighterabilitiesbytype",|id,raw|{
        let j=semantic_sqlite::json(raw)?;
        for slot in 0..3{
            let Some(s)=j.field(&format!("abilitySlot{slot}"))?else{continue;};
            if matches!(s,Json::Null)||s.object()?.is_empty(){continue;}
            let a=s.id("abilityID")?;
            if !abilities.contains_key(&a){return Err("Missing fighter ability reference".into());}
            let (count,rearm)=match s.field("charges")?{None|Some(Json::Null)=>(String::new(),String::new()),Some(ch)=>(opt(ch.opt_int("chargeCount")?),opt(ch.opt_number("rearmTimeSeconds")?))};
            slots.insert((id,slot),format!("{id}\t{slot}\t{a}\t{}\t{count}\t{rearm}",opt(s.opt_number("cooldownSeconds")?)));
        }Ok(())
    })?);
    let mut collections=BTreeMap::new();let mut modifiers=BTreeMap::new();
    push_pin(&mut pins,"dbuffcollections",semantic_sqlite::cache_rows(client,"dbuffcollections",|id,raw|{
        let j=semantic_sqlite::json(raw)?;
        let op=j.string("operationName")?;let agg=j.string("aggregateMode")?;let show=j.string("showOutputValueInUI")?;
        if !["PreAssignment","PreMul","PreDiv","ModAdd","ModSub","PostMul","PostDiv","PostPercent","PostAssignment"].contains(&op)||!["Minimum","Maximum"].contains(&agg)||!["ShowNormal","ShowInverted","Hide"].contains(&show){return Err("Unknown warfare buff enum".into());}
        let mid=optional_id(&j,"displayNameID")?;mids.insert(mid);
        collections.insert(id,(format!("{id}\t{op}\t{agg}\t{show}"),mid,clean(j.string("developerDescription")?)));
        let mut rows=Vec::new();
        for(key,kind) in [("itemModifiers","item"),("locationModifiers","location"),("locationGroupModifiers","group"),("locationRequiredSkillModifiers","skill")]{
            let mut part=Vec::new();
            for m in j.list(key)?{part.push((m.id("dogmaAttributeID")?,m.opt_int("groupID")?,m.opt_int("skillID")?));}
            part.sort_by_key(|(a,g,s)|(*a,g.unwrap_or(-1),s.unwrap_or(-1)));
            for(a,g,s) in part{rows.push(format!("{id}\t{kind}\t{a}\t{}\t{}",opt(g),opt(s)));}
        }modifiers.insert(id,rows);Ok(())
    })?);
    mids.remove(&0);
    let(names,loc_md5,_)=semantic_localization::selected_messages(client,&mids)?;
    pins.push(("en-us".into(),loc_md5));
    let mut blueprints=BTreeMap::new();let mut count=0usize;
    push_pin(&mut pins,"blueprints",semantic_sqlite::cache_rows(client,"blueprints",|id,raw|{
        let j=semantic_sqlite::json(raw)?;
        if j.id("blueprintTypeID")?!=id{return Err("Blueprint key mismatch".into());}
        let rows=bp_rows(id,&j)?;count=count.checked_add(rows.len()).ok_or("Blueprint count overflow")?;
        if count>2_000_000{return Err("Blueprint output budget".into());}
        blueprints.insert(id,rows);Ok(())
    })?);
    let mut sources=Vec::new();
    push_pin(&mut pins,"industry_activity_modifier_sources",semantic_sqlite::cache_rows(client,"industry_activity_modifier_sources",|id,raw|{
        let j=semantic_sqlite::json(raw)?;
        if matches!(j,Json::Null){return Ok(());}
        for(name,kinds) in j.object()?{
            let a=activity(name)?;if matches!(kinds,Json::Null){continue;}
            for(kind,_) in kinds.object()?{if !["time","material","cost"].contains(&kind.as_str()){return Err("Unknown industry modifier kind".into());}}
            for kind in ["time","material","cost"]{
                for m in kinds.list(kind)?{
                    if sources.len()>=1_000_000{return Err("Industry modifier output budget".into());}
                    sources.push((id,a,kind,m.id("dogmaAttributeID")?,optional_id(m,"filterID")?));
                }
            }
        }Ok(())
    })?);
    sources.sort_unstable();
    let mut filters=BTreeMap::new();
    push_pin(&mut pins,"industry_activity_target_filters",semantic_sqlite::cache_rows(client,"industry_activity_target_filters",|id,raw|{
        let j=semantic_sqlite::json(raw)?;
        // Preserve multiplicity like Python sorted(), not a deduplicated set.
        let list=|key:&str|->R<String>{
            let mut v=j.list(key)?.iter().map(|v|match v{Json::Int(n)=>u32::try_from(*n).map_err(|_|"Invalid filter ID".into()),_=>Err("Invalid filter value".into())}).collect::<R<Vec<_>>>()?;
            v.sort_unstable();Ok(v.into_iter().map(|v|v.to_string()).collect::<Vec<_>>().join(","))
        };
        filters.insert(id,format!("{id}\t{}\t{}",list("categoryIDs")?,list("groupIDs")?));Ok(())
    })?);
    if abilities.is_empty()||slots.is_empty()||collections.is_empty()||blueprints.is_empty(){return Err("Required static table empty".into());}
    Ok((vec![
        table("fighters/abilities.tsv","#ability_id\ttarget_mode\tlow_sec_banned\thigh_sec_banned\teffect_id\ticon_id\tturret_graphic_id\tname",abilities.into_values().map(|(s,mid)|format!("{s}\t{}",named(&names,mid))).collect()),
        table("fighters/slots.tsv","#type_id\tslot\tability_id\tcooldown_s\tcharges\trearm_s",slots.into_values().collect()),
        table("dbuffs/collections.tsv","#collection_id\toperation\taggregate\tshow\tname\tdescription",collections.into_values().map(|(s,mid,desc)|format!("{s}\t{}\t{desc}",named(&names,mid))).collect()),
        table("dbuffs/modifiers.tsv","#collection_id\tkind\tattribute_id\tgroup_id\tskill_id",modifiers.into_values().flatten().collect()),
        table("industry/blueprints.tsv","#bp_type_id\tactivity_id\tkind\ttype_id\tquantity\tprobability\ttime\tmax_runs",blueprints.into_values().flatten().collect()),
        table("industry/modifier-sources.tsv","#type_id\tactivity_id\tkind\tattribute_id\tfilter_id",sources.into_iter().map(|(id,a,k,attr,f)|format!("{id}\t{a}\t{k}\t{attr}\t{f}")).collect()),
        table("industry/target-filters.tsv","#filter_id\tcategory_ids\tgroup_ids",filters.into_values().collect()),
    ],pins))
}
pub(super) fn run(root:&Path,client:&Path,id:&str)->R<()>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid static stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let(tables,pins)=generate(client)?;
    unlinked(root)?;let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let label=format!("semantic-industry-{id}");let stage=out.join(format!("{label}.pending"));let final_dir=out.join(&label);
    fresh(&stage)?;fresh(&final_dir)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    for dir in ["fighters","dbuffs","industry"]{fs::create_dir(stage.join(dir)).map_err(|e|e.to_string())?;}
    let mut receipt=String::from("runtime-industry-preview-1\nbuild\t3720952\n");
    for t in tables{
        let mut w=BufWriter::new(OpenOptions::new().write(true).create_new(true).open(stage.join(t.rel)).map_err(|e|e.to_string())?);
        writeln!(w,"{}",t.header).map_err(|e|e.to_string())?;
        let mut bytes=0usize;
        for row in &t.rows{
            bytes=bytes.checked_add(row.len()+1).ok_or("Static output overflow")?;
            if bytes>256*1024*1024||row.contains(['\r','\n']){return Err("Invalid static output".into());}
            writeln!(w,"{row}").map_err(|e|e.to_string())?;
        }
        w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
        receipt.push_str(&format!("file\t{}\t{}\t{}\n",t.rel,t.rows.len(),digest(&stage,t.rel)?));
        println!("{}: {} rows",t.rel,t.rows.len());
    }
    for(stem,md5) in pins{receipt.push_str(&format!("input\t{stem}\t{md5}\n"));}
    let mut w=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    w.write_all(receipt.as_bytes()).and_then(|_|w.sync_all()).map_err(|e|e.to_string())?;drop(w);
    fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Native fighters, buffs and industry inputs staged in out/{label}. Economy pricing and stations remain separate.");Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn blueprint_order_and_probability(){
        let j=semantic_sqlite::json(r#"{"maxProductionLimit":10,"activities":{"invention":{"time":100,"products":[{"typeID":8,"quantity":1,"probability":0.25}]},"manufacturing":{"time":20,"materials":[{"typeID":7,"quantity":2}]}}}"#).unwrap();
        assert_eq!(bp_rows(5,&j).unwrap(),vec!["5\t1\tactivity\t0\t0\t\t20\t10","5\t1\tmaterial\t7\t2\t\t20\t10","5\t8\tactivity\t0\t0\t\t100\t10","5\t8\tproduct\t8\t1\t0.25\t100\t10"]);
        assert!(activity("unknown").is_err());assert!(effect(999).is_err());
    }
}
