//! Consolidate all built-in section writers into one verified local stage.
//! Intentionally not a full runtime bundle: the legacy generator discovers
//! additional sections. Never write MANIFEST.tsv or out/content here.
use std::{collections::{BTreeMap,BTreeSet},fs::{self,File,OpenOptions},io::{Read,Write},path::Path};
use super::{unlinked,fresh,bundle_verify::{rel_path,file_rows},semantic_classic,semantic_taxonomy};
const SECTIONS:[(&str,&str,&[&str]);26]=[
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
    ("npc-stations","runtime-npc-stations-preview-1",&["npc/corporations.tsv","npc/components.tsv","npc/reactive-spawn.tsv","npc/bounty.tsv","npc/factions.tsv","npc/types.tsv","npc/regions.tsv","npc/home-pirate.tsv","npc/trades.tsv","npc/loot.tsv","stations/operations.tsv","stations/stations.tsv"]),
    ("economy","runtime-economy-preview-1",&["econ/prices.tsv"]),
    ("lp","runtime-lp-preview-1",&["agents/lp-offers.tsv"]),
    ("salvage","runtime-salvage-preview-1",&["salvage/wrecks.tsv","salvage/yields.tsv"]),
    ("mutators","runtime-mutators-preview-1",&["mutators/ranges.tsv","mutators/mappings.tsv"]),
    ("wormholes","runtime-wormholes-preview-1",&["wormholes/sites.tsv","wormholes/sleepers.tsv"]),
    ("pochven","runtime-pochven-preview-1",&["pochven/triglavians.tsv"]),
    ("proving","runtime-proving-preview-1",&["proving/match_types.tsv","proving/match_rewards.tsv"]),
    ("geodes","runtime-geodes-preview-1",&["mining/geodes.tsv","mining/geode-candidates.tsv"]),
    ("police","runtime-police-preview-1",&["npc/police.tsv","npc/concord.tsv"]),
    ("explore","runtime-explore-preview-1",&["explore/loot.tsv","explore/site-loot.tsv"]),
    ("facwar","runtime-facwar-preview-1",&["facwar/systems.tsv","facwar/scoreboards.tsv","facwar/capture_points.tsv"]),
    ("dailygoals","runtime-dailygoals-preview-1",&["dailygoals/goals.tsv"]),
    ("store","runtime-store-preview-1",&["store/catalogue.tsv","store/types.tsv"]),
    ("conquest","runtime-conquest-preview-1",&["conquest/emitters.tsv","conquest/traders.tsv","conquest/recipes.tsv","conquest/texts.tsv","conquest/textures.tsv","conquest/npcs.tsv"]),
    ("fw-max-lp","runtime-fw-max-lp-preview-1",&["facwar/max_lp.tsv"])
];
// Native price oracle, ported from content_econ.py. Inputs are generated
// in this run, receipt-checked, never read from the active runtime bundle.
const ECON_INPUTS:[(&str,&str);13]=[
    ("content/econ/meta-mult.tsv","meta_group_id\tmult\twhy"),
    ("content/econ/price-overrides.tsv","type_id\tprice\twhy"),
    ("content/econ/recipe-markup.tsv","markup\twhy"),
    ("content/econ/pi-markup.tsv","markup\twhy"),
    ("content/econ/pi-anchor.tsv","scale\twhy"),
    ("content/agents/lp-overrides.tsv","table_id\ttype_id\taction\tlp_cost\tisk_cost\twhy"),
    ("content/agents/emblem-prices.tsv","kind\tid\tlp_cost\twhy"),
    ("content/wormholes/combat-sites.tsv","name\tclass\twhy"),
    ("content/econ/geode-picks.tsv","name\ttier\twhy"),
    ("content/dailygoals/goals.tsv","key\tcategory\tmethod\ttarget\tcareer\tname\tdescription\thelp\tweight\tisk\twhy"),
    ("content/store/offers.tsv","key\tcategory\tselector\tqty\tprice_plx\tbase_plx\tsingle\twhy"),
    ("content/store/categories.tsv","path\tname\twhy"),
    ("content/conquest/season.tsv","key\tfaction_id\tkind\tvalue\twhy")
];
fn econ_source(i:usize)->String{format!("authored:/{}",ECON_INPUTS[i].0)}
fn econ_authored(root:&Path,i:usize)->Result<(Vec<Vec<String>>,String),String>{
    let(path,header)=ECON_INPUTS[i];let mut bytes=Vec::new();
    File::open(rel_path(root,path)?).map_err(|e|e.to_string())?.take(4_194_305).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len()>4_194_304{return Err("Authored economy input too large".into());}
    let hash=super::md5::digest(bytes.as_slice()).map_err(|_|"Authored economy hash failed")?;
    let text=std::str::from_utf8(&bytes).map_err(|_|"Invalid authored input UTF-8")?;
    let mut lines=text.lines().filter(|l|!l.trim().is_empty()&&!l.starts_with('#'));
    if lines.next()!=Some(header){return Err(format!("Invalid authored header: {path}"));}
    let mut rows=Vec::new();
    for l in lines{let r=l.split('\t').map(str::to_owned).collect::<Vec<_>>();
        if r.len()==header.split('\t').count(){rows.push(r);}else if (2..5).contains(&i)||i>=7{return Err(format!("Invalid authored input row: {path}"));}else{eprintln!("Skipping malformed authored row: {path}");}}
    Ok((rows,hash))
}
fn stage_input(root:&Path,id:&str,section:&str,rel:&str,pins:&mut BTreeMap<String,String>)->Result<Vec<Vec<String>>,String>{
    let(_,version,expected)=SECTIONS.iter().find(|(s,_,_)|*s==section).ok_or("Unknown dependency stage")?;
    let stage=root.join("out").join(format!("semantic-{section}-{id}"));unlinked(&stage)?;
    let records=receipt(&stage,version,expected,pins)?;let record=records.get(rel).ok_or("Missing dependency file")?;
    let mut text=String::new();File::open(rel_path(&stage,rel)?).map_err(|e|e.to_string())?.take(268_435_457).read_to_string(&mut text).map_err(|e|e.to_string())?;
    if text.len()>268_435_456{return Err("Dependent file exceeds limit".into());}
    let rows=text.lines().filter(|s|!s.is_empty()&&!s.starts_with('#')).map(|s|s.split('\t').map(str::to_owned).collect::<Vec<_>>()).collect::<Vec<_>>();
    if rows.len() as u64!=record.rows{return Err("Dependent row count changed".into());}
    Ok(rows)
}
fn econ_id(s:&str)->Result<u32,String>{s.parse().map_err(|_|"Invalid economy integer".into())}
fn econ_opt(s:&str)->Result<Option<u32>,String>{if s.is_empty(){Ok(None)}else{econ_id(s).map(Some)}}
fn econ_real(s:&str)->Result<f64,String>{let x=s.parse::<f64>().map_err(|_|"Invalid economy number")?;if x.is_finite(){Ok(x)}else{Err("Non-finite economy input".into())}}
fn econ_cols(r:&[String],n:usize)->Result<(),String>{if r.len()==n{Ok(())}else{Err("Economy input field count mismatch".into())}}
fn econ_show(v:Option<u32>)->String{v.map(|n|n.to_string()).unwrap_or_default()}
type Parts=Vec<(u32,f64)>;
type Prices=BTreeMap<u32,f64>;
fn econ_parts(s:&str)->Result<Parts,String>{
    s.split(';').filter(|s|!s.is_empty()).map(|s|{let(k,v)=s.split_once('=').ok_or("Invalid economy map")?;Ok((econ_id(k)?,econ_real(v)?))}).collect()
}
#[derive(Clone,Default)]
struct Market{group:u32,cat:Option<u32>,market:Option<u32>,base:f64,meta:Option<u32>,parent:Option<u32>,portion:u32,tech:Option<u32>,faction:Option<u32>,race:Option<u32>,wreck:Option<u32>,published:bool}
#[derive(Clone)]
struct Recipe{activity:u32,materials:Parts,quantity:f64}
fn econ_market(rows:Vec<Vec<String>>)->Result<BTreeMap<u32,Market>,String>{
    let mut out=BTreeMap::new();
    for r in rows{econ_cols(&r,14)?;let id=econ_id(&r[0])?;
        let m=Market{group:econ_id(&r[1])?,cat:econ_opt(&r[2])?,market:econ_opt(&r[3])?,base:econ_real(&r[4])?,meta:econ_opt(&r[5])?,parent:econ_opt(&r[8])?,portion:econ_id(&r[12])?.max(1),tech:econ_opt(&r[7])?,faction:econ_opt(&r[9])?,race:econ_opt(&r[10])?,wreck:econ_opt(&r[11])?,published:r[13]=="1"};
        if out.insert(id,m).is_some(){return Err("Duplicate market type".into());}
    }Ok(out)
}
fn econ_recipes(rows:Vec<Vec<String>>)->Result<BTreeMap<u32,Vec<Recipe>>,String>{
    let mut mats=BTreeMap::<(u32,u32),Parts>::new();let mut prods=BTreeMap::<(u32,u32),Parts>::new();
    for r in rows{econ_cols(&r,8)?;let bp=econ_id(&r[0])?;let a=econ_id(&r[1])?;if ![1,9].contains(&a){continue;}
        if r[2]=="material"{mats.entry((bp,a)).or_default().push((econ_id(&r[3])?,econ_real(&r[4])?));}
        else if r[2]=="product"{prods.entry((bp,a)).or_default().push((econ_id(&r[3])?,econ_real(&r[4])?));}}
    let mut out=BTreeMap::<u32,Vec<Recipe>>::new();
    for((bp,a),ps)in prods{for(t,q)in ps{if q>0.0{out.entry(t).or_default().push(Recipe{activity:a,materials:mats.get(&(bp,a)).cloned().unwrap_or_default(),quantity:q});}}}Ok(out)
}
fn econ_positive(rows:Vec<Vec<String>>)->Prices{
    let mut out=BTreeMap::new();for r in rows{match(econ_id(&r[0]),econ_real(&r[1])){(Ok(k),Ok(v))if v>0.0=>{out.insert(k,v);},_=>eprintln!("Skipping invalid authored price/multiplier")}}out
}
fn econ_markup(rows:Vec<Vec<String>>,lo:f64,hi:f64)->Result<f64,String>{
    if rows.len()!=1{return Err("Expected exactly one authored scalar row".into());}
    let v=econ_real(&rows[0][0])?;if v<lo||v>hi{return Err("Authored scalar out of bounds".into());}Ok(v)
}
#[derive(Clone,Copy)]
struct Quote{value:f64,source:&'static str,floor:f64}
struct Recursion<T>{memo:BTreeMap<u32,Option<T>>,path:BTreeSet<u32>,cut:bool}
impl<T> Default for Recursion<T>{fn default()->Self{Self{memo:BTreeMap::new(),path:BTreeSet::new(),cut:false}}}
struct Oracle{market:BTreeMap<u32,Market>,recipes:BTreeMap<u32,Vec<Recipe>>,materials:BTreeMap<u32,Parts>,pi:BTreeMap<u32,(Parts,f64)>,tax:Prices,mult:Prices,overrides:Prices,salvage:Prices,markup:f64,pi_markup:f64,anchor:f64,prices:Recursion<Quote>,build:Recursion<f64>}
impl Oracle{
    fn reference(&mut self,t:u32,d:usize)->Option<f64>{self.price(t,d+1).map(|q|q.value)}
    fn sum(&mut self,parts:&Parts,d:usize)->Option<f64>{if parts.is_empty(){return None;}let mut total=0.0;for &(t,q)in parts{let p=self.reference(t,d)?;if p<=0.0{return None;}total+=p*q;}Some(total)}
    fn derive(&mut self,t:u32,d:usize)->Option<(f64,&'static str)>{
        if let Some(&p)=self.overrides.get(&t){return Some((p,"override"));}
        for r in self.recipes.get(&t).cloned().unwrap_or_default(){if let Some(v)=self.sum(&r.materials,d){return Some((self.markup*v/r.quantity,if r.activity==9{"reaction"}else{"recipe"}));}}
        if let Some((ins,q))=self.pi.get(&t).cloned(){
            if let Some(&tax)=self.tax.get(&t){if !ins.iter().any(|(m,_)|self.pi.contains_key(m)){return Some((self.anchor*tax,"pi"));}}
            if q>0.0{if let Some(v)=self.sum(&ins,d){return Some((self.pi_markup*v/q,"pi"));}}
        }
        let row=self.market.get(&t).cloned().unwrap_or_default();
        if row.base>0.0{return Some((row.base,"base"));}
        if let(Some(parent),Some(mult))=(row.parent,row.meta.and_then(|m|self.mult.get(&m).copied())){if let Some(v)=self.reference(parent,d).filter(|p|*p>0.0){return Some((v*mult,"parent"));}}
        self.salvage.get(&t).map(|&v|(v,"override"))
    }
    fn price(&mut self,t:u32,d:usize)->Option<Quote>{
        if let Some(&q)=self.prices.memo.get(&t){return q;}
        if d>12||self.prices.path.contains(&t){self.prices.cut=true;return None;}
        let outer=self.prices.cut;self.prices.cut=false;self.prices.path.insert(t);
        let got=self.derive(t,d).map(|(value,source)|{
            let mut floor=0.0;for(m,q)in self.materials.get(&t).cloned().unwrap_or_default(){if m!=t{floor+=self.reference(m,d).unwrap_or(0.0)*q;}}
            floor/=self.market.get(&t).map(|m|m.portion.max(1)).unwrap_or(1) as f64;
            Quote{value:value.max(floor),source,floor}
        });
        self.prices.path.remove(&t);if !self.prices.cut{self.prices.memo.insert(t,got);}self.prices.cut|=outer;got
    }
    fn build_min(&mut self,t:u32,d:usize)->Option<f64>{
        if let Some(&v)=self.build.memo.get(&t){return v;}
        if d>12||self.build.path.contains(&t){self.build.cut=true;return None;}
        let outer=self.build.cut;self.build.cut=false;self.build.path.insert(t);let mut best:Option<f64>=None;
        for r in self.recipes.get(&t).cloned().unwrap_or_default(){
            if r.materials.is_empty(){continue;}let factor=if r.activity==1{0.9}else{1.0};let mut total=0.0;let mut valid=true;
            for(m,q)in r.materials{let Some(p)=self.reference(m,d).filter(|p|*p>0.0)else{valid=false;break;};
                let unit=self.build_min(m,d+1).map(|v|v.min(p)).unwrap_or(p);total+=q*factor*unit;}
            if valid{let p=total/r.quantity;best=Some(best.map(|v|v.min(p)).unwrap_or(p));}
        }
        self.build.path.remove(&t);if !self.build.cut{self.build.memo.insert(t,best);}self.build.cut|=outer;best
    }
}
fn economy_stage(root:&Path,id:&str)->Result<(),String>{
    let mut pins=BTreeMap::new();
    let market=econ_market(stage_input(root,id,"catalogue","types/market.tsv",&mut pins)?)?;
    let recipes=econ_recipes(stage_input(root,id,"industry","industry/blueprints.tsv",&mut pins)?)?;
    let mut materials=BTreeMap::<u32,Parts>::new();
    for r in stage_input(root,id,"catalogue","types/materials.tsv",&mut pins)?{econ_cols(&r,3)?;materials.entry(econ_id(&r[0])?).or_default().push((econ_id(&r[1])?,econ_real(&r[2])?));}
    let mut pi=BTreeMap::new();let mut tax=Prices::new();
    for r in stage_input(root,id,"planets","planets/pi-statics.tsv",&mut pins)?{match r.first().map(String::as_str){
        Some("schematic")=>{econ_cols(&r,6)?;let mut ins=econ_parts(&r[4])?;ins.sort_by_key(|(k,_)|*k);for(t,q)in econ_parts(&r[5])?{pi.entry(t).or_insert((ins.clone(),q));}},
        Some("taxmult")=>{econ_cols(&r,3)?;let v=econ_real(&r[2])?;if v>0.0{tax.insert(econ_id(&r[1])?,v);}},
        _=>{}
    }}
    let mut tiers=BTreeMap::<u32,u8>::new();
    for(&t,rs)in &recipes{let t2=market.get(&t).is_some_and(|m|m.meta==Some(2));for r in rs{for &(m,_)in &r.materials{if market.get(&m).is_some_and(|m|m.group==754){*tiers.entry(m).or_default()|=if t2{2}else{1};}}}}
    let salvage=tiers.into_iter().map(|(id,mask)|(id,match mask{1=>2000.0,3=>6000.0,_=>18000.0})).collect();
    let mut authored=Vec::new();for i in 0..5{let(rows,hash)=econ_authored(root,i)?;pins.insert(econ_source(i),hash);authored.push(rows);}
    let mut a=authored.into_iter();
    let mult=econ_positive(a.next().ok_or("Missing multipliers")?);let overrides=econ_positive(a.next().ok_or("Missing overrides")?);
    let markup=econ_markup(a.next().ok_or("Missing recipe markup")?,1.0,2.0)?;
    let pi_markup=econ_markup(a.next().ok_or("Missing PI markup")?,1.0,2.0)?;
    let anchor=econ_markup(a.next().ok_or("Missing PI anchor")?,0.05,4.0)?;
    let mut oracle=Oracle{market,recipes,materials,pi,tax,mult,overrides,salvage,markup,pi_markup,anchor,prices:Recursion::default(),build:Recursion::default()};
    let ids=oracle.market.iter().filter(|(_,m)|m.market.is_some()).map(|(&id,_)|id).collect::<Vec<_>>();let mut rows=Vec::new();
    for id in ids{if let Some(q)=oracle.price(id,0){let bm=oracle.build_min(id,0);
        if !q.value.is_finite()||!q.floor.is_finite()||bm.is_some_and(|p|!p.is_finite()){return Err("Non-finite derived price".into());}
        let m=&oracle.market[&id];rows.push(format!("{id}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",q.value,q.source,q.floor,econ_show(m.cat),m.group,econ_show(m.meta),m.portion,bm.map(|v|v.to_string()).unwrap_or_default()));
    }}
    if rows.is_empty(){return Err("No market prices derived".into());}
    super::semantic_catalogue::stage_rows(root,id,"economy","runtime-economy-preview-1",&["econ"],vec![("econ/prices.tsv","#type_id\tref_price\tsource\tfloor_price\tcategory_id\tgroup_id\tmeta_group_id\tportion_size\tbuild_min",rows)],pins.into_iter())
}
// The LP store is authored/reference-derived, not a live TQ store dump.
// Exact table classification, deterministic IDs, price identity and authored
// overrides follow tools/content_lp.py.
#[derive(Default)]
struct Corp{faction:Option<u32>,activity:Option<u32>,tables:Vec<u32>,name:String}
struct Faction{militia:Option<u32>,races:Vec<u32>,stems:BTreeSet<String>}
fn list_ids(s:&str)->Result<Vec<u32>,String>{s.split(',').filter(|s|!s.is_empty()).map(econ_id).collect()}
fn lp_stem(s:&str)->String{
    let lower=s.replace(['\'','’'],"").to_lowercase();
    let mut words=lower.split_whitespace();let first=words.next().unwrap_or("");
    if first=="the"{words.next().unwrap_or("").into()}else{first.into()}
}
fn classify_lp(members:&[u32],corps:&BTreeMap<u32,Corp>,militia:&BTreeSet<u32>)->(&'static str,Option<u32>){
    if members.iter().all(|&c|c==1000419){return ("heraldry",None);}
    if members.iter().all(|c|militia.contains(c)){return ("fw",None);}
    let mut counts=BTreeMap::<(bool,u32),usize>::new();for c in members{let f=corps[c].faction;*counts.entry((f.is_none(),f.unwrap_or(0))).or_default()+=1;}
    let mut winner=None;let mut top=0;
    for((none,id),count)in counts{if count>top{top=count;winner=if none{None}else{Some(id)};}}
    if winner.is_none()||(top as f64)<0.9*members.len() as f64{return (if members.len()>=20{"universal"}else{"special"},None);}
    let military=members.iter().filter(|c|corps[*c].activity==Some(5)).count();
    (if members.len()>=7&&(military as f64)<0.5*members.len() as f64{"bulk"}else{"faction"},winner)
}
fn lp_round(x:f64)->f64{
    if x<=0.0{return 0.0;}let e=x.log10().floor()-1.0;
    if e>=0.0{let d=10f64.powf(e);(x/d).round_ties_even()*d}else{x.round_ties_even()}
}
fn lp_price(value:f64,req:f64)->Result<(u64,u64),String>{
    let lp=lp_round((value*0.6-req)/1000.0).max(100.0);
    let isk=(value-lp*1000.0-req).round_ties_even().max(0.0);
    if !lp.is_finite()||!isk.is_finite()||lp>=u64::MAX as f64||isk>=u64::MAX as f64{return Err("LP price overflow".into());}
    Ok((lp as u64,isk as u64))
}
type Offer=(u32,u64,u64,Option<u32>);
fn derived_prices(root:&Path,id:&str,pins:&mut BTreeMap<String,String>)->Result<Prices,String>{
    let mut out=Prices::new();for r in stage_input(root,id,"economy","econ/prices.tsv",pins)?{econ_cols(&r,9)?;out.insert(econ_id(&r[0])?,econ_real(&r[1])?);}Ok(out)
}
fn lp_stage(root:&Path,client:&Path,id:&str)->Result<(),String>{
    let mut pins=BTreeMap::new();
    let market=econ_market(stage_input(root,id,"catalogue","types/market.tsv",&mut pins)?)?;
    let prices=derived_prices(root,id,&mut pins)?;
    let mut products=BTreeMap::new();
    for r in stage_input(root,id,"industry","industry/blueprints.tsv",&mut pins)?{
        econ_cols(&r,8)?;if r[1]=="1"&&r[2]=="product"{products.entry(econ_id(&r[0])?).or_insert(econ_id(&r[3])?);}
    }
    let mut corps=BTreeMap::new();
    for r in stage_input(root,id,"npc-stations","npc/corporations.tsv",&mut pins)?{
        econ_cols(&r,14)?;corps.insert(econ_id(&r[0])?,Corp{faction:econ_opt(&r[1])?,activity:econ_opt(&r[8])?,tables:list_ids(&r[11])?,name:r[13].clone()});
    }
    let mut factions=BTreeMap::new();
    for r in stage_input(root,id,"npc-stations","npc/factions.tsv",&mut pins)?{
        econ_cols(&r,20)?;let fid=econ_id(&r[0])?;
        let mut stems=r[12..15].iter().chain(std::iter::once(&r[18])).map(|s|lp_stem(s)).filter(|s|!s.is_empty()).collect::<BTreeSet<_>>();
        stems.extend(corps.values().filter(|c|c.faction==Some(fid)).map(|c|lp_stem(&c.name)).filter(|s|!s.is_empty()));
        factions.insert(fid,Faction{militia:econ_opt(&r[2])?,races:list_ids(&r[4])?,stems});
    }
    // Factions absent from factions.tsv may still have corporation stems.
    for c in corps.values(){if let Some(fid)=c.faction{let f=factions.entry(fid).or_insert_with(||Faction{militia:None,races:vec![],stems:BTreeSet::new()});let stem=lp_stem(&c.name);if !stem.is_empty(){f.stems.insert(stem);}}}
    let wanted=market.iter().filter(|(_,m)|m.meta==Some(4)||m.cat==Some(20)).map(|(&t,_)|t).collect::<BTreeSet<_>>();
    let(names,name_pins)=super::semantic_dogma::lp_names(client,&wanted)?;
    for(k,v)in name_pins{let key=source_name(&k)?;if let Some(old)=pins.insert(key,v.clone()){if old!=v{return Err("LP name source changed".into());}}}
    let mut condensers=BTreeMap::new();
    let fw=[("24th Imperial Crusade","LM-Composite Molecular Condenser"),("State Protectorate","AG-Composite Molecular Condenser"),("Federal Defense Union","CV-Composite Molecular Condenser"),("Tribal Liberation Force","AV-Composite Molecular Condenser")];
    for r in stage_input(root,id,"types","types/typedata.tsv",&mut pins)?{
        if r.first().map(String::as_str)==Some("type")&&r.len()>=14&&fw.iter().any(|(_,n)|*n==r[13]){condensers.entry(r[13].clone()).or_insert(econ_id(&r[1])?);}
    }
    let brands=corps.values().map(|c|lp_stem(&c.name)).filter(|s|!s.is_empty()).collect::<BTreeSet<_>>();
    let militia=factions.values().filter_map(|f|f.militia).collect::<BTreeSet<_>>();
    let mut tables=BTreeMap::<u32,Vec<u32>>::new();for(&id,c)in &corps{for &t in &c.tables{tables.entry(t).or_default().push(id);}}
    let classes=tables.iter().map(|(&id,m)|(id,classify_lp(m,&corps,&militia))).collect::<BTreeMap<_,_>>();
    let sellable=|t:u32|market.get(&t).is_some_and(|m|m.published&&m.market.is_some())&&prices.contains_key(&t);
    let mut cache=BTreeMap::<(&str,Option<u32>),Vec<u32>>::new();let mut offers=BTreeMap::<u32,BTreeMap<u32,Offer>>::new();
    for(&table,&(class,faction))in &classes{
        let ids=cache.entry((class,faction)).or_insert_with(||match class{
            "universal"=>market.iter().filter(|&(&t,m)|m.cat==Some(20)&&m.group!=303&&m.meta.is_none()&&sellable(t)&&names.get(&t).is_some_and(|s|brands.contains(&lp_stem(s)))).map(|(&t,_)|t).collect(),
            "bulk"=>{let Some(f)=faction.and_then(|f|factions.get(&f)).filter(|f|f.races.len()==1)else{return vec![];};
                products.iter().filter(|&(&bp,&prod)|sellable(bp)&&market.get(&prod).is_some_and(|m|m.race==Some(f.races[0])&&matches!(m.cat,Some(6|7))&&m.tech==Some(1)&&m.meta.is_none_or(|x|x==1))).map(|(&bp,_)|bp).collect()},
            "faction"=>{let Some(f)=faction.and_then(|f|factions.get(&f))else{return vec![];};
                market.iter().filter(|&(&t,m)|m.meta==Some(4)&&sellable(t)&&names.get(&t).is_some_and(|s|f.stems.contains(&lp_stem(s)))).map(|(&t,_)|t).collect()},
            _=>vec![]
        });
        let got=offers.entry(table).or_default();
        for &t in ids.iter(){let m=&market[&t];let p=prices[&t];let mut qty=1u32;
            if m.cat==Some(8)&&p>0.0{while qty<10000&&p*qty as f64*0.6<100_000.0{qty*=10;}}
            let req=if class=="faction"{m.parent.filter(|r|prices.contains_key(r))}else{None};
            let(lp,isk)=lp_price(p*qty as f64,req.map(|r|prices[&r]).unwrap_or(0.0))?;
            got.insert(t,(qty,lp,isk,req));
        }
    }
    let(override_rows,hash)=econ_authored(root,5)?;pins.insert(econ_source(5),hash);
    let(emblem_rows,hash)=econ_authored(root,6)?;pins.insert(econ_source(6),hash);
    let mut emblem=BTreeMap::new();for r in emblem_rows{
        if matches!(r[0].as_str(),"group"|"category"){if let(Ok(key),Ok(lp))=(econ_id(&r[1]),r[2].parse::<u64>()){if lp>0{emblem.entry((r[0].clone(),key)).or_insert(lp);continue;}}}
        eprintln!("Skipping malformed emblem price");
    }
    if let Some((&table,_))=classes.iter().find(|(_,c)|c.0=="heraldry"){
        let mut licences=BTreeSet::new();
        for r in stage_input(root,id,"catalogue","cosmetics/ship-licences.tsv",&mut pins)?{econ_cols(&r,5)?;licences.insert((econ_id(&r[1])?,econ_id(&r[2])?,econ_id(&r[3])?));}
        let mut seen=BTreeSet::new();let mut skipped=0;
        for(lic,ship,cosmetic)in licences{
            if !seen.insert(lic){continue;}if ![1,2].contains(&cosmetic)||!market.contains_key(&lic){skipped+=1;continue;}
            if let Some(m)=market.get(&ship){let lp=emblem.get(&("group".into(),m.group)).or_else(||m.cat.and_then(|c|emblem.get(&("category".into(),c))));
                if let Some(&lp)=lp{offers.entry(table).or_default().insert(lic,(1,lp,0,None));continue;}
            }skipped+=1;
        }if skipped>0{println!("Heraldry licences excluded by reference rules: {skipped}");}
    }
    for(cname,tname)in fw{
        if let(Some((&corp,_)),Some(&t))=(corps.iter().rev().find(|(_,c)|c.name==cname),condensers.get(tname)){
            if let Some((&table,_))=tables.iter().find(|(table,m)|m.as_slice()==[corp]&&classes[*table].0=="fw"){offers.entry(table).or_default().insert(t,(1,600,500000,None));}
        }
    }
    let mut overrides=BTreeMap::new();
    for r in override_rows{
        if let(Ok(table),Ok(t))=(econ_id(&r[0]),econ_id(&r[1])){
            let lp=if r[3].is_empty(){Ok(None)}else{r[3].parse::<u64>().map(Some)};
            let isk=if r[4].is_empty(){Ok(None)}else{r[4].parse::<u64>().map(Some)};
            if let(Ok(lp),Ok(isk))=(lp,isk){
                if r[2]=="remove"{overrides.insert((table,t),(r[2].clone(),0,0));continue;}
                if matches!(r[2].as_str(),"add"|"price"){if let(Some(lp),Some(isk))=(lp,isk){overrides.insert((table,t),(r[2].clone(),lp,isk));continue;}}
            }
        }eprintln!("Skipping malformed LP override");
    }
    for((table,t),(action,lp,isk))in overrides{
        let got=offers.entry(table).or_default();if action=="remove"{got.remove(&t);}else if action=="price"&&got.contains_key(&t){let o=got.get_mut(&t).ok_or("Missing existing offer")?;o.1=lp;o.2=isk;}else{got.insert(t,(1,lp,isk,None));}
    }
    let mut rows=Vec::new();for(table,ts)in offers{
        if ts.len()>10000{return Err("LP table exceeds offer stride".into());}
        for(n,(t,(qty,lp,isk,req)))in ts.into_iter().enumerate(){let oid=table as u64*10000+n as u64;
            rows.push(format!("{table}\t{oid}\t{t}\t{qty}\t{lp}\t{isk}\t{}",req.map(|v|format!("{v}=1")).unwrap_or_default()));
            if rows.len()>2_000_000{return Err("LP offer output limit".into());}
        }
    }
    if rows.is_empty(){return Err("No LP offers derived".into());}
    super::semantic_catalogue::stage_rows(root,id,"lp","runtime-lp-preview-1",&["agents"],vec![("agents/lp-offers.tsv","#table_id\toffer_id\ttype_id\tqty\tlp_cost\tisk_cost\treq_items",rows)],pins.into_iter())
}
// Reference salvage distribution: authored size classes and weights, not
// invented client drop tables. Sort once rather than repeatedly scan ranks.
fn salvage_size(g:u32)->u32{match g{
    25|31|237|324|420|541|830|831|834|893|1283|1305|1527|1534=>1,
    27|30|485|513|547|659|883|898|900|902|1538|4594=>3,
    _=>2
}}
fn salvage_rows(market:&BTreeMap<u32,Market>,prices:&Prices)->(Vec<String>,Vec<String>){
    let mut by=BTreeMap::<u32,(u32,BTreeSet<u32>)>::new();
    for m in market.values(){if m.cat==Some(6){if let Some(w)=m.wreck.filter(|w|*w!=0){
        let v=by.entry(w).or_default();v.0=v.0.max(salvage_size(m.group));v.1.insert(m.race.filter(|r|*r!=0).or(m.faction).unwrap_or(0));
    }}}
    let mut races=BTreeSet::new();let mut wrecks=Vec::new();
    for(w,(s,rs))in by{let race=if rs.len()==1{rs.first().copied().unwrap_or(0)}else{0};if race!=0{races.insert(race);}wrecks.push(format!("{w}\t{s}\t{race}"));}
    let value=|t:u32|prices.get(&t).copied().unwrap_or(market[&t].base);
    let mut ordered=market.iter().filter(|(_,m)|m.published&&m.group==754).map(|(&t,_)|t).collect::<Vec<_>>();
    ordered.sort_by(|a,b|value(*a).total_cmp(&value(*b)).then(a.cmp(b)));
    let n=ordered.len();let mut yields=Vec::new();let weights=[[70,25,5],[25,55,20],[5,30,65]];
    for size in 1..=3{for(rank,race)in std::iter::once(0).chain(races.iter().copied()).enumerate(){
        for(pos,&t)in ordered.iter().enumerate(){let b=if pos<n/3{0}else if pos<2*n/3{1}else{2};
            let mut weight=weights[size-1][b];if race!=0&&pos%4==(rank-1)%4{weight*=3;}
            yields.push((size,race,t,weight,4-b,value(t)));
        }
    }}
    yields.sort_by_key(|r|(r.0,r.1,r.2));
    (wrecks,yields.into_iter().map(|(s,r,t,w,hi,v)|format!("{s}\t{r}\t{t}\t{w}\t1\t{hi}\t{v}")).collect())
}
fn salvage_stage(root:&Path,id:&str)->Result<(),String>{
    let mut pins=BTreeMap::new();let market=econ_market(stage_input(root,id,"catalogue","types/market.tsv",&mut pins)?)?;
    let prices=derived_prices(root,id,&mut pins)?;let(wrecks,yields)=salvage_rows(&market,&prices);
    if wrecks.is_empty()||yields.is_empty(){return Err("Empty derived salvage tables".into());}
    super::semantic_catalogue::stage_rows(root,id,"salvage","runtime-salvage-preview-1",&["salvage"],vec![
        ("salvage/wrecks.tsv","#wreck_type_id\tsize\trace_id",wrecks),
        ("salvage/yields.tsv","#size\trace_id\ttype_id\tweight\tqty_min\tqty_max\tvalue",yields)
    ],pins.into_iter())
}
// J-space and Pochven derive from the same verified typedata/market
// records as the legacy generators. Reuse the existing NPC capability rules.
fn sleeper_class(group:u32)->Option<(&'static str,&'static str)>{Some(match group{
    959=>("Battleship","sleepless"),960=>("Battleship","awakened"),961=>("Battleship","emergent"),
    982=>("Cruiser","sleepless"),984=>("Cruiser","awakened"),986=>("Cruiser","emergent"),
    983=>("Frigate","sleepless"),985=>("Frigate","awakened"),987=>("Frigate","emergent"),_=>return None
})}
fn trig_class(group:u32)->Option<&'static str>{Some(match group{25=>"Frigate",420=>"Destroyer",26=>"Cruiser",419=>"BattleCruiser",27=>"Battleship",485=>"Dreadnought",_=>return None})}
fn special_npc_rows(types:&[Vec<String>],market:&BTreeMap<u32,Market>)->Result<(Vec<String>,Vec<String>),String>{
    let mut ships=BTreeMap::new();let mut ambiguous=BTreeSet::new();
    for r in types{
        if r.first().map(String::as_str)!=Some("type"){continue;}econ_cols(r,14)?;
        if r[3]=="6"&&r[4]=="1"&&trig_class(econ_id(&r[2])?).is_some()&&!r[13].trim().is_empty(){
            let name=r[13].trim();let group=econ_id(&r[2])?;
            if ships.entry(name).or_insert(group)!=&group{ambiguous.insert(name);}
        }
    }
    let mut sleepers=BTreeMap::new();let mut trigs=BTreeMap::new();
    for r in types{
        if r.first().map(String::as_str)!=Some("type"){continue;}
        let id=econ_id(&r[1])?;let group=econ_id(&r[2])?;
        let sl=sleeper_class(group);
        let trig=r[3]=="11"&&market.get(&id).is_some_and(|m|m.faction==Some(500026));
        if sl.is_none()&&!trig{continue;}let effects=list_ids(&r[11])?;if effects.is_empty(){continue;}
        let attrs=econ_parts(&r[12])?.into_iter().collect::<BTreeMap<_,_>>();
        let (needs,role)=super::semantic_dogma::special_npc_needs(attrs,effects);
        let wreck=econ_show(market.get(&id).and_then(|m|m.wreck));
        if let Some((class,rank))=sl{
            sleepers.insert(id,format!("{id}\t{group}\t{class}\t{rank}\t{needs}\t{role}\t{wreck}\t[V-data] group {group}, effects {}",r[11]));
        }
        if trig{
            let name=r[13].trim();let words=name.split_whitespace().collect::<Vec<_>>();
            if words.len()<2||name.contains("TTC-")||name.contains("Test"){continue;}
            let hull=words[words.len()-1];if ambiguous.contains(hull){continue;}
            if let Some(class)=ships.get(hull).and_then(|g|trig_class(*g)){
                let rank=words[..words.len()-1].join(" ");
                trigs.insert(id,format!("{id}\t{group}\t{class}\t{rank}\t{needs}\t{role}\t{wreck}\t[V-data] faction 500026, ship {hull}, effects {}",r[11]));
            }
        }
    }
    Ok((sleepers.into_values().collect(),trigs.into_values().collect()))
}
fn wormhole_site_rows(dungeons:Vec<Vec<String>>,names:&BTreeMap<u32,String>,combat:&BTreeMap<String,u32>)->Result<Vec<String>,String>{
    let mut out=BTreeMap::new();let mut seen=BTreeSet::new();
    for r in dungeons{
        if r.len()<8{return Err("Invalid dungeon dependency".into());}
        if r[2]!="500021"||!matches!(r[3].as_str(),"3"|"4"|"5"){continue;}
        let id=econ_id(&r[0])?;let arch=econ_opt(&r[1])?.unwrap_or(0);
        if ![24,44,45,30,27].contains(&arch){continue;}
        let name=econ_opt(&r[7])?.and_then(|n|names.get(&n)).map(|s|s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        let words=name.split_whitespace().collect::<Vec<_>>();if words.is_empty()||words.contains(&"OLD"){continue;}
        let stem=words.iter().find(|w|matches!(**w,"Perimeter"|"Frontier"|"Core")).copied();
        let family=if stem.is_some()&&arch==30&&words.last()==Some(&"Reservoir"){"gas"}
            else if stem.is_some()&&arch==27&&words.last()==Some(&"Deposit"){"ore"}
            else if stem.is_some()&&[44,24].contains(&arch)&&words.first()==Some(&"Forgotten"){"relic"}
            else if stem.is_some()&&[45,24].contains(&arch)&&words.first()==Some(&"Unsecured"){"data"}
            else if arch==24{if let Some(c)=combat.get(&name){seen.insert(name.clone());out.insert(id,format!("{id}\t{c}\t{c}\tcombat\t[A] {name}: class {c} by name (combat-sites.tsv)"));}continue;}
            else{continue;};
        let stem=stem.ok_or("Missing wormhole name stem")?;let (lo,hi)=match stem{"Perimeter"=>(1,2),"Frontier"=>(3,4),_=>(5,6)};
        let hi=if matches!(family,"gas"|"ore"){6}else{hi};
        out.insert(id,format!("{id}\t{lo}\t{hi}\t{family}\t[A] {name}: {stem} tier, difficulty {}",r[3]));
    }
    if combat.keys().any(|n|!seen.contains(n)){return Err(format!("Authored wormhole combat names unmatched: {}",combat.keys().filter(|n|!seen.contains(*n)).count()));}
    Ok(out.into_values().collect())
}
fn wormhole_stage(root:&Path,client:&Path,id:&str)->Result<(),String>{
    let mut pins=BTreeMap::new();
    let market=econ_market(stage_input(root,id,"catalogue","types/market.tsv",&mut pins)?)?;
    let types=stage_input(root,id,"types","types/typedata.tsv",&mut pins)?;
    let(sleepers,trigs)=special_npc_rows(&types,&market)?;
    if sleepers.is_empty()||trigs.is_empty(){return Err("Empty special NPC table".into());}
    super::semantic_catalogue::stage_rows(root,id,"pochven","runtime-pochven-preview-1",&["pochven"],vec![("pochven/triglavians.tsv","#type_id\tgroup_id\tclass\trank\tneeds\trole\twreck_type_id\twhy",trigs)],pins.clone().into_iter())?;
    let dungeons=stage_input(root,id,"dungeon-geometry","dungeons/dungeons.tsv",&mut pins)?;
    let mut mids=BTreeSet::new();
    for r in &dungeons{if r.len()>=8&&r[2]=="500021"{if let Some(mid)=econ_opt(&r[7])?{mids.insert(mid);}}}
    let(names,hash,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let key=source_name("en-us")?;if let Some(old)=pins.insert(key,hash.clone()){if old!=hash{return Err("Wormhole localization changed".into());}}
    let(rows,hash)=econ_authored(root,7)?;pins.insert(econ_source(7),hash);
    let mut combat=BTreeMap::new();
    for r in rows{let name=r[0].split_whitespace().collect::<Vec<_>>().join(" ");let c=econ_id(&r[1])?;
        if name.is_empty()||!(1..=6).contains(&c)||combat.insert(name,c).is_some(){return Err("Invalid/duplicate authored wormhole class".into());}}
    let sites=wormhole_site_rows(dungeons,&names,&combat)?;
    if sites.is_empty(){return Err("Empty wormhole sites".into());}
    super::semantic_catalogue::stage_rows(root,id,"wormholes","runtime-wormholes-preview-1",&["wormholes"],vec![
        ("wormholes/sites.tsv","#dungeon_id\tclass_lo\tclass_hi\tfamily\twhy",sites),
        ("wormholes/sleepers.tsv","#type_id\tgroup_id\tclass\trank\tneeds\trole\twreck_type_id\twhy",sleepers)
    ],pins.into_iter())
}
// Bind the optional local pick file's *absence* too: if it appears during
// extraction, the stage refuses rather than consolidating stale choices.
const LOCAL_GEODE_SOURCE:&str="authored:/out/geode-picks.local.tsv";
fn local_geode_picks(root:&Path)->Result<(Vec<(String,u32)>,String),String>{
    let path=root.join("out/geode-picks.local.tsv");
    match fs::symlink_metadata(&path){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok((vec![],String::from("00000000000000000000000000000000"))),
        Err(e)=>Err(e.to_string()),
        Ok(_)=>{
            let mut bytes=Vec::new();File::open(rel_path(root,"out/geode-picks.local.tsv")?).map_err(|e|e.to_string())?.take(4_194_305).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
            if bytes.len()>4_194_304{return Err("Local geode picks exceed limit".into());}
            let hash=super::md5::digest(bytes.as_slice()).map_err(|_|"Geode input hash failed")?;
            let text=std::str::from_utf8(&bytes).map_err(|_|"Invalid local picks encoding")?;
            let mut lines=text.lines().filter(|l|!l.trim().is_empty()&&!l.trim_start().starts_with('#'));
            if !lines.next().is_some_and(|l|l.split('\t').take(2).eq(["name","tier"])){return Err("Invalid local geode header".into());}
            let mut out=Vec::new();
            for l in lines{let mut f=l.split('\t');let name=f.next().unwrap_or("").trim();let tier=econ_id(f.next().ok_or("Missing geode tier")?)?;
                if name.is_empty()||!(1..=3).contains(&tier){return Err("Invalid local geode pick".into());}out.push((name.to_owned(),tier));}
            Ok((out,hash))
        }
    }
}
fn geode_stage(root:&Path,client:&Path,id:&str)->Result<(),String>{
    let(candidates,source)=super::semantic_dogma::geode_candidates(client)?;
    let mut pins=source.into_iter().collect::<BTreeMap<_,_>>();
    let(rows,hash)=econ_authored(root,8)?;pins.insert(econ_source(8),hash);
    let mut picks=Vec::new();
    for r in rows{let name=r[0].trim();let tier=econ_id(&r[1])?;if name.is_empty()||!(1..=3).contains(&tier){return Err("Invalid authored geode pick".into());}picks.push((name.to_owned(),tier));}
    let(local,hash)=local_geode_picks(root)?;pins.insert(LOCAL_GEODE_SOURCE.into(),hash);picks.extend(local);
    let mut chosen=BTreeMap::new();
    for(name,tier)in picks{let mut found=false;for(&tid,(n,_,_))in &candidates{
        if n==&name{found=true;if let Some(old)=chosen.insert(tid,tier){if old!=tier{return Err("Geode candidate assigned two tiers".into());}}}
    }if !found{return Err("Authored geode pick matches no candidate".into());}}
    if candidates.is_empty(){return Err("No geode candidates".into());}
    let rows=chosen.into_iter().map(|(t,tier)|format!("{t}\t{tier}")).collect();
    let cands=candidates.into_iter().map(|(t,(n,g,v))|format!("{t}\t{n}\t{g}\t{v}")).collect();
    super::semantic_catalogue::stage_rows(root,id,"geodes","runtime-geodes-preview-1",&["mining"],vec![
        ("mining/geodes.tsv","#type_id\ttier",rows),("mining/geode-candidates.tsv","#type_id\tname\tgroup_id\tvolume",cands)
    ],pins.into_iter())
}
// The police rules are exact names/prefixes from content_police.py;
// no fallback NPC IDs or invented forces.
fn police_rows(types:&[Vec<String>])->Result<(Vec<String>,Vec<String>),String>{
    const FORCES:[(&str,u32,&str);7]=[
        ("Caldari Police",500001,"chatCaldariStatePoliceWarning"),("Minmatar Security",500002,"chatMinmatarRepublicPoliceWarning"),
        ("Amarr Surveillance",500003,"chatAmarrEmpirePoliceWarning"),("Gallente Police",500004,"chatGallenteFederationPoliceWarning"),
        ("CONCORD SWAT",500006,"chatDefaultPoliceWarning"),("Ammatar Surveillance",500007,"chatDefaultPoliceWarning"),
        ("Khanid Surveillance",500008,"chatDefaultPoliceWarning")
    ];
    const ROLES:[(&str,&str);7]=[
        ("CONCORD Police Commander","executioner"),("CONCORD Police Captain","captain"),("CONCORD Police Officer","officer"),
        ("DED Special Operation Officer","special_frigate"),("DED Special Operation Commander","special_battleship"),
        ("CONCORD SWAT Officer","swat_frigate"),("CONCORD SWAT Commander","swat_battleship")
    ];
    let mut forces=BTreeMap::<u32,(&str,Vec<u32>)>::new();let mut names=BTreeMap::new();
    for r in types{if r.first().map(String::as_str)!=Some("type"){continue;}econ_cols(r,14)?;
        let id=econ_id(&r[1])?;let name=r[13].as_str();
        names.entry(name).and_modify(|old:&mut u32|*old=(*old).min(id)).or_insert(id);
        if r[2]=="182"{if let Some((_,f,w))=FORCES.iter().find(|(p,_,_)|name.starts_with(p)){
            forces.entry(*f).or_insert_with(||(*w,vec![])).1.push(id);
        }}
    }
    let police=forces.into_iter().map(|(f,(w,mut ids))|{ids.sort_unstable();format!("{f}\t{w}\t{}",ids.into_iter().map(|n|n.to_string()).collect::<Vec<_>>().join(","))}).collect();
    let concord=ROLES.iter().filter_map(|(n,r)|names.get(n).map(|id|format!("{r}\t{id}"))).collect();Ok((police,concord))
}
fn police_stage(root:&Path,id:&str)->Result<(),String>{
    let mut pins=BTreeMap::new();let types=stage_input(root,id,"types","types/typedata.tsv",&mut pins)?;
    let(police,concord)=police_rows(&types)?;
    super::semantic_catalogue::stage_rows(root,id,"police","runtime-police-preview-1",&["npc"],vec![
        ("npc/police.tsv","#faction_id\twarning_key\ttype_ids",police),("npc/concord.tsv","#role\ttype_id",concord)
    ],pins.into_iter())
}
struct ExploreType{name:String,hackable:bool,archaeology:bool,rig:bool}
fn can_kind(t:&ExploreType)->Option<usize>{
    if !t.hackable{None}else if !t.archaeology{Some(0)}else if t.name.contains("Sleeper")||t.name.contains("Talocan"){Some(2)}else{Some(1)}
}
fn exploration_types(rows:Vec<Vec<String>>)->Result<BTreeMap<u32,ExploreType>,String>{
    let mut out=BTreeMap::new();for r in rows{if r.first().map(String::as_str)!=Some("type"){continue;}econ_cols(&r,14)?;
        let attrs=econ_parts(&r[12])?.into_iter().collect::<BTreeMap<_,_>>();
        out.insert(econ_id(&r[1])?,ExploreType{name:r[13].clone(),hackable:attrs.get(&1927).copied().unwrap_or(0.0)>=0.5,
            archaeology:attrs.get(&182).copied().unwrap_or(0.0) as i64==13278,rig:attrs.contains_key(&1547)});
    }Ok(out)
}
const EXPLORE_KINDS:[&str;3]=["data","relic","ancient"];
type LootRow=(usize,&'static str,u32,u32,u32,u32,bool,f64);
fn explore_rows(market:&BTreeMap<u32,Market>,prices:&Prices,types:&BTreeMap<u32,ExploreType>,products:&BTreeMap<u32,u32>)->Vec<String>{
    let mut rows=Vec::<LootRow>::new();
    let value=|t:u32|prices.get(&t).copied().unwrap_or_else(||market.get(&t).map(|m|m.base).unwrap_or(0.0));
    let name=|t:u32|types.get(&t).map(|t|t.name.as_str()).unwrap_or("");
    let mut salvage=Vec::new();
    let mut push=|k,cls,t,w,lo,hi,copy|rows.push((k,cls,t,w,lo,hi,copy,value(t)));
    for(&t,m)in market{if !m.published{continue;}
        match m.group{
            333=>{if !["Takmahl","Sleeper","Talocan","Yan Jung","Jove","Civilian","Subsystems","Triglavian","Upwell"].iter().any(|s|name(t).contains(s)){push(0,"datacore",t,40,1,3,false);}
                if name(t).contains("Subsystems Engineering"){push(2,"t3_datacore",t,20,1,3,false);}},
            1304=>push(0,"decryptor",t,15,1,1,false),716=>push(0,"data_interface",t,10,1,1,false),
            754=>{push(1,"salvage",t,60,1,5,false);salvage.push(t);},
            966=>push(2,"ancient_salvage",t,70,1,6,false),_=>{}
        }
        if m.cat==Some(16)&&value(t)>0.0&&value(t)<=1_000_000.0{push(0,"filler",t,15,1,1,false);}
        if m.cat==Some(34){push(2,"t3_relic",t,30,1,1,false);}
    }
    salvage.sort_by(|a,b|value(*a).total_cmp(&value(*b)).then(a.cmp(b)));
    for &t in &salvage[..salvage.len()/3]{push(1,"relic_component",t,15,2,8,false);}
    for(&bp,&product)in products{
        if let(Some(b),Some(p))=(market.get(&bp),market.get(&product)){
            if !b.published||!p.published||!p.meta.is_none_or(|m|m==1)||!p.tech.is_none_or(|m|m==1)||!matches!(p.cat,Some(7|8)){continue;}
            if p.cat==Some(7)&&types.get(&product).is_some_and(|t|t.rig){push(1,"rig_bpc",bp,25,1,10,true);}else{push(0,"bpc",bp,20,1,10,true);}
        }
    }
    rows.sort_by_key(|r|(r.0,r.1,r.2));
    let mut out=rows.into_iter().map(|(k,c,t,w,lo,hi,copy,v)|format!("{}\t{c}\t{t}\t{w}\t{lo}\t{hi}\t{}\t{v}",EXPLORE_KINDS[k],u8::from(copy))).collect::<Vec<_>>();
    let mut cans=types.iter().filter_map(|(&t,r)|can_kind(r).map(|k|(k,t))).collect::<Vec<_>>();cans.sort_unstable();
    out.extend(cans.into_iter().map(|(k,t)|format!("{}\tcan\t{t}\t0\t0\t0\t0\t0",EXPLORE_KINDS[k])));out
}
fn site_loot_rows(dungeons:&BTreeMap<u32,(Option<u32>,u32)>,cans:&BTreeMap<u32,BTreeSet<u32>>,types:&BTreeMap<u32,ExploreType>,factions:&BTreeMap<u32,String>)->Vec<String>{
    let mut ids=BTreeMap::new();for(&t,r)in types{ids.entry(r.name.as_str()).or_insert(t);}
    let name=|t:u32|types.get(&t).map(|r|r.name.as_str()).unwrap_or("");
    let mut rows=BTreeSet::<(u32,u32,u32,u32,u32,u32,&str)>::new();
    let mut caches=BTreeMap::new();
    let empty=BTreeSet::new();
    for(&d,&(f,diff))in dungeons{
        let cs=cans.get(&d).unwrap_or(&empty);
        let named=cs.iter().map(|&t|(name(t),t)).collect::<Vec<_>>();
        let has=|s:&str|named.iter().any(|(n,_)|*n==s);
        let find=|s:&str|named.iter().find(|(n,_)|*n==s).map(|(_,t)|*t);
        let pirate=f.and_then(|f|factions.get(&f)).map(String::as_str);
        let variant=match pirate{
            Some("Guristas Pirates")=>Some("AG-Composite Molecular Condenser"),
            Some("Angel Cartel")=>Some("AV-Composite Molecular Condenser"),
            Some("Blood Raider Covenant"|"Sansha's Nation")=>Some("LM-Composite Molecular Condenser"),
            Some("Serpentis")=>Some("CV-Composite Molecular Condenser"),_=>None};
        let mut add=|can,item,ppm,bands|{if let Some(&t)=ids.get(item){rows.insert((d,can,t,ppm,1,1,bands));}};
        if let Some(vault)=find("AEGIS Security Vault"){
            add(vault,"Electro-Neural Signaller",1_000_000,"");add(vault,"Enhanced Electro-Neural Signaller",100_000,"");continue;
        }
        if let Some(v)=variant{
            if ["Secure Depot","Secure Lab","Secure Databank","Secure Mainframe","Secure Vault"].iter().any(|s|has(s)){
                let frame=find("Secure Mainframe");
                for item in ["Counter-Subversion Sensor Array","Meta-Molecular Combiner","Nanoscale Filter Plate","Nano Regulation Gate"]{
                    add(frame.unwrap_or(0),item,if frame.is_some(){50_000}else{5_000},"");
                }
                add(0,v,30_000,"");continue;
            }
        }
        let depots=cs.iter().copied().filter(|&t|name(t).ends_with("Storage Depot")).collect::<Vec<_>>();
        if !depots.is_empty(){caches.insert(d,(diff,depots));continue;}
        if let Some(v)=variant{if cs.iter().any(|t|types.get(t).and_then(can_kind)==Some(0)){add(0,v,5_000,"hl");}}
    }
    let top=caches.values().map(|(d,_)|*d).max().unwrap_or(0);let low=caches.values().map(|(d,_)|*d).min().unwrap_or(0);
    if let Some(&item)=ids.get("Isotropic Deposition Guide"){
        for(d,(diff,depots))in caches{for t in depots{let ppm=if top>low&&diff==top&&name(t)=="Pristine Storage Depot"{1_000_000}else{30_000};rows.insert((d,t,item,ppm,1,1,""));}}
    }
    rows.into_iter().map(|(d,c,t,p,l,h,b)|format!("{d}\t{c}\t{t}\t{p}\t{l}\t{h}\t{b}")).collect()
}
fn exploration_stage(root:&Path,id:&str)->Result<(),String>{
    let mut pins=BTreeMap::new();
    let market=econ_market(stage_input(root,id,"catalogue","types/market.tsv",&mut pins)?)?;
    let prices=derived_prices(root,id,&mut pins)?;
    let types=exploration_types(stage_input(root,id,"types","types/typedata.tsv",&mut pins)?)?;
    let mut products=BTreeMap::new();
    for r in stage_input(root,id,"industry","industry/blueprints.tsv",&mut pins)?{econ_cols(&r,8)?;if r[1]=="1"&&r[2]=="product"{products.entry(econ_id(&r[0])?).or_insert(econ_id(&r[3])?);}}
    let mut dungeons=BTreeMap::new();
    for r in stage_input(root,id,"dungeon-geometry","dungeons/dungeons.tsv",&mut pins)?{econ_cols(&r,9)?;dungeons.insert(econ_id(&r[0])?,(econ_opt(&r[2])?,econ_opt(&r[3])?.unwrap_or(0)));}
    let mut cans=BTreeMap::<u32,BTreeSet<u32>>::new();
    for r in stage_input(root,id,"dungeon-geometry","dungeons/objects.tsv",&mut pins)?{
        if r.len()<4{return Err("Invalid dungeon object dependency".into());}
        let t=econ_id(&r[3])?;if types.get(&t).is_some_and(|t|t.hackable){cans.entry(econ_id(&r[0])?).or_default().insert(t);}
    }
    let mut factions=BTreeMap::new();for r in stage_input(root,id,"npc-stations","npc/factions.tsv",&mut pins)?{econ_cols(&r,20)?;factions.insert(econ_id(&r[0])?,r[18].clone());}
    let loot=explore_rows(&market,&prices,&types,&products);let site=site_loot_rows(&dungeons,&cans,&types,&factions);
    super::semantic_catalogue::stage_rows(root,id,"explore","runtime-explore-preview-1",&["explore"],vec![
        ("explore/loot.tsv","#kind\tclass\ttype_id\tweight\tqty_min\tqty_max\tcopy\tvalue",loot),
        ("explore/site-loot.tsv","#dungeon_id\tcan_type_id\ttype_id\tchance_ppm\tqty_min\tqty_max\tbands",site)
    ],pins.into_iter())
}
fn daily_rows(rows:Vec<Vec<String>>,labels:&BTreeMap<String,u32>)->Result<Vec<String>,String>{
    let mut out=Vec::new();let mut seen=BTreeSet::new();let mut bonus=0;
    for r in rows{econ_cols(&r,11)?;
        if r[0].is_empty()||!seen.insert(r[0].clone()){return Err("Duplicate/empty daily goal key".into());}
        if !matches!(r[1].as_str(),"daily"|"bonus")||!matches!(r[2].as_str(),"kill_npc"|"mine_ore"|"space_jump"|"salvage_wreck"|"earn_lp"|"complete_daily")||
            !matches!(r[4].as_str(),"none"|"explorer"|"industrialist"|"enforcer"|"sof"){return Err("Unknown daily goal category, method or career".into());}
        let is_bonus=r[1]=="bonus";if is_bonus!=(r[2]=="complete_daily"){return Err("Daily goal bonus/method mismatch".into());}
        if is_bonus{bonus+=1;}let target=econ_id(&r[3])?;if !is_bonus&&target==0{return Err("Daily goal target is zero".into());}
        let weight=econ_id(&r[8])?;let isk=r[9].parse::<u64>().map_err(|_|"Invalid daily goal ISK")?;
        let id=|i:usize|labels.get(&r[i]).copied().ok_or_else(||format!("Daily goal {} label column {i} unresolved",r[0]));
        out.push(format!("{}\t{}\t{}\t{target}\t{}\t{}\t{}\t{}\t{weight}\t{isk}",r[0],r[1],r[2],r[4],id(5)?,id(6)?,id(7)?));
    }
    if bonus>1{return Err("More than one daily completion bonus".into());}Ok(out)
}
fn daily_stage(root:&Path,client:&Path,id:&str)->Result<(),String>{
    let(rows,hash)=econ_authored(root,9)?;let(labels,md5)=super::semantic_localization::label_index(client)?;
    let rows=daily_rows(rows,&labels)?;
    super::semantic_catalogue::stage_rows(root,id,"dailygoals","runtime-dailygoals-preview-1",&["dailygoals"],vec![
        ("dailygoals/goals.tsv","#key\tcategory\tmethod\ttarget\tcareer\tname_id\tdesc_id\thelp_id\tweight\tisk",rows)
    ],[(econ_source(9),hash),(super::semantic_localization::MAIN_RESOURCE.into(),md5)].into_iter())
}
fn hull_class(g:u32)->Option<&'static str>{Some(match g{
    25|324|831|830|834|893|1527|1283|31|237=>"frigate",420|1534|1305=>"destroyer",
    26|358|832|833|541|894|963|906|1202|380|543|463|28|1972=>"cruiser",
    419|1201|540|941|4902=>"battlecruiser",27|900|898=>"battleship",
    485|659|30|547|513|902|1538|883|4594|5120=>"capital",_=>return None
})}
fn fnv31(s:&str)->u32{let mut h=0x811c9dc5u32;for b in s.bytes(){h=(h^u32::from(b)).wrapping_mul(0x01000193);}(h&0x7fffffff).max(1)}
fn store_clean(s:&str)->String{s.split_whitespace().collect::<Vec<_>>().join(" ")}
struct StoreOffer{key:String,category:String,qty:u32,price:u32,base:u32,single:u32}
fn store_stage(root:&Path,client:&Path,id:&str)->Result<(),String>{
    let mut pins=BTreeMap::new();
    let market=econ_market(stage_input(root,id,"catalogue","types/market.tsv",&mut pins)?)?;
    let mut licences=BTreeMap::new();
    for r in stage_input(root,id,"extensions","skins/licenses.tsv",&mut pins)?{
        econ_cols(&r,7)?;licences.insert(econ_id(&r[0])?,(econ_id(&r[2])?,r[3].parse::<i32>().map_err(|_|"Invalid SKIN duration")?,r[4]=="1"));
    }
    let mut skins=BTreeMap::new();
    for r in stage_input(root,id,"extensions","skins/skins.tsv",&mut pins)?{econ_cols(&r,4)?;
        skins.insert(econ_id(&r[0])?,(r[1]=="1",r[2]=="1",list_ids(&r[3])?));
    }
    let(offers,hash)=econ_authored(root,10)?;pins.insert(econ_source(10),hash);
    let(cats,hash)=econ_authored(root,11)?;pins.insert(econ_source(11),hash);
    let categories=cats.into_iter().map(|r|r[0].clone()).collect::<BTreeSet<_>>();
    // Select exactly the products the legacy selector selects, then resolve
    // names/descriptions in one pass over the pinned type/localization tables.
    let mut products=Vec::<(StoreOffer,u32,String)>::new();let mut used=BTreeSet::from([44992u32]);
    for r in offers{econ_cols(&r,8)?;
        let o=StoreOffer{key:r[0].clone(),category:r[1].clone(),qty:econ_id(&r[3])?,price:econ_id(&r[4])?,base:econ_id(&r[5])?,single:econ_id(&r[6])?};
        if o.price<1||!categories.contains(&o.category){return Err("Invalid NES offer price/category".into());}
        let(kind,selector)=r[2].split_once(':').ok_or("Invalid NES selector")?;
        match(kind,selector){
            ("const","skill_extractor")=>{if !market.contains_key(&40519){return Err("Skill extractor type missing".into());}used.insert(40519);products.push((o,40519,String::new()));},
            ("service","bonus_remap")=>products.push((o,0,"bonus_remap".into())),
            ("skin",opts)=>{
                let mut class=None;let mut permanent=false;let mut cap=None;
                for opt in opts.split(':'){
                    if opt=="permanent"{permanent=true;}else if let Some(c)=opt.strip_prefix("hullclass="){class=Some(c);}
                    else if let Some(n)=opt.strip_prefix("cap="){cap=Some(econ_id(n)? as usize);}else{return Err("Unknown NES SKIN selector option".into());}
                }
                let class=class.ok_or("Missing SKIN hullclass")?;
                if !["frigate","destroyer","cruiser","battlecruiser","battleship","capital"].contains(&class){return Err("Invalid NES hull class".into());}
                let mut best=BTreeMap::new();
                for(&lid,&(sid,duration,single))in &licences{if !permanent||(duration==-1&&!single){best.entry(sid).or_insert(lid);}}
                let mut count=0;
                for(sid,lid)in best{
                    let Some((visible,structure,hulls))=skins.get(&sid)else{continue;};
                    if !*visible||*structure||hulls.is_empty()||!hulls.iter().all(|h|market.get(h).and_then(|m|hull_class(m.group))==Some(class)){continue;}
                    if market.get(&lid).and_then(|m|m.cat)!=Some(91){return Err("NES licence not a SKIN type".into());}
                    if cap.is_some_and(|n|n!=0&&count>=n){break;}
                    used.insert(lid);count+=1;
                    products.push((StoreOffer{key:format!("{}:{sid}",o.key),category:o.category.clone(),qty:o.qty,price:o.price,base:o.base,single:o.single},lid,"skin".into()));
                }
            }
            _=>return Err("Unknown NES selector".into())
        }
    }
    let(facts,sources)=super::semantic_dogma::store_type_facts(client,&used)?;
    for(k,v)in sources{let key=source_name(&k)?;if let Some(old)=pins.insert(key,v.clone()){if old!=v{return Err("NES source changed".into());}}}
    let mut out=Vec::new();let mut ids=BTreeSet::new();
    for(o,t,service)in products{
        let oid=fnv31(&o.key);if !ids.insert(oid){return Err("NES offer ID collision".into());}
        let (name,desc,service)=if service=="bonus_remap"{("Bonus Neural Remap".to_owned(),"One extra neural remap, applied to the pilot at purchase.".to_owned(),service)}
        else{let(name,desc,_)=facts.get(&t).ok_or("Missing NES product facts")?;(name.clone(),if service=="skin"{"A permanent SKIN licence for this hull class.".into()}else{desc.clone()},String::new())};
        out.push(format!("{}\t{oid}\t{}\t{}\t{}\t{}\t{}\t{}\t{t}\t{}\t{service}",o.key,o.category,store_clean(&name),store_clean(&desc),o.price,o.base,o.single,o.qty));
    }
    let mut types=Vec::new();
    for t in used{
        let(name,_,volume)=facts.get(&t).ok_or("Missing NES delivered type")?;
        let m=market.get(&t).ok_or("Missing NES market type")?;
        types.push(format!("{t}\t{}\t{}\t0\t{volume}\t{}",m.group,m.cat.unwrap_or(0),store_clean(name)));
    }
    super::semantic_catalogue::stage_rows(root,id,"store","runtime-store-preview-1",&["store"],vec![
        ("store/catalogue.tsv","#key\toffer_id\tcategory\tname\tdescription\tprice_plx\tbase_plx\tsingle\ttype_id\tqty\tservice",out),
        ("store/types.tsv","#type_id\tgroup_id\tcategory_id\tsingleton\tvolume\tname",types)
    ],pins.into_iter())
}
// Conquest's authored season is checked even though the six derived
// files do not embed its tuning values. No authored gameplay defaults added.
const CQ_FACTIONS:[(&str,u32);4]=[("caldari",500001),("minmatar",500002),("amarr",500003),("gallente",500004)];
const CQ_KINDS:[&str;4]=["pve","pvp","industry","hacking"];
fn cq_faction(s:&str)->Option<u32>{CQ_FACTIONS.iter().find(|(n,_)|*n==s).map(|(_,f)|*f)}
fn cq_words(s:&str)->Option<u32>{
    let ids=s.to_ascii_lowercase().split(|c:char|!c.is_ascii_lowercase()).filter_map(|w|match w{
        "amarr"|"imperial"=>Some(500003),"caldari"|"state"=>Some(500001),"gallente"|"federation"=>Some(500004),
        "minmatar"|"republic"=>Some(500002),_=>None}).collect::<BTreeSet<_>>();
    if ids.len()==1{ids.first().copied()}else{None}
}
fn cq_filter(s:&str)->Option<u32>{let name=s.strip_prefix("FW_")?.strip_suffix("_ENLISTED")?;if !name.bytes().all(|b|b.is_ascii_uppercase()){return None;}cq_faction(&name.to_ascii_lowercase())}
fn cq_season(rows:Vec<Vec<String>>)->Result<(),String>{
    let mut seen=BTreeSet::new();
    for r in rows{
        econ_cols(&r,5)?;let key=r[0].as_str();let fid=econ_id(&r[1])?;let kind=r[2].as_str();let v=r[3].as_str();
        if r[4].trim().is_empty()||!seen.insert((r[0].clone(),fid,r[2].clone())){return Err("Empty reason or duplicate conquest season row".into());}
        if matches!(key,"war_hq_system"|"war_hq_station"){if !CQ_FACTIONS.iter().any(|(_,f)|*f==fid){return Err("Invalid conquest faction".into());}}else if fid!=0{return Err("Conquest global tuning has faction".into());}
        if key=="target_multiplier"{if !CQ_KINDS.contains(&kind){return Err("Unknown conquest objective kind".into());}}else if kind!="-"{return Err("Unexpected conquest tuning kind".into());}
        let good=match key{
            "season_mode"=>v=="rolling","siege_selection"=>matches!(v,"most_wp"|"losing_side_frontline"),
            "ptc_scope"=>matches!(v,"ptc_only"|"ptc_and_conquest"),"client_patch"=>matches!(v,"none"|"show_conquest_pages"),
            "trader_access"=>matches!(v,"militia"|"anyone"),"engine_shooters"=>matches!(v,"anyone"|"enemy_militia"),
            "tokens_count_as_earned"|"wp_kill"|"wp_objective"|"wp_flip"=>v.parse::<u64>().is_ok(),
            "season_days"|"ptc_days"|"siege_start_day"|"siege_hours"|"target_multiplier"|"per_pilot_cap_pct"|"commit_limit"|
            "trader_multiplier_cap"|"wp_step"|"wp_complex_vp_divisor"|"war_hq_system"|"war_hq_station"=>v.parse::<u64>().is_ok_and(|n|n>0),
            _=>false
        };if !good{return Err(format!("Invalid conquest season value: {key}"));}
    }
    for k in ["season_mode","season_days","ptc_days","siege_start_day","siege_hours","siege_selection","ptc_scope","client_patch","trader_access","engine_shooters","tokens_count_as_earned","per_pilot_cap_pct","commit_limit","trader_multiplier_cap","wp_step"]{
        if !seen.contains(&(k.into(),0,"-".into())){return Err(format!("Missing conquest season key: {k}"));}
    }
    for (_,f) in CQ_FACTIONS{for k in ["war_hq_system","war_hq_station"]{if !seen.contains(&(k.into(),f,"-".into())){return Err("Missing conquest war HQ".into());}}}
    for k in CQ_KINDS{if !seen.contains(&("target_multiplier".into(),0,k.into())){return Err("Missing conquest objective multiplier".into());}}
    Ok(())
}
fn cq_text_rows(labels:&BTreeMap<String,u32>)->Vec<String>{
    let mut rows=Vec::new();let mut missing=0usize;
    for (name,fid)in CQ_FACTIONS{
        let word=format!("{}{}",name[..1].to_ascii_uppercase(),&name[1..]);
        let mut emit=|path:String,keys:&[&str]|{if let Some(mid)=labels.get(&path){for key in keys{rows.push(format!("{fid}\t{key}\t{mid}"));}}else{missing+=1;}};
        for (label,keys) in [
            ("Title",&["title"][..]),("CampaignSubtitle",&["subtitle"][..]),("Description",&["goal_description","briefing_goal_description_message_id"][..]),
            ("CompletionSuccessDescription",&["success_description"][..]),("CompletionFailureDescription",&["failure_description"][..]),
            ("CampaignBriefingVictory",&["briefing_success_description_message_id"][..]),("CampaignBriefingDefeat",&["briefing_failure_description_message_id"][..]),
            ("CampaignFinalWords",&["briefing_final_words_message_id"][..]),("MapScreenSubheader",&["map_subheader_message_id"][..]),
            ("MapScreenSection1Title",&["map_section_1_title_message_id"][..]),("MapScreenSection1Paragraph",&["map_section_1_paragraph_message_id"][..]),
            ("info_label_message_id",&["info_label_message_id"][..]),("info_label_hint_message_id",&["info_label_hint_message_id"][..])
        ]{emit(format!("Campaigns/2026_ptc/CampaignData/{word}/{label}"),keys);}
        for k in CQ_KINDS{
            emit(format!("Campaigns/2026_ptc/ObjectiveData/Titles/{word}/ptc_{name}_{k}"),&[&format!("objective_{k}_title")]);
            emit(format!("Campaigns/2026_ptc/ObjectiveData/Descriptions/{word}/ptc_{name}_{k}_description"),&[&format!("objective_{k}_description")]);
        }
    }
    if missing>0{println!("Conquest localization labels absent: {missing} (reference omits unresolved labels).");}rows
}
fn cq_textures(client:&Path)->Result<(Vec<String>,Vec<(String,String)>),String>{
    use std::io::{BufReader,BufRead};
    let mut reader=BufReader::new(File::open(rel_path(client,"resfileindex.txt")?).map_err(|e|e.to_string())?);
    let mut line=String::new();let mut matches=BTreeMap::new();
    for i in 0..=5_000_000{
        line.clear();let n=(&mut reader).take(65537).read_line(&mut line).map_err(|e|e.to_string())?;
        if n==0{break;}if n>65536||i==5_000_000{return Err("Resource index limit".into());}
        let c=line.trim().split(',').collect::<Vec<_>>();let Some(path)=c.first()else{continue;};let low=path.to_ascii_lowercase();
        if !["res:/ui/texture/classes/campaigns/2026_q4/","res:/ui/texture/classes/campaigns/2026_q2/"].iter().any(|p|low.starts_with(*p)){continue;}
        if c.len()!=5||!hex(&c[2].to_ascii_lowercase(),32)||matches.insert((*path).to_owned(),c[2].to_ascii_lowercase()).is_some(){return Err("Invalid conquest texture pin".into());}
    }
    let mut rows=Vec::new();let mut pins=Vec::new();
    for(path,hash)in matches{
        let low=path.to_ascii_lowercase();
        let (season,rest)=if let Some(r)=low.strip_prefix("res:/ui/texture/classes/campaigns/2026_q4/"){("2026_q4",r)}else{("2026_q2",low.strip_prefix("res:/ui/texture/classes/campaigns/2026_q2/").ok_or("Invalid conquest texture path")?)};
        let(folder,name)=rest.rsplit_once('/').unwrap_or(("",rest));
        let stem=name.rsplit_once('.').map(|(s,_)|s).unwrap_or(name);
        let mut tokens=stem.split('_').collect::<Vec<_>>();
        let hits=tokens.iter().enumerate().filter_map(|(i,t)|cq_faction(t).map(|f|(i,f))).collect::<Vec<_>>();
        let faction=if hits.len()==1{tokens.remove(hits[0].0);hits[0].1}else{0};
        let name=tokens.join("_");let key=[season,folder,&name].into_iter().filter(|s|!s.is_empty()).collect::<Vec<_>>().join("/");
        rows.push((key,faction,path.clone()));pins.push((path,hash));
    }
    rows.sort_by(|a,b|a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    Ok((rows.into_iter().map(|(k,f,p)|format!("{f}\t{k}\t{p}")).collect(),pins))
}
fn cq_emitters(id:u32,group:u32,name:&str,comp:&super::semantic_dogma::ConquestComponent,rows:&mut Vec<String>){
    let general=(5186..5190).contains(&group);if group!=227&&!general{return;}
    let Some(e)=comp.emitter.as_ref()else{
        if comp.global.is_none(){return;}
        // PTC is a system-wide effect without an emitter.
        let words=name.split_whitespace().collect::<Vec<_>>();
        if words.len()>=7&&words[0]=="PTC"&&words[1]=="-"&&words[4..7]==["System","Wide","Effect"]{
            if let(Some(f),Some(career),Some((list,values)))=(cq_faction(&words[2].to_ascii_lowercase()),match words[3].to_ascii_lowercase().as_str(){"explorer"=>Some(1),"industrialist"=>Some(2),"enforcer"=>Some(3),"soldier"=>Some(4),_=>None},comp.global.as_ref()){
                for(cid,v)in values{rows.push(format!("{id}\tptc\t{f}\t{career}\ttypelist={list}\t0\t0\t{cid}\t{v}"));}}
        }return;
    };
    let words=name.split_whitespace().collect::<Vec<_>>();
    if words.len()>=8&&words[0]=="SFW"&&words[2..7]==["Conquest","Track","System","Dbuff","Emitter"]{
        if e.values.is_empty()&&comp.global.is_none(){return;}
        if let(Some(f),Ok(step))=(cq_faction(&words[1].to_ascii_lowercase()),words[7].parse::<u32>()){
            if cq_filter(&e.filter)!=Some(f){return;}
            for(cid,v)in &e.values{rows.push(format!("{id}\tsfw\t{f}\t{step}\t{}\t{}\t{}\t{cid}\t{v}",e.filter,e.interval,e.duration));}
            if let Some((list,values))=&comp.global{for(cid,v)in values{rows.push(format!("{id}\tengine_hp\t{f}\t{step}\ttypelist={list}\t0\t0\t{cid}\t{v}"));}}return;
        }
    }
    if words.len()>=7&&words[0]=="PTC"&&words[1]=="-"&&words[4..7]==["System","Wide","Effect"]{
        if let(Some(f),Some(career),Some((list,values)))=(cq_faction(&words[2].to_ascii_lowercase()),match words[3].to_ascii_lowercase().as_str(){"explorer"=>Some(1),"industrialist"=>Some(2),"enforcer"=>Some(3),"soldier"=>Some(4),_=>None},comp.global.as_ref()){
            for(cid,v)in values{rows.push(format!("{id}\tptc\t{f}\t{career}\ttypelist={list}\t0\t0\t{cid}\t{v}"));}return;
        }
    }
    if general{if let Some(f)=cq_filter(&e.filter){for(cid,v)in &e.values{rows.push(format!("{id}\tgeneral\t{f}\t0\t{}\t{}\t{}\t{cid}\t{v}",e.filter,e.interval,e.duration));}}}
}
fn conquest_stage(root:&Path,client:&Path,id:&str)->Result<(),String>{
    let(mut comp,recipes,types,groups,source)=super::semantic_dogma::conquest_inputs(client)?;
    let mut pins=BTreeMap::new();for(k,v)in source{pins.insert(source_name(&k)?,v);}
    let(season,hash)=econ_authored(root,12)?;cq_season(season)?;pins.insert(econ_source(12),hash);
    let(labels,hash)=super::semantic_localization::label_index(client)?;pins.insert(super::semantic_localization::MAIN_RESOURCE.into(),hash);
    let texts=cq_text_rows(&labels);
    let(textures,texture_pins)=cq_textures(client)?;for(k,v)in texture_pins{pins.insert(k,v);}
    let mut dfac=BTreeMap::new();for r in stage_input(root,id,"dungeon-geometry","dungeons/dungeons.tsv",&mut pins)?{econ_cols(&r,9)?;dfac.insert(econ_id(&r[0])?,econ_opt(&r[2])?.unwrap_or(0));}
    let mut placed=BTreeMap::<u32,Vec<(u32,f64,f64,f64)>>::new();
    for r in stage_input(root,id,"dungeon-geometry","dungeons/objects.tsv",&mut pins)?{
        if r.len()<7{return Err("Invalid conquest dungeon object".into());}let t=econ_id(&r[3])?;
        if types.get(&t).is_some_and(|(g,_)|*g==5254)&&comp.get(&t).is_some_and(|c|c.trader.is_some())&&!r[4..7].iter().any(|v|v.is_empty()){
            placed.entry(t).or_default().push((econ_id(&r[0])?,econ_real(&r[4])?,econ_real(&r[5])?,econ_real(&r[6])?));}
    }
    let mut emitters=Vec::new();let mut traders=Vec::new();let mut recipe_rows=Vec::new();let mut npcs=Vec::new();
    for(&tid,(group,name))in &types{
        if (5186..5199).contains(group)||(5265..5269).contains(group){
            let gname=groups.get(group).map(String::as_str).unwrap_or("");let lower=gname.to_lowercase();
            if let Some((_,role))=[("general","general"),("dreadnought","besieger"),("titan","titan"),("shuttle","shuttle"),("conquest engine","engine")].into_iter().find(|(suffix,_)|lower.ends_with(suffix)){
                let faction=cq_words(gname).or_else(||cq_words(name)).unwrap_or(0);npcs.push(format!("{tid}\t{group}\t{role}\t{faction}"));
            }
        }
    }
    for(tid,c)in std::mem::take(&mut comp){
        let(group,name)=types.get(&tid).map(|(g,n)|(*g,n.as_str())).unwrap_or((0,""));
        cq_emitters(tid,group,name,&c,&mut emitters);
        if let Some((range,rids))=c.trader{
            if group==5254{if let Some(ps)=placed.get_mut(&tid){
                ps.sort_by(|a,b|a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2)).then(a.3.total_cmp(&b.3)));
                let factions=ps.iter().filter_map(|(d,_,_,_)|dfac.get(d).copied().filter(|f|*f!=0)).collect::<BTreeSet<_>>();
                let faction=factions.first().copied().unwrap_or(0);let mut seen=BTreeSet::new();
                for &(d,x,y,z)in ps.iter(){if seen.insert(d){traders.push(format!("{tid}\t{faction}\t{d}\t{range}\t{x}\t{y}\t{z}"));}}
            }}
            let mut seen=BTreeSet::new();
            for rid in rids{if !seen.insert(rid){continue;}let Some(r)=recipes.get(&rid)else{println!("Conquest trader recipe missing: {rid}");continue;};
                for(side,items)in [("in",&r.inputs),("out",&r.outputs)]{for(t,q)in items{recipe_rows.push(format!("{rid}\t{tid}\t{}\t{side}\t{t}\t{q}\t{}",r.group,r.isk));}}
            }
        }
    }
    super::semantic_catalogue::stage_rows(root,id,"conquest","runtime-conquest-preview-1",&["conquest"],vec![
        ("conquest/emitters.tsv","#type_id\tkind\tfaction_id\tstep\tfilter\tinterval\tduration\tcollection_id\tvalue",emitters),
        ("conquest/traders.tsv","#type_id\tfaction_id\tdungeon_id\tinteraction_range\tx\ty\tz",traders),
        ("conquest/recipes.tsv","#recipe_id\ttrader_type_id\tgroup\tside\ttype_id\tqty\tinput_isk",recipe_rows),
        ("conquest/texts.tsv","#faction_id\tkey\tmessage_id",texts),
        ("conquest/textures.tsv","#faction_id\tkey\tres_path",textures),
        ("conquest/npcs.tsv","#type_id\tgroup_id\trole\tfaction_id",npcs)
    ],pins.into_iter())
}
fn hex(s:&str,n:usize)->bool{s.len()==n&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn source_name(s:&str)->Result<String,String>{
    if s==super::semantic_sqlite::MAP_SOURCE||s==super::semantic_dogma::REGION_SOURCE||s==LOCAL_GEODE_SOURCE||[super::semantic_pyc::APP,super::semantic_pyc::GROUPS].contains(&s)||(0..ECON_INPUTS.len()).any(|i|s==econ_source(i)){return Ok(s.to_owned());}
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
    for i in 0..ECON_INPUTS.len(){let key=econ_source(i);if let Some(expected)=sources.get(&key){let(_,actual)=econ_authored(root,i)?;if !actual.eq_ignore_ascii_case(expected){return Err("Authored economy input changed since staging".into());}matched.insert(key);}}
    if let Some(expected)=sources.get(LOCAL_GEODE_SOURCE){let(_,actual)=local_geode_picks(root)?;if &actual!=expected{return Err("Local geode picks changed during staging".into());}matched.insert(LOCAL_GEODE_SOURCE.into());}
    for source in [super::semantic_pyc::APP,super::semantic_pyc::GROUPS]{if let Some(expected)=sources.get(source){
        super::semantic_pyc::verify(root,client,source,expected)?;matched.insert(source.to_owned());
    }}
    if matched.len()!=sources.len(){return Err("Source missing from selected client index".into());}
    fs::create_dir(&pending).map_err(|e|e.to_string())?;
    for dir in ["universe","belts","types","planets","wallet","deploy","moon","skins","fighters","dbuffs","industry","agents","dungeons","npc","stations","cosmetics","econ","salvage","mutators","wormholes","pochven","proving","mining","explore","facwar","dailygoals","store","conquest"]{fs::create_dir(pending.join(dir)).map_err(|e|e.to_string())?;}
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
    println!("Native built-in and selected registered sections consolidated: {} verified files. out/native-builtins-{id}; all registered writers staged; independent parity, manifest generation and publication remain separate.",inventory.len());Ok(())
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
    economy_stage(root,id)?;
    semantic_classic::run_dungeon_resources(root,client,id)?;
    super::semantic_catalogue::run_dungeons(root,client,id)?;
    super::semantic_catalogue::run_npc_stations(root,client,id)?;
    lp_stage(root,client,id)?;
    salvage_stage(root,id)?;
    let(rows,pins)=super::semantic_dogma::mutator_rows(client)?;
    super::semantic_catalogue::stage_rows(root,id,"mutators","runtime-mutators-preview-1",&["mutators"],rows,pins.into_iter())?;
    wormhole_stage(root,client,id)?;
    let(rows,pins)=super::semantic_dogma::proving_rows(client)?;
    super::semantic_catalogue::stage_rows(root,id,"proving","runtime-proving-preview-1",&["proving"],rows,pins.into_iter())?;
    geode_stage(root,client,id)?;
    police_stage(root,id)?;
    exploration_stage(root,id)?;
    let(rows,pins)=super::semantic_dogma::fw_rows(client)?;
    super::semantic_catalogue::stage_rows(root,id,"facwar","runtime-facwar-preview-1",&["facwar"],rows,pins.into_iter())?;
    daily_stage(root,client,id)?;
    store_stage(root,client,id)?;
    conquest_stage(root,client,id)?;
    let(rows,pins)=super::semantic_pyc::rows(root,client)?;
    super::semantic_catalogue::stage_rows(root,id,"fw-max-lp","runtime-fw-max-lp-preview-1",&["facwar"],vec![("facwar/max_lp.tsv","#group_id	max_lp",rows)],pins.into_iter())?;
    consolidate(root,client,id)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn conquest_reference_rules(){
        assert_eq!(cq_words("Imperial Conquest Engine"),Some(500003));assert_eq!(cq_words("Caldari and Minmatar"),None);
        assert_eq!(cq_filter("FW_CALDARI_ENLISTED"),Some(500001));
        let labels=BTreeMap::from([("Campaigns/2026_ptc/CampaignData/Caldari/Description".into(),42)]);
        assert_eq!(cq_text_rows(&labels),vec!["500001\tgoal_description\t42","500001\tbriefing_goal_description_message_id\t42"]);
    }
    #[test]fn store_and_daily_reference_rules(){
        assert_ne!(fnv31("extractor"),0);assert_eq!(hull_class(25),Some("frigate"));assert_eq!(hull_class(999999),None);
        let labels=BTreeMap::from([("n".into(),1),("d".into(),2),("h".into(),3)]);
        let r=["test","daily","kill_npc","25","enforcer","n","d","h","1","100","test"].iter().map(|s|s.to_string()).collect::<Vec<_>>();
        assert_eq!(daily_rows(vec![r.clone()],&labels).unwrap(),vec!["test\tdaily\tkill_npc\t25\tenforcer\t1\t2\t3\t1\t100"]);
        assert!(daily_rows(vec![r.clone(),r],&labels).is_err());
    }
    #[test]fn police_and_exploration_reference_rules(){
        let mut t=vec![String::new();14];t[0]="type".into();t[1]="123".into();t[2]="182".into();t[13]="CONCORD SWAT Officer".into();
        let(p,c)=police_rows(&[t]).unwrap();assert_eq!(p,vec!["500006\tchatDefaultPoliceWarning\t123"]);assert_eq!(c,vec!["swat_frigate\t123"]);
        let mut types=BTreeMap::new();
        types.insert(1,ExploreType{name:"Sleeper Relic".into(),hackable:true,archaeology:true,rig:false});
        assert_eq!(can_kind(&types[&1]),Some(2));
        assert_eq!(explore_rows(&BTreeMap::new(),&Prices::new(),&types,&BTreeMap::new()),vec!["ancient\tcan\t1\t0\t0\t0\t0\t0"]);
    }
    #[test]fn wormhole_and_pochven_reference_rules(){
        assert_eq!(sleeper_class(984),Some(("Cruiser","awakened")));assert_eq!(trig_class(419),Some("BattleCruiser"));
        let row=|id:&str,arch:&str,mid:&str|vec![id.into(),arch.into(),"500021".into(),"3".into(),"".into(),"".into(),"".into(),mid.into()];
        let names=BTreeMap::from([(1,"Perimeter Reservoir".into()),(2,"Synthetic Combat".into())]);
        let combat=BTreeMap::from([("Synthetic Combat".into(),2)]);
        let rows=wormhole_site_rows(vec![row("1","30","1"),row("2","24","2")],&names,&combat).unwrap();
        assert!(rows[0].starts_with("1\t1\t6\tgas\t"));assert!(rows[1].starts_with("2\t2\t2\tcombat\t"));
        assert!(wormhole_site_rows(vec![],&names,&combat).is_err());
    }
    #[test]fn lp_and_salvage_reference_rules(){
        assert_eq!(lp_price(1_000_000.0,0.0).unwrap(),(600,400000));
        assert_eq!(lp_price(10_000.0,0.0).unwrap(),(100,0));assert_eq!(lp_stem("The Sansha’s Nation"),"sanshas");
        let corps=BTreeMap::from([(1000419,Corp::default())]);assert_eq!(classify_lp(&[1000419],&corps,&BTreeSet::new()),("heraldry",None));
        let market=BTreeMap::from([(1,Market{cat:Some(6),group:25,wreck:Some(10),race:Some(2),..Market::default()}),(2,Market{cat:Some(6),group:27,wreck:Some(10),race:Some(4),..Market::default()}),(3,Market{group:754,published:true,base:20.0,..Market::default()})]);
        let(wrecks,yields)=salvage_rows(&market,&Prices::new());assert_eq!(wrecks,vec!["10\t3\t0"]);assert_eq!(yields.len(),3);
        assert_eq!(yields[0],"1\t0\t3\t5\t1\t2\t20");
    }
    #[test]fn economy_reference_rules(){
        let market=BTreeMap::from([(1,Market{base:100.0,portion:1,..Market::default()}),(2,Market{portion:1,..Market::default()}),(3,Market{base:10.0,portion:2,..Market::default()}),(4,Market{parent:Some(4),meta:Some(2),portion:1,..Market::default()})]);
        let mut o=Oracle{market,recipes:BTreeMap::from([(2,vec![Recipe{activity:1,materials:vec![(1,4.0)],quantity:2.0}])]),materials:BTreeMap::from([(3,vec![(1,2.0)])]),pi:BTreeMap::new(),tax:Prices::new(),mult:BTreeMap::from([(2,2.0)]),overrides:Prices::new(),salvage:Prices::new(),markup:1.1,pi_markup:1.1,anchor:1.0,prices:Recursion::default(),build:Recursion::default()};
        let q=o.price(2,0).unwrap();assert!((q.value-220.0).abs()<1e-9);assert_eq!(q.source,"recipe");
        assert_eq!(o.build_min(2,0),Some(180.0));assert_eq!(o.price(3,0).unwrap().value,100.0);
        assert!(o.price(4,0).is_none());assert!(!o.prices.memo.contains_key(&4));
    }
    #[test]fn inventory_coverage_reports_missing_and_extra(){
        let required=BTreeSet::from(["types/a.tsv".to_owned(),"types/b.tsv".to_owned()]);
        let writers=BTreeSet::from(["types/a.tsv".to_owned(),"types/c.tsv".to_owned()]);
        assert_eq!(coverage(&required,&writers),(1,vec!["types/b.tsv".to_owned()],vec!["types/c.tsv".to_owned()]));
        assert_eq!(writer_inventory().len(),90);
    }
    #[test]fn source_normalization_and_inventory(){
        assert_eq!(source_name("groups").unwrap(),"res:/staticdata/groups.fsdbinary");
        assert!(source_name("../x").is_err());assert!(source_name("res:/a/../b").is_err());
        let files=SECTIONS.iter().flat_map(|(_,_,f)|f.iter()).copied().collect::<BTreeSet<_>>();
        assert_eq!(files.len(),90);
    }
}
