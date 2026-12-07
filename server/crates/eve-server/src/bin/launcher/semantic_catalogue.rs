//! Native catalogue and foundational agent runtime sections, staged only.
use std::{collections::BTreeMap,fs::{self,OpenOptions},io::{BufWriter,Write},path::Path};
use super::{unlinked,fresh,bundle_verify::digest,semantic_dogma,semantic_classic};
pub(super) fn run(root:&Path,client:&Path,id:&str)->Result<(),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid catalogue stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let(mut rows,pins)=semantic_dogma::catalogue_rows(client)?;
    let(stations,station_pins)=semantic_classic::station_system_rows(client)?;
    let(agent_rows,agent_pins)=semantic_dogma::agent_rows(client,&stations)?;
    rows.extend(agent_rows);
    let(missions,mission_pins)=semantic_dogma::mission_rows(client)?;
    rows.extend(missions);
    let(licences,licence_pins)=semantic_dogma::licence_rows(client)?;rows.extend(licences);
    stage_rows(root,id,"catalogue","runtime-catalogue-preview-1",&["types","agents","cosmetics"],rows,pins.into_iter().chain(station_pins).chain(agent_pins).chain(mission_pins).chain(licence_pins))
}
pub(super) fn run_dungeons(root:&Path,client:&Path,id:&str)->Result<(),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid dungeon stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let(rows,pins)=semantic_dogma::dungeon_rows(client)?;
    stage_rows(root,id,"dungeon-geometry","runtime-dungeon-geometry-preview-1",&["dungeons"],rows,pins.into_iter())
}
pub(super) fn run_npc_stations(root:&Path,client:&Path,id:&str)->Result<(),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid NPC station stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let(rows,pins)=semantic_dogma::npc_station_rows(root,client)?;
    stage_rows(root,id,"npc-stations","runtime-npc-stations-preview-1",&["npc","stations"],rows,pins.into_iter())
}
pub(super) fn stage_rows(root:&Path,id:&str,section:&str,version:&str,dirs:&[&str],rows:semantic_dogma::RuntimeRows,pins:impl Iterator<Item=(String,String)>)->Result<(),String>{
    let mut sources=BTreeMap::new();
    for(s,md5) in pins{
        if let Some(old)=sources.insert(s,md5.clone()){if old!=md5{return Err("Catalogue source conflict".into());}}
    }
    unlinked(root)?;let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let label=format!("semantic-{section}-{id}");let stage=out.join(format!("{label}.pending"));let final_dir=out.join(&label);
    fresh(&stage)?;fresh(&final_dir)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    for dir in dirs{fs::create_dir(stage.join(dir)).map_err(|e|e.to_string())?;}
    let mut receipt=format!("{version}\nbuild\t3720952\n");
    for(rel,header,rows) in rows{
        let mut w=BufWriter::new(OpenOptions::new().write(true).create_new(true).open(stage.join(rel)).map_err(|e|e.to_string())?);
        writeln!(w,"{header}").map_err(|e|e.to_string())?;
        let mut bytes=0usize;
        for row in &rows{
            bytes=bytes.checked_add(row.len()+1).ok_or("Catalogue output overflow")?;
            if bytes>256*1024*1024||row.contains(['\r','\n']){return Err("Invalid catalogue output".into());}
            writeln!(w,"{row}").map_err(|e|e.to_string())?;
        }
        w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
        receipt.push_str(&format!("file\t{rel}\t{}\t{}\n",rows.len(),digest(&stage,rel)?));
        println!("{rel}: {} rows",rows.len());
    }
    for(s,md5) in sources{receipt.push_str(&format!("input\t{s}\t{md5}\n"));}
    let mut w=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    w.write_all(receipt.as_bytes()).and_then(|_|w.sync_all()).map_err(|e|e.to_string())?;drop(w);
    fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Native {section} runtime tables staged in out/{label}; no active content changed.");Ok(())
}
