//! Three additional registered runtime sections. Never publish active content.
use std::{collections::BTreeMap,fs::{self,OpenOptions},io::{BufWriter,Write},path::Path};
use super::{unlinked,fresh,bundle_verify::digest,semantic_dogma,semantic_taxonomy,semantic_classic};
pub(super) fn run(root:&Path,client:&Path,id:&str)->Result<(),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid extension stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let(wallet,accounting)=semantic_dogma::wallet_rows(client)?;
    let types=semantic_taxonomy::deploy_types(client)?;
    let deploy=semantic_dogma::deploy_rows(client,&types.groups)?;
    let(beacons,moon_pins)=semantic_classic::moon_beacon_rows(client)?;
    let(licenses,skins,skin_pins)=semantic_taxonomy::skin_rows(client)?;
    unlinked(root)?;let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let label=format!("semantic-extensions-{id}");let stage=out.join(format!("{label}.pending"));let final_dir=out.join(&label);
    fresh(&stage)?;fresh(&final_dir)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    for dir in ["wallet","deploy","moon","skins"]{fs::create_dir(stage.join(dir)).map_err(|e|e.to_string())?;}
    let mut receipt=String::from("runtime-extensions-preview-1\nbuild\t3720952\n");
    let mut pins=BTreeMap::new();
    for (stem,md5) in types.pins.into_iter().chain(moon_pins).chain(skin_pins).chain([("accountingentrytypes".into(),accounting),("spacecomponentsbytype".into(),deploy.md5)]){
        if let Some(old)=pins.insert(stem,md5.clone()){if old!=md5{return Err("Extension source pin conflict".into());}}
    }
    for(rel,header,rows) in [
        ("wallet/entry-types.tsv","#entry_type_id\tname_id",wallet),
        ("deploy/units.tsv","#group_id\tactivate_s\tdecay_s\taccess_range\tallow_user_add\tdeploy_at\town_group_gap\ttractor_max\ttractor_min\tcycle_s\tinhibit_range\tmin_gate_dist\tmax_security",deploy.units),
        ("deploy/injectors.tsv","#type_id\tgroup_id\tcategory_id\tsingleton\tvolume\tname",types.injectors),
        ("moon/beacons.tsv","#moon_id\tsystem_id\tx\ty\tz\tbeacon_id",beacons),
        ("moon/metenox.tsv","#type_id\tcycle_s\treagent_type_id\treagents_per_cycle\tmining_efficiency\tfields",vec![deploy.metenox]),
        ("skins/licenses.tsv","#type_id\tgroup_id\tskin_id\tduration\tsingle_use\tvolume\tname",licenses),
        ("skins/skins.tsv","#skin_id\tvisible\tstructure\thulls",skins)
    ]{
        let mut w=BufWriter::new(OpenOptions::new().write(true).create_new(true).open(stage.join(rel)).map_err(|e|e.to_string())?);
        writeln!(w,"{header}").map_err(|e|e.to_string())?;
        let mut bytes=0usize;
        for line in &rows{
            bytes=bytes.checked_add(line.len()+1).ok_or("Extension output overflow")?;
            if bytes>256*1024*1024||line.contains(['\r','\n']){return Err("Invalid extension output".into());}
            writeln!(w,"{line}").map_err(|e|e.to_string())?;
        }
        w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
        receipt.push_str(&format!("file\t{rel}\t{}\t{}\n",rows.len(),digest(&stage,rel)?));
        println!("{rel}: {} rows",rows.len());
    }
    for(stem,md5) in pins{receipt.push_str(&format!("input\t{stem}\t{md5}\n"));}
    let mut w=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    w.write_all(receipt.as_bytes()).and_then(|_|w.sync_all()).map_err(|e|e.to_string())?;drop(w);
    fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Four registered sections staged: out/{label}. No active content publication.");Ok(())
}
