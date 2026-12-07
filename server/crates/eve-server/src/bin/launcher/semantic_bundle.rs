//! Consolidate all built-in section writers into one verified local stage.
//! Intentionally not a full runtime bundle: the legacy generator discovers
//! additional sections. Never write MANIFEST.tsv or out/content here.
use std::{collections::{BTreeMap,BTreeSet},fs::{self,File,OpenOptions},io::{Read,Write},path::Path};
use super::{unlinked,fresh,bundle_verify::{rel_path,file_rows},semantic_classic,semantic_taxonomy};
const SECTIONS:[(&str,&str,&[&str]);11]=[
    ("universe","runtime-universe-preview-1",&["universe/regions.tsv","universe/constellations.tsv","universe/centers.tsv","universe/systems.tsv","universe/system-effects.tsv","universe/celestials.tsv","universe/dock-locators.tsv"]),
    ("belts","runtime-belts-preview-1",&["belts/rocks.tsv"]),
    ("types","runtime-types-preview-1",&["types/typedata.tsv"]),
    ("skills","runtime-skills-preview-1",&["types/skills.tsv"]),
    ("planets","runtime-planets-preview-1",&["planets/pi-statics.tsv"]),
    ("extensions","runtime-extensions-preview-1",&["wallet/entry-types.tsv","deploy/units.tsv","deploy/injectors.tsv","moon/beacons.tsv","moon/metenox.tsv","skins/licenses.tsv","skins/skins.tsv"]),
    ("industry","runtime-industry-preview-1",&["fighters/abilities.tsv","fighters/slots.tsv","dbuffs/collections.tsv","dbuffs/modifiers.tsv","industry/blueprints.tsv","industry/modifier-sources.tsv","industry/target-filters.tsv"]),
    ("catalogue","runtime-catalogue-preview-1",&["types/market.tsv","types/marketgroups.tsv","types/typelists.tsv","types/materials.tsv","types/materials-random.tsv","types/compress.tsv","agents/agents.tsv","agents/schools.tsv","agents/races.tsv","agents/bloodlines.tsv","agents/epic-arcs.tsv","agents/missions.tsv","agents/mission-messages.tsv","cosmetics/ship-licences.tsv"]),
    ("dungeon-resources","runtime-dungeon-resources-preview-1",&["dungeons/resources.tsv","dungeons/room-rocks.tsv"]),
    ("dungeon-geometry","runtime-dungeon-geometry-preview-1",&["dungeons/dungeons.tsv","dungeons/rooms.tsv","dungeons/objects.tsv","dungeons/gates.tsv","dungeons/spawns.tsv","dungeons/archetypes.tsv","dungeons/agents-in-space.tsv"]),
    ("npc-stations","runtime-npc-stations-preview-1",&["npc/corporations.tsv","npc/components.tsv","npc/reactive-spawn.tsv","npc/bounty.tsv","npc/factions.tsv","npc/types.tsv","npc/regions.tsv","npc/home-pirate.tsv","npc/trades.tsv","npc/loot.tsv","stations/operations.tsv","stations/stations.tsv"])
];
fn hex(s:&str,n:usize)->bool{s.len()==n&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn source_name(s:&str)->Result<String,String>{
    if s==super::semantic_sqlite::MAP_SOURCE||s==super::semantic_dogma::REGION_SOURCE{return Ok(s.to_owned());}
    if s=="en-us"{return Ok("res:/localizationfsd/localization_fsd_en-us.pickle".into());}
    let resource=if s.starts_with("res:/"){s.to_owned()}else{format!("res:/staticdata/{s}.fsdbinary")};
    let Some(rel)=resource.strip_prefix("res:/")else{return Err("Bad source resource".into());};
    if rel.split('/').any(|x|x.is_empty()||x=="."||x==".."||!x.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'_'|b'-'|b'.'))){return Err("Bad source resource".into());}
    Ok(resource)
}
struct Record{rows:u64,sha:String}
fn receipt(stage:&Path,version:&str,expected:&[&str],sources:&mut BTreeMap<String,String>)->Result<BTreeMap<String,Record>,String>{
    let mut data=String::new();
    File::open(rel_path(stage,"COMPLETE")?).map_err(|e|e.to_string())?.take(131073).read_to_string(&mut data).map_err(|e|e.to_string())?;
    if data.len()>131072{return Err("Section receipt exceeds limit".into());}
    let mut lines=data.lines();
    if lines.next()!=Some(version)||lines.next()!=Some("build\t3720952"){return Err("Unexpected section receipt".into());}
    let mut files=BTreeMap::new();let mut seen=BTreeSet::new();
    for l in lines{
        let cols=l.split('\t').collect::<Vec<_>>();
        match cols.as_slice(){
            ["file",rel,rows,sha] if expected.contains(rel)&&hex(sha,64)=>{
                let rows=rows.parse::<u64>().map_err(|_|"Invalid section row count")?;
                let (actual,hash)=file_rows(stage,rel)?;
                if actual!=rows||hash!=*sha{return Err(format!("Native section integrity mismatch: {rel}"));}
                if files.insert((*rel).to_owned(),Record{rows,sha:(*sha).to_owned()}).is_some(){return Err("Duplicate section file".into());}
            }
            ["input",name,md5] if hex(&md5.to_ascii_lowercase(),32)=>{
                let res=source_name(name)?;let md5=md5.to_ascii_lowercase();
                if !seen.insert(res.clone()){return Err("Duplicate section source".into());}
                if let Some(old)=sources.insert(res,md5.clone()){if old!=md5{return Err("Source pin changed between sections".into());}}
            }
            _=>return Err("Unexpected section receipt row".into())
        }
    }
    if files.len()!=expected.len()||seen.is_empty(){return Err("Incomplete section receipt".into());}Ok(files)
}
fn consolidate(root:&Path,client:&Path,id:&str)->Result<(),String>{
    if !hex(id,32){return Err("Invalid built-in stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let out=root.join("out");unlinked(&out)?;
    let final_dir=out.join(format!("native-builtins-{id}"));let pending=out.join(format!("native-builtins-{id}.pending"));
    fresh(&final_dir)?;fresh(&pending)?;
    let mut sources=BTreeMap::new();let mut inventory=BTreeMap::new();
    for (section,version,expected) in SECTIONS{
        let stage=out.join(format!("semantic-{section}-{id}"));
        unlinked(&stage)?;
        for (rel,rec) in receipt(&stage,version,expected,&mut sources)?{
            if inventory.insert(rel,(stage.clone(),rec)).is_some(){return Err("Duplicate built-in file".into());}
        }
    }
    // Reverify all source cache bytes by MD5, not just the index records.
    let mut r=std::io::BufReader::new(File::open(rel_path(client,"resfileindex.txt")?).map_err(|e|e.to_string())?);
    use std::io::BufRead;
    let resources=client.parent().ok_or("Missing ResFiles parent")?.join("ResFiles");unlinked(&resources)?;
    let mut line=String::new();let mut matched=BTreeSet::new();
    for i in 0..=5_000_000{
        line.clear();let n=(&mut r).take(65537).read_line(&mut line).map_err(|e|e.to_string())?;
        if n==0{break;}if n>65536||i==5_000_000{return Err("Resource index limit".into());}
        let cols=line.trim().split(',').collect::<Vec<_>>();
        let Some(md5)=cols.first().and_then(|s|sources.get(*s))else{continue;};
        if cols.len()!=5||!matched.insert(cols[0].to_owned())||!cols[2].eq_ignore_ascii_case(md5){return Err("Source changed since native staging".into());}
        let path=rel_path(&resources,cols[1])?;
        let size=cols[3].parse::<u64>().map_err(|_|"Invalid resource size")?;
        if size>256*1024*1024||path.metadata().map_err(|e|e.to_string())?.len()!=size{return Err("Source size changed or exceeds bound".into());}
        let actual=super::md5::digest(File::open(path).map_err(|e|e.to_string())?.take(size+1)).map_err(|_|"Source hash failed")?;
        if !actual.eq_ignore_ascii_case(md5){return Err("Source bytes changed since native staging".into());}
    }
    // Non-resource station database is bound to the receipt by its local
    // bytes, not asserted to have an independently published stock hash.
    if let Some(expected)=sources.get(super::semantic_sqlite::MAP_SOURCE){
        let(_,actual)=super::semantic_sqlite::map_station_rows(client)?;
        if !actual.eq_ignore_ascii_case(expected){return Err("mapObjects.db changed since station staging".into());}
        matched.insert(super::semantic_sqlite::MAP_SOURCE.to_owned());
    }
    if let Some(expected)=sources.get(super::semantic_dogma::REGION_SOURCE){
        let(_,actual)=super::semantic_dogma::region_override(root)?;
        if !actual.eq_ignore_ascii_case(expected){return Err("Authored region overrides changed since staging".into());}
        matched.insert(super::semantic_dogma::REGION_SOURCE.to_owned());
    }
    if matched.len()!=sources.len(){return Err("Source missing from selected client index".into());}
    fs::create_dir(&pending).map_err(|e|e.to_string())?;
    for dir in ["universe","belts","types","planets","wallet","deploy","moon","skins","fighters","dbuffs","industry","agents","dungeons","npc","stations","cosmetics"]{fs::create_dir(pending.join(dir)).map_err(|e|e.to_string())?;}
    let mut text=String::from("native-builtins-1\nbuild\t3720952\nscope\tbuiltins-and-selected-extensions\npublication\tblocked\n");
    for(rel,(stage,rec)) in &inventory{
        let src=rel_path(stage,rel)?;
        let len=src.metadata().map_err(|e|e.to_string())?.len();
        if len>512*1024*1024{return Err("Section file exceeds bound".into());}
        let dst=pending.join(rel);
        let mut writer=OpenOptions::new().write(true).create_new(true).open(&dst).map_err(|e|e.to_string())?;
        let copied=std::io::copy(&mut File::open(src).map_err(|e|e.to_string())?.take(len+1),&mut writer).map_err(|e|e.to_string())?;
        if copied!=len{return Err("Section copy size changed".into());}
        writer.sync_all().map_err(|e|e.to_string())?;drop(writer);
        let (rows,sha)=file_rows(&pending,rel)?;
        if rows!=rec.rows||sha!=rec.sha{return Err("Section copy verification failed".into());}
        text.push_str(&format!("file\t{rel}\t{rows}\t{sha}\n"));
    }
    for(res,md5) in sources{text.push_str(&format!("source\t{res}\t{md5}\n"));}
    let mut w=OpenOptions::new().write(true).create_new(true).open(pending.join("NATIVE-BUILTINS.tsv")).map_err(|e|e.to_string())?;
    w.write_all(text.as_bytes()).and_then(|_|w.sync_all()).map_err(|e|e.to_string())?;drop(w);
    super::client_maintenance::closed_ports()?;
    fresh(&final_dir)?;fs::rename(&pending,&final_dir).map_err(|e|e.to_string())?;
    println!("Native built-in and selected registered sections consolidated: {} verified files. out/native-builtins-{id}; additional registered sections and publication are still blocked.",inventory.len());Ok(())
}
fn writer_inventory()->BTreeSet<String>{
    SECTIONS.iter().flat_map(|(_,_,files)|files.iter().map(|f|(*f).to_owned())).collect()
}
fn coverage(required:&BTreeSet<String>,writers:&BTreeSet<String>)->(usize,Vec<String>,Vec<String>){
    (required.intersection(writers).count(),required.difference(writers).cloned().collect(),writers.difference(required).cloned().collect())
}
// Compare against the actual verified existing full pinned manifest, not a
// hand-maintained target count. This is writer coverage, never parity or a
// publication authorization.
pub(super) fn audit(root:&Path,client:&Path)->Result<(),String>{
    super::client_maintenance::closed_ports()?;
    let required=super::bundle_verify::verified_inventory(root,Some(client),true)?;
    let writers=writer_inventory();
    let(matched,missing,extra)=coverage(&required,&writers);
    println!("Native writer inventory: {matched}/{} existing verified runtime files; {} missing, {} extra.",required.len(),missing.len(),extra.len());
    for rel in missing{println!("MISSING WRITER {rel}");}
    for rel in extra{println!("EXTRA WRITER {rel}");}
    println!("Publication blocked: writer coverage is not source parity, manifest generation or transactional publication.");
    Ok(())
}
pub(super) fn run(root:&Path,client:&Path,id:&str)->Result<(),String>{
    if !hex(id,32){return Err("Invalid native stage ID".into());}
    semantic_classic::run_universe(root,client,id)?;
    semantic_classic::run_belts(root,client,id)?;
    semantic_taxonomy::run_types(root,client,id)?;
    semantic_taxonomy::run_skills(root,client,id)?;
    semantic_taxonomy::run_planets(root,client,id)?;
    super::semantic_extensions::run(root,client,id)?;
    super::semantic_industry::run(root,client,id)?;
    super::semantic_catalogue::run(root,client,id)?;
    semantic_classic::run_dungeon_resources(root,client,id)?;
    super::semantic_catalogue::run_dungeons(root,client,id)?;
    super::semantic_catalogue::run_npc_stations(root,client,id)?;
    consolidate(root,client,id)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn inventory_coverage_reports_missing_and_extra(){
        let required=BTreeSet::from(["types/a.tsv".to_owned(),"types/b.tsv".to_owned()]);
        let writers=BTreeSet::from(["types/a.tsv".to_owned(),"types/c.tsv".to_owned()]);
        assert_eq!(coverage(&required,&writers),(1,vec!["types/b.tsv".to_owned()],vec!["types/c.tsv".to_owned()]));
        assert_eq!(writer_inventory().len(),60);
    }
    #[test]fn source_normalization_and_inventory(){
        assert_eq!(source_name("groups").unwrap(),"res:/staticdata/groups.fsdbinary");
        assert!(source_name("../x").is_err());assert!(source_name("res:/a/../b").is_err());
        let files=SECTIONS.iter().flat_map(|(_,_,f)|f.iter()).copied().collect::<BTreeSet<_>>();
        assert_eq!(files.len(),60);
    }
}
