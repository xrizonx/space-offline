//! Pinned semantic dogma extraction preview. Layouts transcribed from
//! tools/dogma.py SCHEMAS. No client code, imports or native loader execution.
//! Preview files are local, not accepted as a runtime bundle.
use std::{collections::{BTreeMap,BTreeSet},fs::{self,File,OpenOptions},io::{BufRead,BufReader,BufWriter,Read,Write},path::{Path,PathBuf},ops::Range};
use super::{unlinked,fresh,bundle_verify::{rel_path,digest}};
const CAP:u64=128*1024*1024;
const MAX_ROWS:usize=500_000;
const MAX_ARRAY:usize=65_536;
const MAX_OUTPUT:u64=256*1024*1024;
const STEMS:[&str;8]=["groups","types","dogmaattributecategories","dogmaunits","dogmaattributes","dogmaeffects","typedogma","requiredskillsfortypes"];
fn slice(data:&[u8],at:usize,n:usize)->Result<&[u8],String>{
    data.get(at..at.checked_add(n).ok_or("Dogma offset overflow")?).ok_or("Truncated dogma field".into())
}
fn u32_at(d:&[u8],o:usize)->Result<u32,String>{Ok(u32::from_le_bytes(slice(d,o,4)?.try_into().unwrap()))}
fn u64_at(d:&[u8],o:usize)->Result<u64,String>{Ok(u64::from_le_bytes(slice(d,o,8)?.try_into().unwrap()))}
fn index(d:&[u8],o:usize)->Result<usize,String>{usize::try_from(u64_at(d,o)?).map_err(|_|"Dogma offset outside platform bounds".into())}
fn finite(v:f64)->Result<f64,String>{if v.is_finite(){Ok(v)}else{Err("Non-finite dogma value".into())}}
fn bool_at(d:&[u8],o:usize)->Result<bool,String>{match slice(d,o,1)?[0]{0=>Ok(false),1=>Ok(true),_=>Err("Invalid dogma boolean".into())}}
// Pointer addresses are resource-payload relative. The source reader does
// not require ownership by the referencing row's bucket. Validate the
// complete fixed/variable partition before following any pointer, then
// permit sharing across verified arenas without opening fixed records.
struct Arena<'a>{ranges:&'a[Range<usize>]}
impl Arena<'_>{
    fn containing(&self,p:usize)->Option<&Range<usize>>{
        let count_at=p.checked_sub(8)?;
        let i=self.ranges.partition_point(|r|r.start<=count_at).checked_sub(1)?;
        let r=&self.ranges[i];
        (count_at>=r.start&&p<=r.end).then_some(r)
    }
}
fn walk(stem:&str,raw:&[u8],stride:usize,repeat:Option<usize>,mut visit:impl FnMut(&[u8],u32,usize,Arena<'_>)->Result<(),String>)->Result<usize,String>{
    let result=(||->Result<usize,String>{
        if raw.len()<56||raw.len() as u64>CAP||stride<4{return Err("Invalid dogma container size".into());}
        if repeat.is_some_and(|off|off.checked_add(4).is_none_or(|end|end>stride)){return Err("Repeated ID outside record stride".into());}
        let d=&raw[32..];
        if index(raw,24)?!=d.len(){return Err("Dogma payload size mismatch".into());}
        let header=index(d,0)?;let rows=index(d,8)?;let buckets=index(d,16)?;
        if !(24..=4096).contains(&header)||rows==0||rows>MAX_ROWS||buckets==0||buckets>(1<<22){return Err("Unsupported dogma header/count".into());}
        let first=header.checked_add(buckets.checked_mul(8).ok_or("Dogma bucket table overflow")?).and_then(|n|n.checked_add(8)).ok_or("Dogma bucket table overflow")?;
        if first>d.len()||index(d,header)?!=first{return Err("Invalid dogma first bucket".into());}
        let mut total=0usize;let mut ranges=Vec::new();
        // First pass: validate all bucket counts, record strides and keys.
        for b in 0..buckets{
            let start=index(d,header+b*8)?;
            let end=if b+1==buckets{d.len()}else{index(d,header+(b+1)*8)?.checked_sub(8).ok_or("Invalid next bucket")?};
            if start<first||start>end||end>d.len(){return Err("Invalid dogma bucket order".into());}
            let n=index(d,start-8)?;
            if n>rows-total{return Err("Dogma bucket count exceeds total".into());}
            let fixed=start.checked_add(n.checked_mul(stride).ok_or("Dogma fixed record overflow")?).ok_or("Dogma fixed record overflow")?;
            if fixed>end{return Err("Dogma records exceed bucket".into());}
            if end-fixed>=8{ranges.push(fixed..end);}
            let mut previous=None;
            for i in 0..n{
                let row=start+i*stride;let id=u32_at(d,row)?;
                if id as usize%buckets!=b||previous.is_some_and(|p|p>=id){return Err("Dogma key invariant mismatch".into());}
                if let Some(off)=repeat{if u32_at(d,row+off)?!=id{return Err(format!("Dogma repeated ID mismatch: bucket={b} key={id} field_offset={off} actual={}",u32_at(d,row+off)?));}}
                previous=Some(id);
            }
            total+=n;
        }
        if total!=rows{return Err("Dogma row count mismatch".into());}
        // Second pass: no pointer is read until every partition is known.
        for b in 0..buckets{
            let start=index(d,header+b*8)?;let n=index(d,start-8)?;
            for i in 0..n{
                let row=start+i*stride;let id=u32_at(d,row)?;
                visit(d,id,row,Arena{ranges:&ranges}).map_err(|e|format!("bucket={b} key={id} record={row}: {e}"))?;
            }
        }
        Ok(total)
    })();
    result.map_err(|e|format!("{stem}: {e}"))
}
fn array(d:&[u8],slot:usize,stride:usize,arena:&Arena<'_>,cap:usize)->Result<(usize,usize),String>{
    let p=index(d,slot)?;
    if p==0{return Ok((0,0));}
    let r=arena.containing(p).ok_or_else(||format!("Dogma pointer outside verified resource arenas (slot={slot}, target={p}, element_width={stride}, payload={})",d.len()))?;
    let n=index(d,p-8)?;
    if n>cap{return Err(format!("Dogma array count exceeds limit (slot={slot}, target={p}, count={n}, limit={cap})"));}
    let end=p.checked_add(n.checked_mul(stride).ok_or("Dogma array overflow")?).ok_or("Dogma array overflow")?;
    if end>r.end||end>d.len(){return Err(format!("Dogma array exceeds arena (slot={slot}, target={p}, count={n}, element_width={stride}, arena_end={})",r.end));}
    Ok((p,n))
}
fn raw_text<'a>(d:&'a[u8],slot:usize,arena:&Arena<'_>)->Result<&'a str,String>{
    let (p,n)=array(d,slot,1,arena,65536)?;
    if p==0{return Err("Required dogma text pointer absent".into());}
    std::str::from_utf8(slice(d,p,n)?).map_err(|_|"Invalid dogma text encoding".into())
}
fn text(d:&[u8],slot:usize,arena:&Arena<'_>)->Result<String,String>{
    let s=raw_text(d,slot,arena)?;
    // Explicit preview TSV escape convention. Runtime bundle text policy
    // differs; no automatic publication into runtime content.
    let mut out=String::with_capacity(s.len());
    for c in s.chars(){match c{'\\'=>out.push_str("\\\\"),'\t'=>out.push_str("\\t"),'\r'=>out.push_str("\\r"),'\n'=>out.push_str("\\n"),c if c.is_control()=>return Err("Unsupported dogma text control".into()),c=>out.push(c)}}
    Ok(out)
}
#[derive(Clone,Copy)]
enum Scalar{Text,U32,F32,Bool}
struct Field{name:&'static str,at:usize,kind:Scalar,bit:u32}
struct Spec{stride:usize,presence:usize,repeat:Option<usize>,fields:&'static [Field]}
const ATTR_CATS: Spec = Spec {stride:32,presence:24,repeat:None,fields:&[
    Field {name:"description",at:8,kind:Scalar::Text,bit:0x1},
    Field {name:"name",at:16,kind:Scalar::Text,bit:0},
]};
const UNITS: Spec = Spec {stride:32,presence:24,repeat:None,fields:&[
    Field {name:"name",at:8,kind:Scalar::Text,bit:0},
    Field {name:"descriptionID",at:16,kind:Scalar::U32,bit:0x1},
    Field {name:"displayNameID",at:20,kind:Scalar::U32,bit:0x2},
]};
const ATTRS: Spec = Spec {stride:80,presence:76,repeat:Some(24),fields:&[
    Field {name:"description",at:8,kind:Scalar::Text,bit:0x4},
    Field {name:"name",at:16,kind:Scalar::Text,bit:0},
    Field {name:"attributeID",at:24,kind:Scalar::U32,bit:0},
    Field {name:"categoryID",at:28,kind:Scalar::U32,bit:0x1},
    Field {name:"chargeRechargeTimeID",at:32,kind:Scalar::U32,bit:0x2},
    Field {name:"dataType",at:36,kind:Scalar::U32,bit:0},
    Field {name:"defaultValue",at:40,kind:Scalar::F32,bit:0},
    Field {name:"displayNameID",at:44,kind:Scalar::U32,bit:0x8},
    Field {name:"iconID",at:48,kind:Scalar::U32,bit:0x20},
    Field {name:"maxAttributeID",at:52,kind:Scalar::U32,bit:0x40},
    Field {name:"minAttributeID",at:56,kind:Scalar::U32,bit:0x80},
    Field {name:"tooltipDescriptionID",at:60,kind:Scalar::U32,bit:0x100},
    Field {name:"tooltipTitleID",at:64,kind:Scalar::U32,bit:0x200},
    Field {name:"unitID",at:68,kind:Scalar::U32,bit:0x400},
    Field {name:"displayWhenZero",at:72,kind:Scalar::Bool,bit:0x10},
    Field {name:"highIsGood",at:73,kind:Scalar::Bool,bit:0},
    Field {name:"published",at:74,kind:Scalar::Bool,bit:0},
    Field {name:"stackable",at:75,kind:Scalar::Bool,bit:0},
]};
const EFFECTS: Spec = Spec {stride:112,presence:108,repeat:Some(64),fields:&[
    Field {name:"effectName",at:8,kind:Scalar::Text,bit:0},
    Field {name:"guid",at:16,kind:Scalar::Text,bit:0x80},
    Field {name:"sfxName",at:32,kind:Scalar::Text,bit:0x4000},
    Field {name:"descriptionID",at:40,kind:Scalar::U32,bit:0x1},
    Field {name:"dischargeAttributeID",at:44,kind:Scalar::U32,bit:0x2},
    Field {name:"displayNameID",at:48,kind:Scalar::U32,bit:0x4},
    Field {name:"distribution",at:52,kind:Scalar::U32,bit:0x8},
    Field {name:"durationAttributeID",at:56,kind:Scalar::U32,bit:0x10},
    Field {name:"effectCategory",at:60,kind:Scalar::U32,bit:0},
    Field {name:"effectID",at:64,kind:Scalar::U32,bit:0},
    Field {name:"falloffAttributeID",at:68,kind:Scalar::U32,bit:0x20},
    Field {name:"fittingUsageChanceAttributeID",at:72,kind:Scalar::U32,bit:0x40},
    Field {name:"iconID",at:76,kind:Scalar::U32,bit:0x100},
    Field {name:"npcActivationChanceAttributeID",at:80,kind:Scalar::U32,bit:0x400},
    Field {name:"npcUsageChanceAttributeID",at:84,kind:Scalar::U32,bit:0x800},
    Field {name:"rangeAttributeID",at:88,kind:Scalar::U32,bit:0x1000},
    Field {name:"resistanceAttributeID",at:92,kind:Scalar::U32,bit:0x2000},
    Field {name:"trackingSpeedAttributeID",at:96,kind:Scalar::U32,bit:0x8000},
    Field {name:"disallowAutoRepeat",at:100,kind:Scalar::Bool,bit:0},
    Field {name:"electronicChance",at:101,kind:Scalar::Bool,bit:0},
    Field {name:"isAssistance",at:102,kind:Scalar::Bool,bit:0},
    Field {name:"isOffensive",at:103,kind:Scalar::Bool,bit:0},
    Field {name:"isWarpSafe",at:104,kind:Scalar::Bool,bit:0},
    Field {name:"propulsionChance",at:105,kind:Scalar::Bool,bit:0},
    Field {name:"published",at:106,kind:Scalar::Bool,bit:0},
    Field {name:"rangeChance",at:107,kind:Scalar::Bool,bit:0},
]};

fn field(d:&[u8],row:usize,pres:u32,f:&Field,a:&Arena<'_>)->Result<String,String>{
    if f.bit!=0&&pres&f.bit==0{return Ok(String::new());}
    let o=row+f.at;
    match f.kind{
        Scalar::Text=>text(d,o,a),
        Scalar::U32=>Ok(u32_at(d,o)?.to_string()),
        Scalar::F32=>{let v=f32::from_bits(u32_at(d,o)?);Ok(finite(f64::from(v))?.to_string())},
        Scalar::Bool=>Ok(u8::from(bool_at(d,o)?).to_string()),
    }
}
struct Pin{rel:String,md5:String,size:u64}
fn pins(client:&Path)->Result<BTreeMap<String,Pin>,String>{pins_for(client,&STEMS)}
fn pins_for(client:&Path,stems:&[&str])->Result<BTreeMap<String,Pin>,String>{
    let mut reader=BufReader::with_capacity(65536,File::open(rel_path(client,"resfileindex.txt")?).map_err(|e|e.to_string())?);
    let mut found=BTreeMap::new();let mut line=String::new();let mut count=0;
    loop{
        line.clear();
        let n=(&mut reader).take(65537).read_line(&mut line).map_err(|_|"Invalid resource index encoding")?;
        if n==0{break;}count+=1;
        if n>65536||count>5_000_000{return Err("Resource index exceeds limit".into());}
        let cols:Vec<_>=line.trim().split(',').collect();
        let Some(stem)=cols.first().and_then(|s|s.strip_prefix("res:/staticdata/")).and_then(|s|s.strip_suffix(".fsdbinary"))else{continue;};
        if !stems.contains(&stem){continue;}
        if cols.len()!=5||cols[2].len()!=32||!cols[2].bytes().all(|b|b.is_ascii_hexdigit()){return Err("Invalid dogma resource pin".into());}
        let size=cols[3].parse::<u64>().map_err(|_|"Invalid dogma resource size")?;
        if size==0||size>CAP{return Err("Dogma resource exceeds limit".into());}
        if found.insert(stem.to_owned(),Pin{rel:cols[1].into(),md5:cols[2].to_ascii_lowercase(),size}).is_some(){return Err("Duplicate dogma resource".into());}
    }
    if found.len()!=stems.len(){return Err("Required dogma resource absent".into());}
    Ok(found)
}
fn load(resources:&Path,pin:&Pin)->Result<Vec<u8>,String>{
    let path=rel_path(resources,&pin.rel)?;
    let mut bytes=Vec::new();
    File::open(path).map_err(|_|"Dogma resource unavailable")?.take(pin.size+1).read_to_end(&mut bytes).map_err(|_|"Dogma resource read failed")?;
    if bytes.len() as u64!=pin.size||!super::md5::digest(bytes.as_slice()).map_err(|_|"Dogma resource hash failed")?.eq_ignore_ascii_case(&pin.md5){return Err("Dogma resource size/MD5 mismatch".into());}
    Ok(bytes)
}
struct Table{writer:BufWriter<File>,rows:usize,bytes:u64}
impl Table{
    fn new(stage:&Path,name:&str,header:&str)->Result<Self,String>{
        let p=stage.join(name);fresh(&p)?;
        let writer=BufWriter::new(OpenOptions::new().write(true).create_new(true).open(p).map_err(|e|e.to_string())?);
        let mut t=Self{writer,rows:0,bytes:0};t.line(header)?;t.rows=0;Ok(t)
    }
    fn line(&mut self,s:&str)->Result<(),String>{
        self.bytes=self.bytes.checked_add(s.len() as u64+1).ok_or("Dogma output overflow")?;
        if self.bytes>MAX_OUTPUT||self.rows>=8_000_000{return Err("Dogma preview output exceeds limit".into());}
        writeln!(self.writer,"{s}").map_err(|e|e.to_string())?;self.rows+=1;Ok(())
    }
    fn finish(mut self)->Result<usize,String>{
        self.writer.flush().and_then(|_|self.writer.get_ref().sync_all()).map_err(|e|e.to_string())?;Ok(self.rows)
    }
}
fn keys(stem:&str,raw:&[u8],stride:usize,repeat:usize)->Result<BTreeSet<u32>,String>{
    let mut keys=BTreeSet::new();walk(stem,raw,stride,Some(repeat),|_,id,_,_|{keys.insert(id);Ok(())})?;Ok(keys)
}
fn definitions(stem:&str,raw:&[u8],spec:&Spec,out:&mut Table,mut validate:impl FnMut(&[u8],u32,usize,u32,&Arena<'_>)->Result<(),String>)->Result<BTreeSet<u32>,String>{
    let mut keys=BTreeSet::new();
    walk(stem,raw,spec.stride,spec.repeat,|d,id,row,a|{
        let pres=u32_at(d,row+spec.presence)?;
        validate(d,id,row,pres,&a)?;
        let mut s=id.to_string();
        for f in spec.fields{s.push('\t');s.push_str(&field(d,row,pres,f,&a).map_err(|e|format!("field={}: {e}",f.name))?);}
        out.line(&s)?;keys.insert(id);Ok(())
    })?;
    Ok(keys)
}
fn header(spec:&Spec)->String{let mut s="#key".to_owned();for f in spec.fields{s.push('\t');s.push_str(f.name);}s}
fn reference(set:&BTreeSet<u32>,id:u32)->Result<(),String>{if set.contains(&id){Ok(())}else{Err("Dogma cross-reference mismatch".into())}}
fn optional_ref(d:&[u8],row:usize,pres:u32,bit:u32,off:usize,set:&BTreeSet<u32>,zero_ok:bool)->Result<(),String>{
    if pres&bit!=0{let id=u32_at(d,row+off)?;if id!=0||!zero_ok{reference(set,id)?;}}Ok(())
}
fn opt_u32(d:&[u8],base:usize,pres:u32,bit:u32,off:usize)->Result<String,String>{
    if pres&bit==0{Ok(String::new())}else{Ok(u32_at(d,base+off)?.to_string())}
}
const SKILL_PAIRS:[(u32,u32);6]=[(182,277),(183,278),(184,279),(1285,1286),(1289,1287),(1290,1288)];
fn skill_map(values:&BTreeMap<u32,f64>)->Result<BTreeMap<u32,u32>,String>{
    let mut out=BTreeMap::new();
    for (a,l) in SKILL_PAIRS{
        let id=values.get(&a).copied().unwrap_or(0.0);if id==0.0{continue;}
        let level=values.get(&l).copied().unwrap_or(0.0);
        if id.fract()!=0.0||id<1.0||id>f64::from(u32::MAX)||level.fract()!=0.0||!(0.0..=5.0).contains(&level){return Err("Invalid dogma skill requirement".into());}
        if out.insert(id as u32,level as u32).is_some(){return Err("Duplicate dogma skill requirement".into());}
    }Ok(out)
}
fn skill_dict(d:&[u8],row:usize,a:&Arena<'_>)->Result<BTreeMap<u32,u32>,String>{
    let (buckets,n)=array(d,row+8,8,a,MAX_ARRAY)?;
    let expected=index(d,row+16)?;
    if expected>MAX_ARRAY{return Err("Skill dictionary count exceeds limit".into());}
    let mut out=BTreeMap::new();
    for b in 0..n{
        let (start,count)=array(d,buckets+b*8,8,a,MAX_ARRAY)?;
        if count>expected.saturating_sub(out.len()){return Err("Skill bucket exceeds declared total".into());}
        let mut previous=None;
        for i in 0..count{
            let at=start+i*8;let id=u32_at(d,at)?;let level=u32_at(d,at+4)?;
            if id as usize%n!=b||previous.is_some_and(|p|p>=id)||level>5||out.insert(id,level).is_some(){return Err("Invalid skill dictionary entry".into());}
            previous=Some(id);
        }
    }
    if out.len()!=expected{return Err("Skill dictionary count mismatch".into());}
    Ok(out)
}
fn extract(resources:&Path,pins:&BTreeMap<String,Pin>,stage:&Path)->Result<Vec<(&'static str,&'static str,usize)>,String>{
    let read=|s:&str|load(resources,pins.get(s).ok_or("Missing dogma pin")?);
    let groups=keys("groups",&read("groups")?,32,8)?;
    let types=keys("types",&read("types")?,152,128)?;
    let mut records=Vec::new();
    let mut t=Table::new(stage,"attribute_categories.tsv",&header(&ATTR_CATS))?;
    let cats=definitions("dogmaattributecategories",&read("dogmaattributecategories")?,&ATTR_CATS,&mut t,|_,_,_,_,_|Ok(()))?;
    records.push(("attribute_categories.tsv","dogmaattributecategories",t.finish()?));
    let mut t=Table::new(stage,"units.tsv",&header(&UNITS))?;
    let units=definitions("dogmaunits",&read("dogmaunits")?,&UNITS,&mut t,|_,_,_,_,_|Ok(()))?;
    records.push(("units.tsv","dogmaunits",t.finish()?));
    let mut t=Table::new(stage,"attributes.tsv",&header(&ATTRS))?;
    let attrs=definitions("dogmaattributes",&read("dogmaattributes")?,&ATTRS,&mut t,|d,_,row,pres,_|{
        optional_ref(d,row,pres,0x1,28,&cats,false)?;
        optional_ref(d,row,pres,0x400,68,&units,false)
    })?;
    records.push(("attributes.tsv","dogmaattributes",t.finish()?));
    let mut t=Table::new(stage,"effects.tsv",&header(&EFFECTS))?;
    let mut mods=Table::new(stage,"modifiers.tsv","#effect_id\tordinal\tdomain\tfunc\treferenced_effect_id\tgroup_id\tmodified_attribute_id\tmodifying_attribute_id\toperation\tskill_type_id")?;
    let mut effect_links=BTreeSet::new();
    let effects=definitions("dogmaeffects",&read("dogmaeffects")?,&EFFECTS,&mut t,|d,id,row,pres,a|{
        for (bit,off) in [(0x2,44),(0x10,56),(0x20,68),(0x40,72),(0x400,80),(0x800,84),(0x1000,88),(0x2000,92),(0x8000,96)]{
            optional_ref(d,row,pres,bit,off,&attrs,true)?;
        }
        if pres&0x200!=0{
            let (p,n)=array(d,row+24,48,a,MAX_ARRAY).map_err(|e|format!("modifierInfo: {e}"))?;
            for i in 0..n{
                let base=p+i*48;let mask=u32_at(d,base+40)?;
                optional_ref(d,base,mask,2,20,&groups,false)?;
                optional_ref(d,base,mask,4,24,&attrs,false)?;
                optional_ref(d,base,mask,8,28,&attrs,false)?;
                optional_ref(d,base,mask,32,36,&types,false)?;
                if mask&1!=0{effect_links.insert(u32_at(d,base+16)?);}
                let op=if mask&16!=0{(u32_at(d,base+32)? as i32).to_string()}else{String::new()};
                mods.line(&format!("{id}\t{i}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    text(d,base,a).map_err(|e|format!("modifierInfo[{i}].domain: {e}"))?,text(d,base+8,a).map_err(|e|format!("modifierInfo[{i}].func: {e}"))?,
                    opt_u32(d,base,mask,1,16)?,opt_u32(d,base,mask,2,20)?,
                    opt_u32(d,base,mask,4,24)?,opt_u32(d,base,mask,8,28)?,op,opt_u32(d,base,mask,32,36)?))?;
            }
        }Ok(())
    })?;
    for id in effect_links{reference(&effects,id)?;}
    records.push(("effects.tsv","dogmaeffects",t.finish()?));
    records.push(("modifiers.tsv","dogmaeffects",mods.finish()?));
    let mut av=Table::new(stage,"type_attributes.tsv","#type_id\tattribute_id\tvalue")?;
    let mut ev=Table::new(stage,"type_effects.tsv","#type_id\teffect_id\tis_default\tordinal")?;
    let mut req=BTreeMap::new();
    walk("typedogma",&read("typedogma")?,24,None,|d,id,row,a|{
        reference(&types,id)?;
        let (p,n)=array(d,row+8,16,&a,MAX_ARRAY).map_err(|e|format!("attribute/list slot +8: {e}"))?;
        let mut seen=BTreeSet::new();let mut skills=BTreeMap::new();
        for i in 0..n{
            let at=p+i*16;let v=finite(f64::from_bits(u64_at(d,at)?))?;let key=u32_at(d,at+8)?;
            reference(&attrs,key)?;
            if !seen.insert(key){return Err("Duplicate type attribute".into());}
            if SKILL_PAIRS.iter().any(|&(x,y)|key==x||key==y){skills.insert(key,v);}
            av.line(&format!("{id}\t{key}\t{v}"))?;
        }
        let required=skill_map(&skills)?;
        for key in required.keys(){reference(&types,*key)?;}
        if !required.is_empty(){req.insert(id,required);}
        let (p,n)=array(d,row+16,8,&a,MAX_ARRAY).map_err(|e|format!("effect/list slot +16: {e}"))?;
        for i in 0..n{
            let at=p+i*8;let key=u32_at(d,at)?;reference(&effects,key)?;
            ev.line(&format!("{id}\t{key}\t{}\t{i}",u8::from(bool_at(d,at+4)?)))?;
        }Ok(())
    })?;
    records.push(("type_attributes.tsv","typedogma",av.finish()?));
    records.push(("type_effects.tsv","typedogma",ev.finish()?));
    let mut sk=Table::new(stage,"required_skills.tsv","#type_id\tskill_type_id\tlevel")?;
    walk("requiredskillsfortypes",&read("requiredskillsfortypes")?,24,None,|d,id,row,a|{
        reference(&types,id)?;
        let actual=skill_dict(d,row,&a)?;
        let expected=req.get(&id);
        if expected.map_or(!actual.is_empty(),|x|x!=&actual){return Err("Required skill dictionary disagrees with typedogma".into());}
        for (key,level) in actual{reference(&types,key)?;sk.line(&format!("{id}\t{key}\t{level}"))?;}
        Ok(())
    })?;
    records.push(("required_skills.tsv","requiredskillsfortypes",sk.finish()?));
    Ok(records)
}
// Runtime type data is a selected projection of the same pinned dogma
// source, not the escaped debug TSV format.
pub(super) struct TypeDogmaRow{
    pub(super) attributes:BTreeMap<u32,f64>,
    pub(super) effects:Vec<u32>,
    pub(super) default:u32,
}
pub(super) struct TypeDogma{
    pub(super) rows:BTreeMap<u32,TypeDogmaRow>,
    pub(super) attribute_lines:Vec<String>,
    pub(super) meta_lines:Vec<String>,
    pub(super) effect_lines:Vec<String>,
    pub(super) pins:Vec<(String,String)>,
}
fn clean(s:&str)->String{s.replace(['\r','\n','\t']," ")}
fn number_or_zero(d:&[u8],row:usize,pres:u32,bit:u32,off:usize)->Result<u32,String>{
    if pres&bit==0{Ok(0)}else{u32_at(d,row+off)}
}
pub(super) fn type_inputs(client:&Path,wanted:&BTreeSet<u32>)->Result<TypeDogma,String>{
    let pins=pins(client)?;
    let resources=client.parent().ok_or("Missing client resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing type resource pin")?);
    let mut attributes=BTreeMap::new();let mut metas=BTreeMap::new();
    walk("dogmaattributes",&read("dogmaattributes")?,ATTRS.stride,ATTRS.repeat,|d,id,row,a|{
        let pres=u32_at(d,row+76)?;
        let value=finite(f64::from(f32::from_bits(u32_at(d,row+40)?)))?;
        attributes.insert(id,format!("attribute\t{id}\t{value}\t{}",clean(raw_text(d,row+16,&a)?)));
        metas.insert(id,format!("attrmeta\t{id}\t{}\t{}\t{}\t{}\t{}",
            u8::from(bool_at(d,row+75)?),u8::from(bool_at(d,row+73)?),
            number_or_zero(d,row,pres,0x40,52)?,number_or_zero(d,row,pres,0x80,56)?,u32_at(d,row+36)?));
        Ok(())
    })?;
    let mut rows=BTreeMap::new();let mut used=BTreeSet::new();let mut total=0usize;
    walk("typedogma",&read("typedogma")?,24,None,|d,id,row,a|{
        if !wanted.contains(&id){return Ok(());}
        let mut attrs=BTreeMap::new();let mut effects=Vec::new();let mut default=0;
        let (p,n)=array(d,row+8,16,&a,MAX_ARRAY).map_err(|e|format!("attribute/list slot +8: {e}"))?;
        total=total.checked_add(n).ok_or("Type attribute count overflow")?;
        if total>2_000_000{return Err("Runtime type dogma attribute budget exceeded".into());}
        for i in 0..n{
            let at=p+i*16;let attr=u32_at(d,at+8)?;
            if !attributes.contains_key(&attr){return Err("Unknown runtime type attribute".into());}
            if attrs.insert(attr,finite(f64::from_bits(u64_at(d,at)?))?).is_some(){return Err("Duplicate runtime type attribute".into());}
        }
        let (p,n)=array(d,row+16,8,&a,MAX_ARRAY).map_err(|e|format!("effect/list slot +16: {e}"))?;
        total=total.checked_add(n).ok_or("Type effect count overflow")?;
        if total>2_000_000{return Err("Runtime type dogma count budget exceeded".into());}
        for i in 0..n{
            let at=p+i*8;let effect=u32_at(d,at)?;let is_default=bool_at(d,at+4)?;
            if default==0&&is_default{default=effect;}
            effects.push(effect);used.insert(effect);
        }
        rows.insert(id,TypeDogmaRow{attributes:attrs,effects,default});Ok(())
    })?;
    let mut definitions=BTreeMap::<u32,Vec<String>>::new();let mut modifier_count=0usize;
    walk("dogmaeffects",&read("dogmaeffects")?,EFFECTS.stride,EFFECTS.repeat,|d,id,row,a|{
        if !used.contains(&id){return Ok(());}
        let pres=u32_at(d,row+108)?;
        let val=|bit,off|number_or_zero(d,row,pres,bit,off);
        let guid=if pres&0x80!=0{clean(raw_text(d,row+16,&a)?)}else{String::new()};
        let mut lines=vec![format!("effect\t{id}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            u32_at(d,row+60)?,u8::from(bool_at(d,row+103)?),val(0x10,56)?,val(2,44)?,
            val(0x1000,88)?,val(0x20,68)?,val(0x8000,96)?,clean(raw_text(d,row+8,&a)?),
            guid,u8::from(bool_at(d,row+104)?),val(0x40,72)?)];
        if pres&0x200!=0{
            let (p,n)=array(d,row+24,48,&a,MAX_ARRAY)?;
            modifier_count=modifier_count.checked_add(n).ok_or("Runtime modifiers overflow")?;
            if modifier_count>500_000{return Err("Runtime modifiers limit".into());}
            for i in 0..n{
                let at=p+i*48;let mask=u32_at(d,at+40)?;
                let op=if mask&16!=0{(u32_at(d,at+32)? as i32).to_string()}else{String::new()};
                lines.push(format!("modifier\t{id}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    clean(raw_text(d,at,&a)?),clean(raw_text(d,at+8,&a)?),opt_u32(d,at,mask,4,24)?,
                    opt_u32(d,at,mask,8,28)?,op,opt_u32(d,at,mask,32,36)?,opt_u32(d,at,mask,2,20)?));
            }
        }
        definitions.insert(id,lines);Ok(())
    })?;
    // The legacy extractor skips absent effect definitions; a runtime
    // preview must make missing references explicit instead of publishing.
    if used.iter().any(|id|!definitions.contains_key(id)){return Err("Missing referenced runtime effect definition".into());}
    let sources=["dogmaattributes","typedogma","dogmaeffects"].iter().map(|s|Ok(((*s).to_owned(),pins.get(*s).ok_or("Missing type source")?.md5.clone()))).collect::<Result<Vec<_>,String>>()?;
    Ok(TypeDogma{rows,attribute_lines:attributes.into_values().collect(),meta_lines:metas.into_values().collect(),
        effect_lines:definitions.into_values().flatten().collect(),pins:sources})
}
pub(super) struct SelectedAttrs{
    pub(super) defaults:BTreeMap<u32,f64>,
    pub(super) rows:BTreeMap<u32,BTreeMap<u32,f64>>,
    pub(super) pins:Vec<(String,String)>,
}
impl SelectedAttrs{
    pub(super) fn value(&self,id:u32,attr:u32,fallback:f64)->f64{
        self.rows.get(&id).and_then(|v|v.get(&attr)).or_else(||self.defaults.get(&attr)).copied().unwrap_or(fallback)
    }
}
pub(super) fn selected_attrs(client:&Path,wanted:&BTreeSet<u32>,attrs:&[u32])->Result<SelectedAttrs,String>{
    let sources=["dogmaattributes","typedogma"];
    let pins=pins_for(client,&sources)?;
    let resources=client.parent().ok_or("Missing client resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing attribute resource pin")?);
    let mut defaults=BTreeMap::new();
    walk("dogmaattributes",&read("dogmaattributes")?,ATTRS.stride,ATTRS.repeat,|d,id,row,_|{
        if attrs.contains(&id){defaults.insert(id,finite(f64::from(f32::from_bits(u32_at(d,row+40)?)))?);}Ok(())
    })?;
    let mut rows=BTreeMap::new();let mut total=0usize;
    walk("typedogma",&read("typedogma")?,24,None,|d,id,row,a|{
        if !wanted.contains(&id){return Ok(());}
        let (p,n)=array(d,row+8,16,&a,MAX_ARRAY).map_err(|e|format!("attribute/list slot +8: {e}"))?;
        let mut found=BTreeMap::new();
        for i in 0..n{
            let at=p+i*16;let key=u32_at(d,at+8)?;
            if attrs.contains(&key){
                if found.insert(key,finite(f64::from_bits(u64_at(d,at)?))?).is_some(){return Err("Duplicate selected attribute".into());}
                total=total.checked_add(1).ok_or("Selected attribute overflow")?;
                if total>2_000_000{return Err("Selected attribute budget exceeded".into());}
            }
        }
        rows.insert(id,found);Ok(())
    })?;
    Ok(SelectedAttrs{defaults,rows,pins:sources.iter().map(|s|((*s).to_owned(),pins[*s].md5.clone())).collect()})
}
// Decode nested cFSD dictionary entries, validating each bucket, count,
// key and payload span. Used by planetary production and distribution.
fn nested<T>(d:&[u8],slot:usize,expected:usize,stride:usize,a:&Arena<'_>,mut decode:impl FnMut(usize)->Result<T,String>)->Result<BTreeMap<u32,T>,String>{
    if expected>MAX_ARRAY{return Err("Nested dictionary count exceeds limit".into());}
    let (p,n)=array(d,slot,8,a,MAX_ARRAY)?;let mut out=BTreeMap::new();
    for b in 0..n{
        let (start,count)=array(d,p+b*8,stride,a,MAX_ARRAY)?;
        if count>expected.saturating_sub(out.len()){return Err("Nested dictionary count mismatch".into());}
        let mut previous=None;
        for i in 0..count{
            let pos=start+i*stride;let id=u32_at(d,pos)?;
            if id as usize%n!=b||previous.is_some_and(|p|p>=id)||out.insert(id,decode(pos)?).is_some(){return Err("Nested dictionary key invariant".into());}
            previous=Some(id);
        }
    }
    if out.len()!=expected{return Err("Nested dictionary total mismatch".into());}Ok(out)
}
pub(super) fn pi_rows(client:&Path,all_types:&BTreeSet<u32>)->Result<(Vec<String>,Vec<String>,Vec<(String,String)>),String>{
    let sources=["schematics","globaltypes"];
    let pins=pins_for(client,&sources)?;
    let resources=client.parent().ok_or("Missing client resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing PI resource pin")?);
    let mut schematics=BTreeMap::new();let mut resources_rows=BTreeMap::new();
    walk("schematics",&read("schematics")?,40,None,|d,id,row,a|{
        let(p,n)=array(d,row+8,4,&a,MAX_ARRAY)?;
        let mut pins=Vec::new();for i in 0..n{let t=u32_at(d,p+i*4)?;reference(all_types,t)?;pins.push(t.to_string());}
        let types=nested(d,row+16,index(d,row+24)?,12,&a,|pos|Ok((u32_at(d,pos+4)?,bool_at(d,pos+8)?)))?;
        let mut ins=Vec::new();let mut outs=Vec::new();
        for (t,(q,input)) in types{reference(all_types,t)?;if input{ins.push(format!("{t}={q}"));}else{outs.push(format!("{t}={q}"));}}
        schematics.insert(id,format!("schematic\t{id}\t{}\t{}\t{}\t{}",u32_at(d,row+32)?,pins.join(","),ins.join(";"),outs.join(";")));Ok(())
    })?;
    walk("globaltypes",&read("globaltypes")?,24,None,|d,id,row,a|{
        reference(all_types,id)?;
        let types=nested(d,row+8,index(d,row+16)?,16,&a,|pos|finite(f64::from_bits(u64_at(d,pos+8)?)))?;
        let mut dist=Vec::new();for(t,v) in types{reference(all_types,t)?;dist.push(format!("{t}={v}"));}
        resources_rows.insert(id,format!("resource\t{id}\t{}",dist.join(";")));Ok(())
    })?;
    Ok((schematics.into_values().collect(),resources_rows.into_values().collect(),sources.iter().map(|s|((*s).to_owned(),pins[*s].md5.clone())).collect()))
}
// Pinned graphic IDs / locations from findings/pyd-schemas.tsv and
// tools/fsd.py. Only the directional locator projection is required.
pub(super) struct Locator{
    pub(super) category:String,pub(super) name:String,
    pub(super) direction:[f64;3],pub(super) position:[f64;3],
}
pub(super) struct Location{pub(super) hull:String,pub(super) locators:Vec<Locator>}
pub(super) struct GraphicLocations{
    pub(super) ids:BTreeMap<u32,u32>,
    pub(super) locations:BTreeMap<u32,Location>,
    pub(super) pins:Vec<(String,String)>
}
fn optional_text(d:&[u8],slot:usize,a:&Arena<'_>)->Result<String,String>{
    if index(d,slot)?==0{Ok(String::new())}else{Ok(clean(raw_text(d,slot,a)?))}
}
fn vec3(d:&[u8],at:usize)->Result<[f64;3],String>{
    let mut out=[0.0;3];for(i,x) in out.iter_mut().enumerate(){*x=finite(f64::from(f32::from_bits(u32_at(d,at+i*4)?)))?;}Ok(out)
}
pub(super) fn graphic_locations(client:&Path,wanted:&BTreeSet<u32>)->Result<GraphicLocations,String>{
    let sources=["graphicids","graphiclocations"];
    let pins=pins_for(client,&sources)?;
    let resources=client.parent().ok_or("Missing client resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing graphics resource pin")?);
    let mut ids=BTreeMap::new();
    walk("graphicids",&read("graphicids")?,160,None,|d,id,row,_|{
        if wanted.contains(&id)&&u32_at(d,row+156)?&0x80!=0{ids.insert(id,u32_at(d,row+148)?);}Ok(())
    })?;
    let selected=ids.values().copied().collect::<BTreeSet<_>>();
    let mut locations=BTreeMap::new();let mut total=0usize;
    walk("graphiclocations",&read("graphiclocations")?,40,None,|d,id,row,a|{
        if !selected.contains(&id){return Ok(());}
        let hull=optional_text(d,row+16,&a)?;let pres=u32_at(d,row+32)?;
        let mut locators=Vec::new();
        if pres&1!=0{
            let(p,n)=array(d,row+8,40,&a,MAX_ARRAY)?;
            total=total.checked_add(n).ok_or("Directional locator overflow")?;
            if total>100_000{return Err("Directional locator limit".into());}
            for i in 0..n{let at=p+i*40;locators.push(Locator{category:optional_text(d,at,&a)?,name:optional_text(d,at+8,&a)?,direction:vec3(d,at+16)?,position:vec3(d,at+28)?});}
        }
        locations.insert(id,Location{hull,locators});Ok(())
    })?;
    Ok(GraphicLocations{ids,locations,pins:sources.iter().map(|s|((*s).to_owned(),pins[*s].md5.clone())).collect()})
}
// Selected registered sections; layouts pinned in findings/pyd-schemas.tsv.
pub(super) fn wallet_rows(client:&Path)->Result<(Vec<String>,String),String>{
    let pins=pins_for(client,&["accountingentrytypes"])?;
    let resources=client.parent().ok_or("Missing resource parent")?.join("ResFiles");unlinked(&resources)?;
    let pin=&pins["accountingentrytypes"];let raw=load(&resources,pin)?;
    let mut names=BTreeMap::new();
    walk("accountingentrytypes",&raw,40,None,|d,id,row,_|{
        let name=u32_at(d,row+32)?;
        if name!=0{names.insert(id,name);}Ok(())
    })?;
    if names.is_empty(){return Err("No named wallet entry types".into());}
    for id in 0..=108{
        let expected=if [100,104,105].contains(&id){None}else{Some(59792+id)};
        if names.get(&id).copied()!=expected{return Err("Wallet entry type name run disagrees with pinned reference".into());}
    }
    if names.iter().any(|(&id,&mid)|id>108&&mid==59792u32.saturating_add(id)){return Err("Wallet entry type name beyond pinned run".into());}
    Ok((names.into_iter().map(|(id,mid)|format!("{id}\t{mid}")).collect(),pin.md5.clone()))
}
pub(super) struct DeployRows{
    pub(super) units:Vec<String>,
    pub(super) metenox:String,
    pub(super) md5:String,
}
fn i32_at(d:&[u8],at:usize)->Result<i32,String>{Ok(u32_at(d,at)? as i32)}
fn f32_at(d:&[u8],at:usize)->Result<f64,String>{finite(f64::from(f32::from_bits(u32_at(d,at)?)))}
fn opt_f32(d:&[u8],row:usize,mask:u32,bit:u32,off:usize)->Result<String,String>{
    if mask&bit==0{Ok(String::new())}else{Ok(f32_at(d,row+off)?.to_string())}
}
fn unit_projection(d:&[u8],row:usize,group:u32)->Result<Option<String>,String>{
    let mask=u32_at(d,row+1808)?;
    let has=|bit|mask&bit!=0;
    if group==1249{
        if !has(1)||!has(0x80000){return Ok(None);}
        let range=i32_at(d,row+1288)?;
        if range<=0{return Ok(None);}
        let decay=if has(0x400000){i32_at(d,row+1316)?}else{0};
        let dep=has(0x1000000);
        let (gap,gate,sec)=if dep{
            let base=row+240;let p=u32_at(d,base+92)?;
            (f32_at(d,base+56)?,opt_f32(d,base,p,0x200000,64)?,opt_f32(d,base,p,0x8000,32)?)
        }else{(0.0,String::new(),String::new())};
        return Ok(Some(format!("{group}\t{}\t{decay}\t0\t0\t0\t{gap}\t\t\t\t{range}\t{gate}\t{sec}",i32_at(d,row+1160)?)));
    }
    if !has(1)||!has(0x10000)||!has(0x400000)||!has(0x1000000){return Ok(None);}
    let cargo=row+184;let deploy=row+240;let p=u32_at(d,cargo+32)?;
    let access=if p&2!=0{i32_at(d,cargo+16)?}else{0};
    let add=if p&8!=0{u8::from(bool_at(d,cargo+25)?)}else{0};
    let (max,min,cycle)=if has(0x10)&&has(0x40){
        (i32_at(d,row+1200)?.to_string(),i32_at(d,row+1204)?.to_string(),i32_at(d,row+1196)?.to_string())
    }else{(String::new(),String::new(),String::new())};
    Ok(Some(format!("{group}\t{}\t{}\t{access}\t{add}\t{}\t{}\t{max}\t{min}\t{cycle}\t\t\t",
        i32_at(d,row+1160)?,i32_at(d,row+1316)?,f32_at(d,deploy+12)?,f32_at(d,deploy+56)?)))
}
pub(super) fn deploy_rows(client:&Path,groups:&BTreeMap<u32,u32>)->Result<DeployRows,String>{
    let pins=pins_for(client,&["spacecomponentsbytype"])?;
    let resources=client.parent().ok_or("Missing resource parent")?.join("ResFiles");unlinked(&resources)?;
    let pin=&pins["spacecomponentsbytype"];
    let mut units=BTreeMap::<u32,(u32,String)>::new();let mut moon=None;
    walk("spacecomponentsbytype",&load(&resources,pin)?,1824,None,|d,id,row,_|{
        if let Some(&group)=groups.get(&id){
            if [1246,1250,1249].contains(&group){
                if let Some(line)=unit_projection(d,row,group)?{
                    let replace=units.get(&group).is_none_or(|(old,_)|id<*old);
                    if replace{units.insert(group,(id,line));}
                }
            }
        }
        if id==81826&&u32_at(d,row+1808)?&0x20!=0{
            moon=Some(format!("81826\t{}\t81143\t{}\t{}\t",i32_at(d,row+1184)?,i32_at(d,row+1192)?,f32_at(d,row+1188)?));
        }
        Ok(())
    })?;
    let mut rows=Vec::new();
    for group in [1246,1250,1249]{
        match units.remove(&group){Some((_,line))=>rows.push(line),None if group==1249=>{},None=>return Err("Missing base deployable component row".into())}
    }
    Ok(DeployRows{units:rows,metenox:moon.ok_or("Missing Metenox autoMoonMiner component")?,md5:pin.md5.clone()})
}
// Runtime catalogue and starter-agent projections. All offsets from the
// verified record-relative layouts in findings/pyd-schemas.tsv.
pub(super) type RuntimeRows=Vec<(&'static str,&'static str,Vec<String>)>;
fn id_list(d:&[u8],slot:usize,a:&Arena<'_>)->Result<String,String>{
    let(p,n)=array(d,slot,4,a,MAX_ARRAY)?;
    let mut out=Vec::with_capacity(n);
    for i in 0..n{out.push(u32_at(d,p+i*4)?.to_string());}
    Ok(out.join(","))
}
fn opt_list(d:&[u8],row:usize,mask:u32,bit:u32,off:usize,a:&Arena<'_>)->Result<String,String>{
    if mask&bit==0{Ok(String::new())}else{id_list(d,row+off,a)}
}
fn lookup_id(m:&BTreeMap<u32,u32>,id:u32)->String{m.get(&id).map(u32::to_string).unwrap_or_default()}
fn signed_optional(d:&[u8],row:usize,mask:u32,bit:u32,off:usize)->Result<String,String>{
    if mask&bit==0{Ok(String::new())}else{Ok(i32_at(d,row+off)?.to_string())}
}
pub(super) struct ConquestEmitter{pub(super) filter:String,pub(super) interval:i32,pub(super) duration:i32,pub(super) values:BTreeMap<i32,f64>}
pub(super) struct ConquestComponent{pub(super) emitter:Option<ConquestEmitter>,pub(super) global:Option<(i32,BTreeMap<i32,f64>)>,pub(super) trader:Option<(i32,Vec<u32>)>}
pub(super) struct ConquestRecipe{pub(super) group:String,pub(super) isk:i32,pub(super) inputs:BTreeMap<i32,i32>,pub(super) outputs:BTreeMap<i32,i32>}
pub(super) fn conquest_inputs(client:&Path)->Result<(BTreeMap<u32,ConquestComponent>,BTreeMap<u32,ConquestRecipe>,BTreeMap<u32,(u32,String)>,BTreeMap<u32,String>,Vec<(String,String)>),String>{
    let stems=["spacecomponentsbytype","itemtraderrecipes","types","groups"];let pins=pins_for(client,&stems)?;
    let resources=client.parent().ok_or("Missing conquest resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing conquest source")?);
    let mut comp=BTreeMap::new();
    walk("spacecomponentsbytype",&read("spacecomponentsbytype")?,1824,None,|d,id,r,a|{
        let p=u32_at(d,r+1816)?;let q=u32_at(d,r+1812)?;
        let emitter=if p&0x1000000!=0{let at=r+1008;
            let values=numeric_dict(d,at,16,8,16,8,&a,|v|finite(f64::from_bits(u64_at(d,v)?)))?;
            let filter=if u32_at(d,at+36)?&1!=0{optional_text(d,at+16,&a)?}else{String::new()};
            Some(ConquestEmitter{filter,interval:i32_at(d,at+28)?,duration:i32_at(d,at+24)?,values})
        }else{None};
        let global=if p&0x2000000!=0&&u32_at(d,r+1048+28)?&2!=0{
            let at=r+1048;Some((i32_at(d,at+16)?,numeric_dict(d,at,16,8,16,8,&a,|v|finite(f64::from_bits(u64_at(d,v)?)))?))
        }else{None};
        let trader=if q&0x40000!=0{let at=r+464;
            let mut ids=Vec::new();if u32_at(d,at+12)?&1!=0{let(p,n)=array(d,at,4,&a,MAX_ARRAY)?;for i in 0..n{ids.push(u32_at(d,p+i*4)?);}}
            Some((i32_at(d,at+8)?,ids))
        }else{None};
        if emitter.is_some()||global.is_some()||trader.is_some(){comp.insert(id,ConquestComponent{emitter,global,trader});}Ok(())
    })?;
    let mut recipes=BTreeMap::new();
    walk("itemtraderrecipes",&read("itemtraderrecipes")?,72,None,|d,id,r,a|{
        let p=u32_at(d,r+64)?;
        let group=if p&2!=0{optional_text(d,r+8,&a)?}else{String::new()};
        let inputs=numeric_dict(d,r+16,8,4,16,8,&a,|v|i32_at(d,v))?;
        let outputs=numeric_dict(d,r+40,8,4,16,8,&a,|v|i32_at(d,v))?;
        recipes.insert(id,ConquestRecipe{group,isk:i32_at(d,r+60)?,inputs,outputs});Ok(())
    })?;
    let mut type_mids=BTreeMap::new();let mut group_mids=BTreeMap::new();let mut mids=BTreeSet::new();
    walk("types",&read("types")?,152,None,|d,id,r,_|{
        let group=u32_at(d,r+84)?;
        if comp.contains_key(&id)||(5186..5199).contains(&group)||(5265..5269).contains(&group){
            let mid=u32_at(d,r+132)?;mids.insert(mid);type_mids.insert(id,(group,mid));}
        Ok(())
    })?;
    walk("groups",&read("groups")?,32,Some(8),|d,id,r,_|{
        if (5186..5199).contains(&id)||(5265..5269).contains(&id){let mid=u32_at(d,r+12)?;mids.insert(mid);group_mids.insert(id,mid);}Ok(())
    })?;
    let(names,hash,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let types=type_mids.into_iter().map(|(id,(g,mid))|(id,(g,names.get(&mid).map(|s|clean(s)).unwrap_or_default()))).collect();
    let groups=group_mids.into_iter().map(|(id,mid)|(id,names.get(&mid).map(|s|clean(s)).unwrap_or_default())).collect();
    let mut sources=stems.iter().map(|s|((*s).into(),pins[*s].md5.clone())).collect::<Vec<_>>();sources.push(("en-us".into(),hash));
    Ok((comp,recipes,types,groups,sources))
}
pub(super) fn fw_rows(client:&Path)->Result<(RuntimeRows,Vec<(String,String)>),String>{
    let stems=["warzonespositiondata","spacecomponentsbytype"];let pins=pins_for(client,&stems)?;
    let resources=client.parent().ok_or("Missing FW resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing FW source")?);
    let mut systems=BTreeMap::new();
    walk("warzonespositiondata",&read("warzonespositiondata")?,32,None,|d,id,r,a|{
        // value struct width 48, alignment 8 (territory sprite string
        // pointer); integer and pointer keys both align value to +8.
        let rows=numeric_dict(d,r+8,56,8,56,8,&a,|p|{
            let bits=u32_at(d,p+40)?;
            let visible=bits&1!=0&&bool_at(d,p+36)?;
            Ok((u32_at(d,p+24)?,visible&&bits&2!=0))
        })?;
        for(key,(sid,visible))in rows{if !visible{continue;}if key as u32!=sid{return Err("FW system key mismatch".into());}
            if systems.insert(sid,format!("{sid}\t{id}")).is_some(){return Err("FW system in multiple warzones".into());}}
        Ok(())
    })?;
    let mut scores=BTreeMap::new();let mut captures=BTreeMap::new();
    walk("spacecomponentsbytype",&read("spacecomponentsbytype")?,1824,None,|d,id,r,_|{
        let mask=u32_at(d,r+1812)?;
        if mask&0x2000!=0{let at=r+1512;let p=u32_at(d,at+8)?;
            scores.insert(id,format!("{id}\t{}\t{}",signed_optional(d,at,p,1,0)?,signed_optional(d,at,p,2,4)?));}
        if mask&0x800!=0{let at=r+1488;
            captures.insert(id,format!("{id}\t{}\t{}\t{}\t{}\t{}\t{}",i32_at(d,at+8)?,i32_at(d,at+16)?,i32_at(d,at+12)?,u8::from(bool_at(d,at+20)?),i32_at(d,at+4)?,i32_at(d,at)?));}
        Ok(())
    })?;
    Ok((vec![("facwar/systems.tsv","#system_id\twarzone_id",systems.into_values().collect()),
        ("facwar/scoreboards.tsv","#type_id\tattacker_wins\toccupier_wins",scores.into_values().collect()),
        ("facwar/capture_points.tsv","#type_id\tseconds\trange\tpoint_value\tlooping\tcapturing\tblocking",captures.into_values().collect())],
        stems.iter().map(|s|((*s).into(),pins[*s].md5.clone())).collect()))
}
pub(super) fn store_type_facts(client:&Path,wanted:&BTreeSet<u32>)->Result<(BTreeMap<u32,(String,String,f64)>,Vec<(String,String)>),String>{
    let pins=pins_for(client,&["types"])?;let resources=client.parent().ok_or("Missing store type parent")?.join("ResFiles");unlinked(&resources)?;
    let mut types=BTreeMap::new();let mut mids=BTreeSet::new();
    walk("types",&load(&resources,&pins["types"])?,152,None,|d,id,r,_|{if wanted.contains(&id){
        let p=u32_at(d,r+148)?;let name=u32_at(d,r+132)?;let desc=npc_optional(d,r,p,8,68)?;
        let volume=if p&0x800000!=0{finite(f64::from_bits(u64_at(d,r+56)?))?}else{0.0};
        mids.insert(name);mids.extend(desc);types.insert(id,(name,desc,volume));}Ok(())
    })?;
    let(names,hash,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let rows=types.into_iter().map(|(id,(n,d,v))|(id,(names.get(&n).cloned().unwrap_or_default(),d.and_then(|d|names.get(&d).cloned()).unwrap_or_default(),v))).collect();
    Ok((rows,vec![("types".into(),pins["types"].md5.clone()),("en-us".into(),hash)]))
}
pub(super) fn special_npc_needs(attrs:BTreeMap<u32,f64>,effects:Vec<u32>)->(String,&'static str){
    let t=NpcType{attrs,effects,..NpcType::default()};
    let needs=npc_needs(&t);(needs.join(","),npc_role(&needs))
}
pub(super) fn proving_rows(client:&Path)->Result<(RuntimeRows,Vec<(String,String)>),String>{
    let stems=["pvpfilamentmatchtypes","types"];let pins=pins_for(client,&stems)?;
    let resources=client.parent().ok_or("Missing proving resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing proving source")?);
    let mut groups=BTreeMap::new();
    walk("types",&read("types")?,152,None,|d,id,r,_|{groups.insert(id,u32_at(d,r+84)?);Ok(())})?;
    let mut matches=BTreeMap::new();let mut rewards=BTreeMap::new();
    walk("pvpfilamentmatchtypes",&read("pvpfilamentmatchtypes")?,96,None,|d,id,r,a|{
        let p=u32_at(d,r+92)?;let filament=u32_at(d,r+32)?;
        if groups.get(&filament)!=Some(&4050){return Err(format!("Proving match {id} filament not in group 4050"));}
        let mut fields=vec![id.to_string()];
        for(off,bit)in [(32,0),(60,0),(36,0),(52,0x10),(84,0),(48,8),(44,4),(56,0x20),(16,1),(40,2),(64,0x40),(68,0x80),(24,0),(20,0),(28,0),(72,0),(76,0),(80,0),(88,0)]{
            fields.push(if bit==0{i32_at(d,r+off)?.to_string()}else{signed_optional(d,r,p,bit,off)?});
        }
        matches.insert(id,fields.join("\t"));
        let(start,n)=array(d,r+8,8,&a,MAX_ARRAY)?;let mut rows=Vec::with_capacity(n);
        for i in 0..n{let pos=start+i*8;rows.push(format!("{id}\t{}\t{}",i32_at(d,pos)?,i32_at(d,pos+4)?));}
        rewards.insert(id,rows);Ok(())
    })?;
    Ok((vec![
        ("proving/match_types.tsv","#match_type_id\tfilament_type_id\tfleets\tfleet_size\tmin_queue_multiplier\tship_restrictions\tmax_of_ship_type\tmax_of_ship_group\tmeta_level_cap\tbanned_modules_list\tlimited_modules_list\tlimited_modules_count\tloot_table_id\tevent_name_id\tevent_description_id\tfilament_description_id\trestrictions_description_id\trewards_hint_id\trules_hint_id\tship_restrictions_hint_id",matches.into_values().collect()),
        ("proving/match_rewards.tsv","#match_type_id\tamount\ttype_id",rewards.into_values().flatten().collect())
    ],stems.iter().map(|s|((*s).into(),pins[*s].md5.clone())).collect()))
}
pub(super) fn geode_candidates(client:&Path)->Result<(BTreeMap<u32,(String,u32,f64)>,Vec<(String,String)>),String>{
    let stems=["crates","types"];let pins=pins_for(client,&stems)?;
    let resources=client.parent().ok_or("Missing geode resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing geode source")?);
    let mut candidates=BTreeMap::new();
    walk("crates",&read("crates")?,168,None,|d,_,r,a|{
        let p=u32_at(d,r+160)?;
        if raw_text(d,r+64,&a)?!="hacking"{return Ok(());}
        if p&0x40!=0&&u32_at(d,r+148)?!=0{return Ok(());}
        if p&2!=0&&array(d,r+48,4,&a,MAX_ARRAY)?.1!=0{return Ok(());}
        if p&4!=0&&array(d,r+56,4,&a,MAX_ARRAY)?.1!=0{return Ok(());}
        candidates.insert(u32_at(d,r+152)?,u32_at(d,r+144)?);Ok(())
    })?;
    let mut selected=BTreeMap::new();let mut mids=BTreeSet::new();
    walk("types",&read("types")?,152,None,|d,id,r,_|{
        if let Some(&mid)=candidates.get(&id){
            let p=u32_at(d,r+148)?;let volume=if p&0x800000!=0{finite(f64::from_bits(u64_at(d,r+56)?))?}else{0.0};
            selected.insert(id,(mid,u32_at(d,r+84)?,volume));mids.insert(mid);
        }Ok(())
    })?;
    let(names,hash,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let rows=selected.into_iter().map(|(id,(mid,g,v))|(id,(names.get(&mid).map(|s|s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default(),g,v))).collect();
    let mut sources=stems.iter().map(|s|((*s).into(),pins[*s].md5.clone())).collect::<Vec<_>>();sources.push(("en-us".into(),hash));Ok((rows,sources))
}
pub(super) fn lp_names(client:&Path,wanted:&BTreeSet<u32>)->Result<(BTreeMap<u32,String>,Vec<(String,String)>),String>{
    let pins=pins_for(client,&["types"])?;let resources=client.parent().ok_or("Missing type resource parent")?.join("ResFiles");unlinked(&resources)?;
    let mut ids=BTreeMap::new();let mut mids=BTreeSet::new();
    walk("types",&load(&resources,&pins["types"])?,152,None,|d,id,r,_|{if wanted.contains(&id){let mid=u32_at(d,r+132)?;ids.insert(id,mid);mids.insert(mid);}Ok(())})?;
    let(names,hash,_)=super::semantic_localization::selected_messages(client,&mids)?;
    Ok((ids.into_iter().filter_map(|(id,mid)|names.get(&mid).map(|s|(id,clean(s)))).collect(),vec![("types".into(),pins["types"].md5.clone()),("en-us".into(),hash)]))
}
fn mutator_range(d:&[u8],p:usize)->Result<(f64,f64,Option<u8>),String>{
    let min=f32_at(d,p+4).map_err(|e|format!("min: {e}"))?;
    let max=f32_at(d,p).map_err(|e|format!("max: {e}"))?;
    let high=if u32_at(d,p+12)?&1!=0{Some(slice(d,p+8,1)?[0])}else{None};
    Ok((min,max,high))
}
pub(super) fn mutator_rows(client:&Path)->Result<(RuntimeRows,Vec<(String,String)>),String>{
    let stem="dynamicitemattributes";let pins=pins_for(client,&[stem])?;
    let resources=client.parent().ok_or("Missing mutator resource parent")?.join("ResFiles");unlinked(&resources)?;
    let mut ranges=BTreeMap::new();let mut mappings=BTreeSet::new();let mut reversed=0usize;let mut noncanonical=0usize;
    walk(stem,&load(&resources,&pins[stem])?,32,None,|d,id,r,a|{
        // Preserve the client's named endpoints, not an ordered interval.
        // Legacy ranges_rows and problems require finite values, but do
        // not require min <= max. highIsGood is a u8, tested for truthiness.
        let rs=numeric_dict(d,r+8,20,4,24,8,&a,|p|mutator_range(d,p))
            .map_err(|e|format!("attributeIDs: {e}"))?;
        for(attr,(min,max,high))in rs{
            if min>max{reversed+=1;}
            if high.is_some_and(|b|b>1){noncanonical+=1;}
            ranges.insert((id,attr),format!("{id}\t{attr}\t{min}\t{max}\t{}",high.map(|b|u8::from(b!=0).to_string()).unwrap_or_default()));
        }
        let(p,n)=array(d,r+24,16,&a,MAX_ARRAY)?;
        for i in 0..n{let at=p+i*16;let result=u32_at(d,at+8)?;let(start,count)=array(d,at,4,&a,MAX_ARRAY)?;
            for j in 0..count{mappings.insert((id,result,u32_at(d,start+j*4)?));if mappings.len()>2_000_000{return Err("Mutator mapping row limit".into());}}
        }
        Ok(())
    })?;
    if ranges.is_empty()||mappings.is_empty(){return Err("Empty mutator tables".into());}
    println!("Mutator named endpoints retained: {reversed} descending ranges; {noncanonical} noncanonical truthy flags.");
    Ok((vec![("mutators/ranges.tsv","#mutator_type_id\tattribute_id\tmin\tmax\thigh_is_good",ranges.into_values().collect()),
        ("mutators/mappings.tsv","#mutator_type_id\tresult_type_id\tsource_type_id",mappings.into_iter().map(|(m,r,s)|format!("{m}\t{r}\t{s}")).collect())],
        vec![(stem.into(),pins[stem].md5.clone())]))
}
pub(super) fn licence_rows(client:&Path)->Result<(RuntimeRows,Vec<(String,String)>),String>{
    let stem="shipcosmeticlicenses";let pins=pins_for(client,&[stem])?;
    let resources=client.parent().ok_or("Missing licence resource parent")?.join("ResFiles");unlinked(&resources)?;
    let mut rows=BTreeMap::new();
    walk(stem,&load(&resources,&pins[stem])?,20,None,|d,id,r,_|{
        rows.insert(id,format!("{id}\t{}\t{}\t{}\t{}",i32_at(d,r+8)?,i32_at(d,r+12)?,i32_at(d,r+4)?,i32_at(d,r+16)?));Ok(())
    })?;
    Ok((vec![("cosmetics/ship-licences.tsv","#licence_id\ttype_id\tship_type_id\tcosmetic_type\tslot_group",rows.into_values().collect())],vec![(stem.into(),pins[stem].md5.clone())]))
}
pub(super) fn catalogue_rows(client:&Path)->Result<(RuntimeRows,Vec<(String,String)>),String>{
    let stems=["types","groups","marketgroups","typelist","typematerials","compressibletypes"];
    let pins=pins_for(client,&stems)?;
    let resources=client.parent().ok_or("Missing resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing catalogue source")?);
    let mut categories=BTreeMap::new();
    walk("groups",&read("groups")?,32,Some(8),|d,id,row,_|{categories.insert(id,u32_at(d,row+4)?);Ok(())})?;
    let mut market=BTreeMap::new();
    walk("types",&read("types")?,152,None,|d,id,row,_|{
        let pres=u32_at(d,row+148)?;let group=u32_at(d,row+84)?;
        let base=if pres&1!=0{finite(f64::from_bits(u64_at(d,row+8)?))?}else{0.0};
        let portion=if pres&0x4000!=0{let n=u64_at(d,row+40)? as i64;if n==0{1}else{n}}else{1};
        let published=if pres&0x8000!=0{u8::from(bool_at(d,row+145)?)}else{0};
        let mut fields=vec![id.to_string(),group.to_string(),lookup_id(&categories,group),signed_optional(d,row,pres,0x400,96)?,base.to_string()];
        for(bit,off) in [(0x1000,100),(0x2000,104),(0x200000,124),(0x400000,136),(0x20,72),(0x40000,116),(0x1000000,140)]{
            fields.push(signed_optional(d,row,pres,bit,off)?);
        }
        fields.push(portion.to_string());fields.push(published.to_string());market.insert(id,fields.join("\t"));Ok(())
    })?;
    let types=market.keys().copied().collect::<BTreeSet<_>>();
    let mut groups=BTreeMap::new();let mut mids=BTreeSet::new();
    walk("marketgroups",&read("marketgroups")?,28,None,|d,id,row,_|{
        let p=u32_at(d,row+24)?;let mid=u32_at(d,row+12)?;mids.insert(mid);
        groups.insert(id,(format!("{id}\t{}\t{}\t{}",signed_optional(d,row,p,4,16)?,u8::from(bool_at(d,row+20)?),signed_optional(d,row,p,2,8)?),mid));Ok(())
    })?;
    let(names,loc_md5,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let mut lists=BTreeMap::new();
    walk("typelist",&read("typelist")?,88,None,|d,id,row,a|{
        let mut fields=vec![id.to_string()];
        for off in [56,48,40,32,24,16]{fields.push(id_list(d,row+off,&a)?);}
        lists.insert(id,fields.join("\t"));Ok(())
    })?;
    let mut plain=BTreeMap::new();let mut random=BTreeMap::new();let mut count=0usize;
    walk("typematerials",&read("typematerials")?,32,None,|d,id,row,a|{
        reference(&types,id)?;
        let(p,n)=array(d,row+8,8,&a,MAX_ARRAY)?;
        let mut rows=Vec::new();
        for i in 0..n{let at=p+i*8;let t=u32_at(d,at)?;reference(&types,t)?;rows.push(format!("{id}\t{t}\t{}",i32_at(d,at+4)?));}
        count=count.checked_add(n).ok_or("Material count overflow")?;plain.insert(id,rows);
        if u32_at(d,row+24)?&1!=0{
            let(p,n)=array(d,row+16,12,&a,MAX_ARRAY)?;let mut rows=Vec::new();
            for i in 0..n{
                let at=p+i*12;let t=u32_at(d,at)?;reference(&types,t)?;
                let lo=i32_at(d,at+8)?;let hi=i32_at(d,at+4)?;
                if lo>hi{return Err("Random material quantity order".into());}
                rows.push(format!("{id}\t{t}\t{lo}\t{hi}"));
            }count=count.checked_add(n).ok_or("Material count overflow")?;random.insert(id,rows);
        }
        if count>2_000_000{return Err("Material row budget".into());}Ok(())
    })?;
    let mut compressed=BTreeMap::new();
    walk("compressibletypes",&read("compressibletypes")?,8,None,|d,id,row,_|{
        let t=u32_at(d,row+4)?;reference(&types,id)?;reference(&types,t)?;compressed.insert(id,format!("{id}\t{t}"));Ok(())
    })?;
    // Existing verified 3720952 counts (tools/content_types.py).
    if (market.len(),groups.len(),lists.len(),compressed.len())!=(53941,2125,477,220){return Err("Pinned catalogue count mismatch".into());}
    let mut sources=stems.iter().map(|s|((*s).to_owned(),pins[*s].md5.clone())).collect::<Vec<_>>();sources.push(("en-us".into(),loc_md5));
    Ok((vec![
        ("types/market.tsv","#type_id\tgroup_id\tcategory_id\tmarket_group_id\tbase_price\tmeta_group_id\tmeta_level\ttech_level\tvariation_parent_type_id\tfaction_id\trace_id\twreck_type_id\tportion_size\tpublished",market.into_values().collect()),
        ("types/marketgroups.tsv","#market_group_id\tparent_id\thas_types\ticon_id\tname",groups.into_values().map(|(s,mid)|format!("{s}\t{}",names.get(&mid).map(|s|clean(s)).unwrap_or_default())).collect()),
        ("types/typelists.tsv","#list_id\tinc_types\tinc_groups\tinc_cats\texc_types\texc_groups\texc_cats",lists.into_values().collect()),
        ("types/materials.tsv","#type_id\tmaterial_type_id\tquantity",plain.into_values().flatten().collect()),
        ("types/materials-random.tsv","#type_id\tmaterial_type_id\tqmin\tqmax",random.into_values().flatten().collect()),
        ("types/compress.tsv","#type_id\tcompressed_type_id",compressed.into_values().collect())
    ],sources))
}
pub(super) fn agent_rows(client:&Path,stations:&BTreeMap<u32,u32>)->Result<(RuntimeRows,Vec<(String,String)>),String>{
    let stems=["npccharacters","npccorporations","schools","schoolmap","races","bloodlines","epicarcs"];
    let pins=pins_for(client,&stems)?;
    let resources=client.parent().ok_or("Missing resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing agent source")?);
    let mut corps=BTreeMap::new();
    walk("npccorporations",&read("npccorporations")?,224,None,|d,id,row,_|{
        if u32_at(d,row+220)?&0x100!=0{corps.insert(id,u32_at(d,row+160)?);}Ok(())
    })?;
    let mut agents=BTreeMap::new();
    walk("npccharacters",&read("npccharacters")?,136,None,|d,id,row,a|{
        let p=u32_at(d,row+128)?;if p&1==0{return Ok(());}
        let corp=u32_at(d,row+80)?;let station=if p&0x100!=0{Some(u32_at(d,row+112)?)}else{None};
        let sys=station.and_then(|v|stations.get(&v)).map(u32::to_string).unwrap_or_default();
        let base=row+8;let story=opt_list(d,base,u32_at(d,base+24)?,1,0,&a)?;
        agents.insert(id,format!("{id}\t{}\t{}\t{}\t{corp}\t{}\t{}\t{sys}\t{}\t{story}",u32_at(d,base+16)?,u32_at(d,base+8)?,u32_at(d,base+12)?,lookup_id(&corps,corp),station.map(|s|s.to_string()).unwrap_or_default(),u8::from(bool_at(d,base+20)?)));Ok(())
    })?;
    let mut schoolmap=BTreeMap::new();
    // schoolmap keys are row indices. Preserve the last row by key.
    let mut map_rows=BTreeMap::new();
    walk("schoolmap",&read("schoolmap")?,12,None,|d,id,row,_|{map_rows.insert(id,(u32_at(d,row+4)?,u32_at(d,row+8)?));Ok(())})?;
    for(sid,sys) in map_rows.into_values(){schoolmap.insert(sid,sys);}
    let mut schools=BTreeMap::new();
    walk("schools",&read("schools")?,64,None,|d,id,row,a|{
        let p=u32_at(d,row+60)?;
        let starter=if p&0x10!=0{u8::from(bool_at(d,row+56)?)}else{0};
        schools.insert(id,format!("{id}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{starter}",u32_at(d,row+32)?,u32_at(d,row+48)?,u32_at(d,row+24)?,lookup_id(&schoolmap,id),opt_list(d,row,p,0x20,16,&a)?,opt_list(d,row,p,1,8,&a)?,u32_at(d,row+44)?));Ok(())
    })?;
    let mut races=BTreeMap::new();
    walk("races",&read("races")?,48,None,|d,id,row,a|{
        let p=u32_at(d,row+40)?;
        let skills=if p&8!=0{
            nested(d,row+8,index(d,row+16)?,8,&a,|pos|i32_at(d,pos+4))?.into_iter().map(|(t,l)|format!("{t}={l}")).collect::<Vec<_>>().join(";")
        }else{String::new()};
        races.insert(id,format!("{id}\t{}\t{skills}\t{}",signed_optional(d,row,p,4,36)?,u32_at(d,row+32)?));Ok(())
    })?;
    let mut bloodlines=BTreeMap::new();
    walk("bloodlines",&read("bloodlines")?,48,None,|d,id,row,_|{
        bloodlines.insert(id,format!("{id}\t{}\t{}\t{}",u32_at(d,row+36)?,u32_at(d,row+8)?,u32_at(d,row+28)?));Ok(())
    })?;
    let mut arcs=BTreeMap::new();
    walk("epicarcs",&read("epicarcs")?,56,None,|d,id,row,a|{
        let p=u32_at(d,row+48)?;
        let faction=signed_optional(d,row,p,2,40)?;
        let restart=i32_at(d,row+32)?;let mid=u32_at(d,row+36)?;
        // Integer-key struct dictionary: key at +0, aligned struct at +8,
        // 24-byte payload, total stride 32. Refuse mismatched bucket layout.
        let nodes=nested(d,row+16,index(d,row+24)?,32,&a,|pos|{
            let base=pos+8;let m=u32_at(d,base+16)?;
            Ok((u32_at(d,base+8)?,opt_list(d,base,m,2,0,&a)?,signed_optional(d,base,m,1,12)?))
        })?;
        for (mission,(agent,next,fail)) in nodes{arcs.insert((id,mission),format!("{id}\t{mission}\t{agent}\t{next}\t{fail}\t{restart}\t{faction}\t{mid}"));}
        Ok(())
    })?;
    if agents.is_empty()||schools.is_empty()||races.is_empty()||bloodlines.is_empty(){return Err("Required agent or starter tables empty".into());}
    Ok((vec![
        ("agents/agents.tsv","#agent_id\tagent_type_id\tdivision_id\tlevel\tcorp_id\tfaction_id\tstation_id\tsystem_id\tis_locator\tstoryline_missions",agents.into_values().collect()),
        ("agents/schools.tsv","#school_id\tcorp_id\trace_id\tcareer_id\tsystem_id\tstarting_stations\tcareer_agents\tname_id\tstarter_space",schools.into_values().collect()),
        ("agents/races.tsv","#race_id\tship_type_id\tskills\tname_id",races.into_values().collect()),
        ("agents/bloodlines.tsv","#bloodline_id\trace_id\tcorp_id\tname_id",bloodlines.into_values().collect()),
        ("agents/epic-arcs.tsv","#arc_id\tmission_id\tagent_id\tnext_missions\tfail_mission_id\trestart_minutes\tfaction_id\tname_id",arcs.into_values().collect())
    ],stems.iter().map(|s|((*s).to_owned(),pins[*s].md5.clone())).collect()))
}
// Mission text slots have string keys, unlike the integer-key skill maps.
// Validate the full bucket vector and all referenced key strings.
fn bucket_spans(d:&[u8],slot:usize,stride:usize,a:&Arena<'_>)->Result<(Vec<(usize,usize,usize)>,usize),String>{
    let expected=index(d,slot+8)?;
    if expected>MAX_ARRAY{return Err("Mission dictionary count limit".into());}
    let(p,n)=array(d,slot,8,a,MAX_ARRAY)?;
    let mut spans=Vec::new();let mut count=0usize;
    for b in 0..n{
        let(start,c)=array(d,p+b*8,stride,a,MAX_ARRAY)?;
        count=count.checked_add(c).ok_or("Mission dictionary count overflow")?;
        if c!=0{spans.push((b,start,c));}
    }
    if count!=expected{return Err("Mission dictionary count mismatch".into());}
    spans.sort_unstable_by_key(|s|s.1);
    let mut packed=0;
    for pair in spans.windows(2){
        let end=pair[0].1.checked_add(pair[0].2*stride).ok_or("Mission bucket overflow")?;
        let next=pair[1].1.checked_sub(8).ok_or("Mission bucket offset")?;
        if end>next{return Err("Mission dictionary buckets overlap".into());}
        if (end+7)&!7==next{packed+=1;}
    }
    Ok((spans,packed))
}
fn mission_messages(d:&[u8],slot:usize,a:&Arena<'_>)->Result<BTreeMap<String,u32>,String>{
    let(spans,_)=bucket_spans(d,slot,16,a)?;let mut out=BTreeMap::new();
    for(_,start,n) in spans{for i in 0..n{
        let p=start+i*16;let key=raw_text(d,p,a)?;
        if key.is_empty()||key.len()>1024||key.chars().any(char::is_control)||key.contains([';','=']){return Err("Invalid mission message slot".into());}
        if out.insert(key.to_owned(),u32_at(d,p+8)?).is_some(){return Err("Duplicate mission message slot".into());}
    }}
    Ok(out)
}
// The legacy reader documents both f32 and f64 value layouts. Compare
// physically plausible integer and numeric-string-key candidates. Refuse
// ambiguous values rather than silently selecting a different standing.
fn mission_standings(d:&[u8],slot:usize,a:&Arena<'_>)->Result<String,String>{
    let(_,buckets)=array(d,slot,8,a,MAX_ARRAY)?;
    let mut candidates=Vec::new();
    for (string,double,stride,off) in [(false,false,8,4),(false,true,16,8),(true,false,16,8),(true,true,16,8)]{
        let result=(||->Result<(usize,BTreeMap<u32,f64>),String>{
            let(spans,packed)=bucket_spans(d,slot,stride,a)?;let mut map=BTreeMap::new();
            for(b,start,n) in spans{for i in 0..n{
                let p=start+i*stride;
                let key=if string{raw_text(d,p,a)?.parse::<u32>().map_err(|_|"Invalid standing faction key")?}else{
                    let k=u32_at(d,p)?;if buckets==0||k as usize%buckets!=b{return Err("Standing bucket mismatch".into());}k
                };
                let v=if double{finite(f64::from_bits(u64_at(d,p+off)?))?}else{f32_at(d,p+off)?};
                if v!=0.0&&v.abs()<1e-300||v.abs()>1e300||map.insert(key,v).is_some(){return Err("Invalid standing value".into());}
            }}
            Ok((packed,map))
        })();
        if let Ok(c)=result{candidates.push(c);}
    }
    let score=candidates.iter().map(|c|c.0).max().ok_or("No supported standing dictionary layout")?;
    let mut best=candidates.into_iter().filter(|c|c.0==score);
    let (_,map)=best.next().ok_or("Missing standing candidate")?;
    if best.any(|(_,other)|other!=map){return Err("Ambiguous mission standing dictionary layout".into());}
    Ok(map.into_iter().map(|(k,v)|format!("{k}={v}")).collect::<Vec<_>>().join(";"))
}
fn mission_chain(title:&str)->(String,String,String){
    // Equivalent of the legacy "(k of n)" title grammar without a regex
    // dependency. Preserve the first matching parenthesis and spaced dash.
    for (at,_) in title.match_indices('('){
        let Some(end)=title[at+1..].find(')')else{continue;};
        let inner=&title[at+1..at+1+end];let parts=inner.split_whitespace().collect::<Vec<_>>();
        if parts.len()!=3||parts[1]!="of"||!parts[0].bytes().all(|b|b.is_ascii_digit())||!parts[2].bytes().all(|b|b.is_ascii_digit()){continue;}
        let (Ok(k),Ok(n))=(parts[0].parse::<u32>(),parts[2].parse::<u32>())else{continue;};
        let head=&title[..at];
        let split=head.char_indices().find(|(i,c)|matches!(c,'-'|'–')&&head[..*i].chars().next_back().is_some_and(char::is_whitespace)).map(|(i,_)|i).unwrap_or(head.len());
        let key=head[..split].split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        if key.is_empty(){break;}
        return(key,k.to_string(),n.to_string())
    }
    (String::new(),String::new(),String::new())
}
// Pinned dungeon layout: findings/pyd-schemas.tsv (3720952 uses the
// reference layout). The legacy decoder establishes integer room keys;
// objects and entities also carry repeated IDs. Do not infer unknown layouts.
fn tag_list(d:&[u8],slot:usize,a:&Arena<'_>)->Result<String,String>{
    let(p,n)=array(d,slot,8,a,MAX_ARRAY)?;
    let mut tags=Vec::with_capacity(n);
    for i in 0..n{tags.push(clean(raw_text(d,p+i*8,a)?));}
    Ok(tags.join(","))
}
fn dungeon_dict(d:&[u8],slot:usize,stride:usize,a:&Arena<'_>)->Result<BTreeMap<u32,usize>,String>{
    // The records are eight-byte aligned; integer key at +0, struct at +8.
    // Reject overlapping bucket arrays before exposing borrowed record offsets.
    bucket_spans(d,slot,stride,a)?;
    nested(d,slot,index(d,slot+8)?,stride,a,|pos|Ok(pos+8))
}
fn dungeon_guard(d:&[u8],object:usize,mask:u32)->Result<[String;10],String>{
    if mask&8==0{return Ok(["".into(),"".into(),"0".into(),"0".into(),"".into(),"".into(),"0".into(),"0".into(),"".into(),"".into()]);}
    let g=object+64;
    Ok([i32_at(d,g+20)?.to_string(),i32_at(d,g+16)?.to_string(),u8::from(bool_at(d,g+30)?).to_string(),u8::from(bool_at(d,g+31)?).to_string(),
        i32_at(d,g+8)?.to_string(),i32_at(d,g+4)?.to_string(),u8::from(bool_at(d,g+29)?).to_string(),u8::from(bool_at(d,g+28)?).to_string(),
        f32_at(d,g)?.to_string(),f32_at(d,g+24)?.to_string()])
}
fn dungeon_row_push(rows:&mut Vec<String>,row:String,budget:&mut usize)->Result<(),String>{
    *budget=budget.checked_add(row.len()+1).ok_or("Dungeon output size overflow")?;
    if *budget>192*1024*1024||rows.len()>=2_000_000||row.contains(['\r','\n']){return Err("Dungeon output limit".into());}
    rows.push(row);Ok(())
}
// Pinned 3720952 component presence fields from findings/pyd-schemas.tsv,
// including the three high-bit corrections from tools/fsd.py.
const NPC_COMPONENTS:&[(&str,usize,u32)]=&[
    ("activate",1808,0x1),
    ("additionalLoot",1808,0x2),
    ("alignmentBasedToll",1808,0x4),
    ("appliedProximityEffects",1808,0x8),
    ("autoLooter",1808,0x10),
    ("autoMoonMiner",1808,0x20),
    ("autoTractorBeam",1808,0x40),
    ("autoWarpScrambler",1808,0x80),
    ("behavior",1808,0x100),
    ("billboard",1808,0x200),
    ("bookmark",1808,0x400),
    ("boombox",1808,0x800),
    ("bountyEscrow",1808,0x1000),
    ("breachPointAsteroid",1808,0x2000),
    ("builtLandingPad",1808,0x4000),
    ("cameraLimitation",1808,0x8000),
    ("cargoBay",1808,0x10000),
    ("companionModel",1808,0x20000),
    ("cynoBeaconGenerator",1808,0x40000),
    ("cynoInhibitor",1808,0x80000),
    ("deathzoneDamageGenerator",1808,0x100000),
    ("deathzoneImmunityGenerator",1808,0x200000),
    ("decay",1808,0x400000),
    ("decloakEmitter",1808,0x800000),
    ("deploy",1808,0x1000000),
    ("deployBlocker",1808,0x2000000),
    ("destinyServerBallClass",1808,0x4000000),
    ("dogmatic",1808,0x8000000),
    ("dungeonFracture",1808,0x10000000),
    ("dynamicEntityName",1808,0x20000000),
    ("enforceCriminalFlag",1808,0x40000000),
    ("entityBounty",1808,0x80000000),
    ("entityStandings",1812,0x1),
    ("entosisCommandNode",1812,0x2),
    ("entosisLootTarget",1812,0x4),
    ("entosisSovereigntyHub",1812,0x8),
    ("essBracket",1812,0x10),
    ("essLink",1812,0x20),
    ("essRegistration",1812,0x40),
    ("fighterSquadron",1812,0x80),
    ("filamentSpoolup",1812,0x100),
    ("fitModulesByOwner",1812,0x200),
    ("fitting",1812,0x400),
    ("fwCapturePoint",1812,0x800),
    ("fwObjective",1812,0x1000),
    ("fwScoreboard",1812,0x2000),
    ("genericMultiEffect",1812,0x4000),
    ("hackingSecurityState",1812,0x8000),
    ("hostileBaiter",1812,0x10000),
    ("ignoreFittingRestrictions",1812,0x20000),
    ("itemTrader",1812,0x40000),
    ("jumpPolarization",1812,0x80000),
    ("linkWithShip",1812,0x100000),
    ("mercenaryDen",1812,0x200000),
    ("microJumpDriver",1812,0x400000),
    ("mineable",1812,0x800000),
    ("npcWarpBeacon",1812,0x1000000),
    ("npcpilot",1812,0x2000000),
    ("orbitalSkyhook",1812,0x4000000),
    ("phaseStabilizer",1812,0x8000000),
    ("phaseable",1812,0x10000000),
    ("physics",1812,0x20000000),
    ("pilotPresenceTracker",1812,0x40000000),
    ("proximityDisplacement",1812,0x80000000),
    ("proximityLock",1816,0x1),
    ("proximityNotifier",1816,0x2),
    ("proximityPersistAnchoredContainers",1816,0x4),
    ("proximitySensor",1816,0x8),
    ("proximityTrap",1816,0x10),
    ("pvpMatchResult",1816,0x20),
    ("reactiveSpawnComponent",1816,0x40),
    ("reinforce",1816,0x80),
    ("reorientor",1816,0x100),
    ("roomCaptureProximityTrigger",1816,0x200),
    ("scanBlocker",1816,0x400),
    ("scoop",1816,0x800),
    ("shipGroup",1816,0x1000),
    ("shipcasterLauncher",1816,0x2000),
    ("siphon",1816,0x4000),
    ("skybox",1816,0x8000),
    ("skyhookReagentSilo",1816,0x10000),
    ("sofOwnerMapper",1816,0x20000),
    ("sovHub",1816,0x40000),
    ("standingsRestrictionList",1816,0x80000),
    ("starterShipcaster",1816,0x100000),
    ("stellarHarvester",1816,0x200000),
    ("storeSlimItemFieldInItemSettings",1816,0x400000),
    ("structureJumpBridge",1816,0x800000),
    ("systemDbuffEmitter",1816,0x1000000),
    ("systemWideEffects",1816,0x2000000),
    ("targeting",1816,0x4000000),
    ("towGameGoalpost",1816,0x8000000),
    ("towGameObjective",1816,0x10000000),
    ("towGameOperator",1816,0x20000000),
    ("turboShield",1816,0x40000000),
    ("underConstruction",1816,0x80000000),
    ("visualProximityEffect",1820,0x1),
    ("warpDisruption",1820,0x2),
];
fn component_names(d:&[u8],row:usize)->Result<Vec<&'static str>,String>{
    let mut out=Vec::new();
    for &(name,off,bit) in NPC_COMPONENTS{if u32_at(d,row+off)?&bit!=0{out.push(name);}}
    Ok(out)
}
fn npc_spawn_fields(d:&[u8],base:usize,root:bool)->Result<[String;4],String>{
    let p=u32_at(d,base+if root{140}else{16})?;
    if root{Ok([signed_optional(d,base,p,0x100,120)?,signed_optional(d,base,p,4,84)?,signed_optional(d,base,p,0x10,108)?,signed_optional(d,base,p,1,68)?])}
    else{Ok([i32_at(d,base+12)?.to_string(),signed_optional(d,base,p,1,4)?,signed_optional(d,base,p,2,8)?,i32_at(d,base)?.to_string()])}
}
// Numeric dictionary keys can be stored as integer keys or numeric strings.
// Compare plausible packed candidates, refusing ambiguous semantic results.
fn numeric_dict<T:PartialEq>(d:&[u8],slot:usize,int_stride:usize,int_off:usize,str_stride:usize,str_off:usize,a:&Arena<'_>,mut value:impl FnMut(usize)->Result<T,String>)->Result<BTreeMap<i32,T>,String>{
    let(_,nb)=array(d,slot,8,a,MAX_ARRAY)?;
    let mut candidates=Vec::new();let mut rejected=Vec::new();
    for (string,stride,off) in [(false,int_stride,int_off),(true,str_stride,str_off)]{
        let result=(||->Result<(usize,BTreeMap<i32,T>),String>{
            let(spans,packed)=bucket_spans(d,slot,stride,a)?;
            let mut out=BTreeMap::new();
            for(b,start,n) in spans{for i in 0..n{
                let pos=start+i*stride;
                let key=if string{raw_text(d,pos,a)?.parse::<i32>().map_err(|_|"Invalid numeric dictionary key")?}
                    else{let k=u32_at(d,pos)?;if nb==0||k as usize%nb!=b{return Err("Numeric dictionary bucket mismatch".into());}k as i32};
                if out.insert(key,value(pos+off).map_err(|e|format!("value for key={key} at {}: {e}",pos+off))?).is_some(){return Err("Duplicate numeric dictionary key".into());}
            }}
            Ok((packed,out))
        })();
        match result{Ok(candidate)=>candidates.push(candidate),Err(e)=>rejected.push(format!("{}-key stride={stride} offset={off}: {e}",if string{"string"}else{"integer"}))}
    }
    let score=candidates.iter().map(|c|c.0).max().ok_or_else(||format!("Unsupported numeric dictionary layout ({})",rejected.join("; ")))?;
    let mut best=candidates.into_iter().filter(|c|c.0==score);
    let(_,map)=best.next().ok_or("Missing numeric dictionary candidate")?;
    if best.any(|(_,other)|other!=map){return Err("Ambiguous numeric dictionary layout".into());}
    Ok(map)
}
// Bounty owner multipliers follow the legacy cFSD numeric dictionary
// decoder: test both numeric key layouts and f32/f64 value widths. Reject
// non-finite/denormal doubles, choose the best packing, then prefer the
// reference schema's f64 when the width is otherwise indistinguishable.
fn bounty_multipliers(d:&[u8],slot:usize,a:&Arena<'_>)->Result<BTreeMap<i32,f64>,String>{
    let(_,nb)=array(d,slot,8,a,MAX_ARRAY)?;
    let mut candidates=Vec::new();
    for (string,double,stride,off) in [(false,true,16,8),(false,false,8,4),(true,true,16,8),(true,false,16,8)]{
        let result=(||->Result<(usize,BTreeMap<i32,f64>),String>{
            let(spans,packed)=bucket_spans(d,slot,stride,a)?;
            let mut out=BTreeMap::new();
            for(b,start,n) in spans{for i in 0..n{
                let pos=start+i*stride;
                let key=if string{raw_text(d,pos,a)?.parse::<i32>().map_err(|_|"Invalid bounty owner key")?}
                    else{let k=u32_at(d,pos)?;if nb==0||k as usize%nb!=b{return Err("Bounty owner bucket mismatch".into());}k as i32};
                let v=if double{finite(f64::from_bits(u64_at(d,pos+off)?))?}else{f32_at(d,pos+off)?};
                if double&&v!=0.0&&(v.abs()<1e-300||v.abs()>1e300){return Err("Implausible bounty multiplier double".into());}
                if out.insert(key,v).is_some(){return Err("Duplicate bounty owner".into());}
            }}
            Ok((packed,out))
        })();
        if let Ok((packed,map))=result{candidates.push((packed,string,double,map));}
    }
    candidates.sort_by_key(|c|(c.0,c.1,c.2));
    candidates.pop().map(|c|c.3).ok_or("Unsupported bounty multiplier layout".into())
}
fn bounty_rows(client:&Path,read:impl Fn(&str)->Result<Vec<u8>,String>,multipliers:BTreeMap<u32,BTreeMap<i32,f64>>)->Result<Vec<String>,String>{
    let _=client;
    let mut groups=BTreeMap::new();
    walk("groups",&read("groups")?,32,Some(8),|d,id,r,_|{groups.insert(id,u32_at(d,r+4)?);Ok(())})?;
    let mut entity=BTreeSet::new();let mut wanted=BTreeSet::new();
    walk("types",&read("types")?,152,Some(128),|d,id,r,_|{
        match groups.get(&u32_at(d,r+84)?).copied(){
            Some(11)=>{entity.insert(id);wanted.insert(id);},
            _=>{if multipliers.contains_key(&id){wanted.insert(id);}}
        }Ok(())
    })?;
    let mut values=BTreeMap::new();
    walk("typedogma",&read("typedogma")?,24,None,|d,id,r,a|{
        if !wanted.contains(&id){return Ok(());}
        let(p,n)=array(d,r+8,16,&a,MAX_ARRAY)?;
        for i in 0..n{
            let at=p+i*16;
            if u32_at(d,at+8)?==481&&values.insert(id,finite(f64::from_bits(u64_at(d,at)?))?).is_some(){return Err("Duplicate bounty attribute".into());}
        }Ok(())
    })?;
    entity.extend(multipliers.keys().copied());
    let mut rows=Vec::new();
    for id in entity{
        let bounty=values.get(&id).copied().unwrap_or(0.0);
        let m=multipliers.get(&id);
        if bounty>0.0||m.is_some_and(|v|!v.is_empty()){
            let encoded=m.map(|m|m.iter().map(|(k,v)|format!("{k}={v}")).collect::<Vec<_>>().join(";")).unwrap_or_default();
            rows.push(format!("{id}\t{bounty}\t{encoded}"));
        }
    }Ok(rows)
}
// Pure rules ported from the existing content_npc.py R1/R2 projection.
#[derive(Default)]
struct NpcType{group:u32,faction:Option<u32>,graphic:Option<u32>,wreck:Option<u32>,price:f64,published:bool,meta:Option<u32>,mid:u32,name:String,attrs:BTreeMap<u32,f64>,effects:Vec<u32>}
struct NpcFaction{corp:Option<u32>,militia:Option<u32>,system:i32,races:String,mid:u32,name:String}
struct NpcMember<'a>{id:u32,t:&'a NpcType,faction:u32,src:&'static str,context:&'a str,key:&'static str,cls:&'a str,needs:Vec<&'static str>}
#[derive(Default)]
struct NpcProfile{groups:Vec<u32>,wrecks:BTreeMap<String,u32>,damage:Vec<f64>,ammo:BTreeMap<u32,u32>,tank:String,tags:Vec<u32>,base:String,elite:String,commander:String,stems:Vec<String>,officers:Vec<String>,sof:String,missile:BTreeMap<u32,u32>}
const NPC_DAMAGE:[u32;4]=[114,116,117,118];
fn npc_key(s:&str)->String{s.split(' ').next().unwrap_or("").replace('\'',"").to_lowercase()}
fn npc_prefix(s:&str)->&str{s.rsplit_once(' ').map(|(p,_)|p).unwrap_or("")}
fn npc_group(s:&str)->Option<(&str,&'static str,&str)>{
    for context in ["Asteroid","Deadspace","Mission","Ghost Sites","Roaming","Incursion","Insurgency"]{
        let Some(rest)=s.strip_prefix(context).and_then(|s|s.strip_prefix(' '))else{continue;};
        for(token,key) in [("Angel Cartel","angel"),("Blood Raiders","blood"),("Blood Raider","blood"),("Guristas","guristas"),("Sansha's Nation","sanshas"),("Sanshas Nation","sanshas"),("Sansha's","sanshas"),("Sanshas","sanshas"),("Serpentis","serpentis"),("Rogue Drones","rogue"),("Rogue Drone","rogue"),("Mordu's Legion","mordus"),("Mordus Legion","mordus"),("Mordu's","mordus"),("Mordus","mordus")]{
            if let Some(cls)=rest.strip_prefix(token).and_then(|s|s.strip_prefix(' ')){if !cls.is_empty(){return Some((context,key,cls));}}
        }
    }None
}
fn npc_size(cls:&str)->Option<u32>{match cls.split(' ').next_back()?.to_ascii_lowercase().as_str(){"frigate"|"destroyer"=>Some(1),"cruiser"|"battlecruiser"=>Some(2),"battleship"=>Some(3),_=>None}}
fn npc_attr(t:&NpcType,id:u32)->f64{t.attrs.get(&id).copied().unwrap_or(0.0)}
fn npc_needs(t:&NpcType)->Vec<&'static str>{
    let mut out=Vec::new();
    for (name,ids) in [
        ("TURRET",&[10,6995][..]),("MISSILE",&[569][..]),("SCRAM",&[563,6745,6744,5928,39,3713][..]),
        ("WEB",&[575,6743,3714][..]),("EWAR",&[1879,6754,1878,6755,6695,6757,3710,1752,4656,6846,6747,6746][..]),
        ("NEUT",&[6691,6756,6882,6187][..]),("SELF_REP",&[2192,2193,2194,876,5371,6990,2195,2196,2197,878,5370,6884][..]),
        ("REMOTE_REP",&[6741,6742,3852,3855,6165,6687,4686,4689][..])]{
        if t.effects.iter().any(|e|ids.contains(e))||(name=="MISSILE"&&npc_attr(t,507)>0.0){out.push(name);}
    }out
}
fn npc_role(needs:&[&str])->&'static str{if needs.contains(&"REMOTE_REP"){"LOGISTIC"}else if needs.contains(&"SCRAM")||needs.contains(&"WEB"){"TACKLER"}else if needs.contains(&"EWAR")||needs.contains(&"NEUT"){"EWAR"}else{"DPS"}}
fn npc_mode<T:Ord>(values:impl IntoIterator<Item=T>)->Option<T>{let mut c=BTreeMap::new();for v in values{*c.entry(v).or_insert(0usize)+=1;}let mut best=None;let mut count=0;for(v,n)in c{if n>count{count=n;best=Some(v);}}best}
fn npc_median(xs:&[f64])->f64{let mut x=xs.to_vec();x.sort_by(f64::total_cmp);x.get(x.len()/2).copied().unwrap_or(0.0)}
fn npc_prefixes(members:&[&NpcMember<'_>],key:&str)->(String,String){
    let mut bounty=BTreeMap::<String,Vec<f64>>::new();let mut seen=Vec::new();
    for n in members{let p=npc_prefix(&n.t.name);if !p.is_empty(){if !bounty.contains_key(p){seen.push(p.to_owned());}bounty.entry(p.into()).or_default().push(npc_attr(n.t,481));}}
    let base=seen.iter().filter(|p|npc_key(p)==key).min_by_key(|p|p.chars().count()).cloned().or_else(||bounty.iter().min_by(|(a,x),(b,y)|x.iter().copied().min_by(f64::total_cmp).unwrap_or(0.0).total_cmp(&y.iter().copied().min_by(f64::total_cmp).unwrap_or(0.0)).then(a.cmp(b))).map(|(p,_)|p.clone()));
    let Some(base)=base else{return (String::new(),String::new());};
    let floor=npc_median(&bounty[&base]);
    let elite=bounty.iter().filter(|(p,x)|*p!=&base&&npc_median(x)>floor).max_by(|(a,x),(b,y)|x.len().cmp(&y.len()).then_with(||npc_median(y).total_cmp(&npc_median(x))).then(a.cmp(b))).map(|(p,_)|p.clone()).unwrap_or_default();(base,elite)
}
fn npc_deadspace(members:impl Iterator<Item=String>)->String{
    let mut counts=BTreeMap::<String,(usize,usize)>::new();
    for name in members{let mut words=name.split(' ').collect::<Vec<_>>();words.pop();let first=words.first().copied();for w in words.into_iter().collect::<BTreeSet<_>>(){counts.entry(w.into()).or_default().0+=1;}if let Some(w)=first{counts.entry(w.into()).or_default().1+=1;}}
    let mut best=String::new();let mut score=(0,0);for(w,n)in counts{if n>score{best=w;score=n;}}best
}
fn npc_join<T:ToString>(values:impl IntoIterator<Item=T>)->String{values.into_iter().map(|v|v.to_string()).collect::<Vec<_>>().join(",")}
fn npc_map<K:ToString,V:ToString>(m:&BTreeMap<K,V>)->String{m.iter().map(|(k,v)|format!("{}={}",k.to_string(),v.to_string())).collect::<Vec<_>>().join(";")}
fn npc_profile(members:&[&NpcMember<'_>],types:&BTreeMap<u32,NpcType>,groups:&BTreeMap<u32,(u32,String)>,graphics:&BTreeMap<u32,String>,tags:&[(f64,u32,String)],charges:&[(u32,u32,u32,[f64;4],f64)])->NpcProfile{
    let mut p=NpcProfile::default();if members.is_empty(){return p;}
    let key=members[0].key;
    let frigs=members.iter().copied().filter(|n|n.context=="Asteroid"&&n.cls.eq_ignore_ascii_case("frigate")).collect::<Vec<_>>();
    (p.base,p.elite)=npc_prefixes(&frigs,key);
    let commanders=members.iter().filter(|n|n.context=="Asteroid"&&n.cls.eq_ignore_ascii_case("commander frigate")).map(|n|npc_prefix(&n.t.name)).filter(|s|!s.is_empty()).collect::<Vec<_>>();
    p.commander=npc_mode(commanders.iter().copied().filter(|s|s.split(' ').any(|w|npc_key(w)==key))).or_else(||npc_mode(commanders)).unwrap_or("").to_owned();
    p.stems=["frigate","destroyer","cruiser","battlecruiser","battleship"].iter().map(|cls|npc_deadspace(members.iter().filter(|n|n.context=="Deadspace"&&n.cls.eq_ignore_ascii_case(cls)).map(|n|n.t.name.clone()))).collect();
    if p.stems.iter().all(String::is_empty){p.stems.clear();}
    for n in members{if n.context=="Asteroid"&&n.cls.starts_with("Officer")&&!n.t.name.is_empty(){let first=n.t.name.split(' ').next().unwrap_or("").to_owned();if !p.officers.contains(&first){p.officers.push(first);}}}
    p.groups=members.iter().map(|n|n.t.group).collect::<BTreeSet<_>>().into_iter().collect();
    for cls in members.iter().map(|n|n.cls).collect::<BTreeSet<_>>(){if let Some(w)=npc_mode(members.iter().filter(|n|n.cls==cls).filter_map(|n|n.t.wreck)){p.wrecks.insert(cls.into(),w);}}
    let mut damage=[0.0;4];let mut count=0usize;let mut shield=0;let mut armor=0;
    let mut ammo=BTreeMap::<u32,Vec<u32>>::new();let mut missile=BTreeMap::<u32,Vec<u32>>::new();
    for n in members{
        if n.t.effects.iter().any(|e|[2192,2193,2194,876,5371,6990].contains(e)){shield+=1;}
        if n.t.effects.iter().any(|e|[2195,2196,2197,878,5370,6884].contains(e)){armor+=1;}
        let v=NPC_DAMAGE.map(|a|npc_attr(n.t,a));
        if n.needs.contains(&"TURRET"){let mult=npc_attr(n.t,64);let mult=if mult==0.0{1.0}else{mult};let w=v.map(|x|x*mult);let sum=w.iter().sum::<f64>();if sum>0.0{for i in 0..4{damage[i]+=w[i]/sum;}count+=1;}}
        if n.context!="Asteroid"{continue;}
        let Some(size)=npc_size(n.cls)else{continue;};
        if n.needs.contains(&"TURRET"){
            let norm=v.iter().map(|x|x*x).sum::<f64>().sqrt();let mut best=None;
            if norm!=0.0{for &(_,group,sz,cv,nc) in charges{if sz!=size||nc==0.0{continue;}let cos=v.iter().zip(cv).map(|(x,y)|x*y).sum::<f64>()/(norm*nc);if best.is_none_or(|(old,_)|cos>old){best=Some((cos,group));}}}
            if let Some((_,g))=best{ammo.entry(size).or_default().push(g);}
        }
        if n.needs.contains(&"MISSILE"){let m=npc_attr(n.t,507);if m>0.0{if let Some(t)=types.get(&(m as u32)){if groups.get(&t.group).is_some_and(|g|g.0==8){missile.entry(size).or_default().push(t.group);}}}}
    }
    if count>0{p.damage=damage.iter().map(|x|((x/count as f64)*10000.0).round_ties_even()/10000.0).collect();}
    p.tank=if shield>armor{"shield"}else if armor>0{"armor"}else{""}.into();
    p.ammo=ammo.into_iter().filter_map(|(s,v)|npc_mode(v).map(|g|(s,g))).collect();
    p.missile=missile.into_iter().filter_map(|(s,v)|npc_mode(v).map(|g|(s,g))).collect();
    if !p.base.is_empty(){let a=format!("{} ",p.base);let b=format!("{} ",p.base.replace("'s",""));p.tags=tags.iter().filter(|(_,_,name)|name.starts_with(&a)||name.starts_with(&b)).map(|(_,id,_)|*id).collect();}
    p.sof=npc_mode(members.iter().filter_map(|n|n.t.graphic.and_then(|id|graphics.get(&id))).filter(|s|!s.is_empty()).cloned()).unwrap_or_default();p
}
fn npc_optional(d:&[u8],r:usize,p:u32,bit:u32,off:usize)->Result<Option<u32>,String>{if p&bit!=0{Ok(Some(u32_at(d,r+off)?))}else{Ok(None)}}
fn npc_profile_rows(client:&Path,read:impl Fn(&str)->Result<Vec<u8>,String>,corp_factions:&BTreeMap<u32,Option<u32>>,component_owners:&BTreeMap<u32,u32>,component_ids:&BTreeSet<u32>)->Result<(Vec<String>,Vec<String>,String),String>{
    let mut mids=BTreeSet::new();let mut groups=BTreeMap::new();let mut factions=BTreeMap::new();let mut types=BTreeMap::new();let mut graphics=BTreeMap::new();
    walk("groups",&read("groups")?,32,Some(8),|d,id,r,_|{let mid=u32_at(d,r+12)?;mids.insert(mid);groups.insert(id,(u32_at(d,r+4)?,mid));Ok(())})?;
    walk("factions",&read("factions")?,80,None,|d,id,r,a|{let p=u32_at(d,r+72)?;let mid=u32_at(d,r+48)?;mids.insert(mid);factions.insert(id,NpcFaction{corp:npc_optional(d,r,p,1,32)?,militia:npc_optional(d,r,p,0x10,44)?,system:i32_at(d,r+64)?,races:id_list(d,r+24,&a)?,mid,name:String::new()});Ok(())})?;
    let(group_names,_,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let groups=groups.into_iter().map(|(id,(cat,mid))|(id,(cat,group_names.get(&mid).map(|s|clean(s)).unwrap_or_default()))).collect::<BTreeMap<_,_>>();
    walk("types",&read("types")?,152,Some(128),|d,id,r,_|{
        let group=u32_at(d,r+84)?;let cat=groups.get(&group);
        if !cat.is_some_and(|(c,n)|*c==11||*c==8||n=="Criminal Tags")&&!component_ids.contains(&id){return Ok(());}
        let p=u32_at(d,r+148)?;let mid=u32_at(d,r+132)?;
        if !cat.is_some_and(|g|g.0==8){mids.insert(mid);}
        types.insert(id,NpcType{group,faction:npc_optional(d,r,p,0x20,72)?,graphic:npc_optional(d,r,p,0x40,80)?,wreck:npc_optional(d,r,p,0x1000000,140)?,price:if p&1!=0{finite(f64::from_bits(u64_at(d,r+8)?))?}else{0.0},published:p&0x8000!=0&&bool_at(d,r+145)?,meta:npc_optional(d,r,p,0x1000,100)?,mid,..NpcType::default()});Ok(())
    })?;
    let(names,md5,_)=super::semantic_localization::selected_messages(client,&mids)?;
    for f in factions.values_mut(){f.name=names.get(&f.mid).map(|s|clean(s)).unwrap_or_default();}
    for t in types.values_mut(){if !groups.get(&t.group).is_some_and(|g|g.0==8){t.name=names.get(&t.mid).map(|s|clean(s)).unwrap_or_default();}}
    let wanted=types.values().filter_map(|t|t.graphic).collect::<BTreeSet<_>>();
    walk("graphicids",&read("graphicids")?,160,None,|d,id,r,a|{if wanted.contains(&id)&&u32_at(d,r+156)?&0x200!=0{graphics.insert(id,optional_text(d,r+64,&a)?);}Ok(())})?;
    let attrs=[9,265,263,247,481,64,114,116,117,118,128,507];let mut count=0usize;
    walk("typedogma",&read("typedogma")?,24,None,|d,id,r,a|{
        let Some(t)=types.get_mut(&id)else{return Ok(());};if !groups.get(&t.group).is_some_and(|g|g.0==8||g.0==11){return Ok(());}
        let(p,n)=array(d,r+8,16,&a,MAX_ARRAY)?;
        for i in 0..n{let at=p+i*16;let key=u32_at(d,at+8)?;if attrs.contains(&key){let v=finite(f64::from_bits(u64_at(d,at)?))?;if t.attrs.insert(key,v).is_some(){return Err("Duplicate NPC profile attribute".into());}}}
        let(p,n)=array(d,r+16,8,&a,MAX_ARRAY)?;count=count.checked_add(n).ok_or("NPC effect count overflow")?;if count>2_000_000{return Err("NPC effect budget exceeded".into());}
        for i in 0..n{t.effects.push(u32_at(d,p+i*8)?);}t.effects.sort_unstable();Ok(())
    })?;
    let mut keys=BTreeMap::new();for(&id,f)in &factions{keys.entry(npc_key(&f.name)).or_insert(id);}
    let mut owners=BTreeMap::new();for(&id,&owner)in component_owners{if !corp_factions.contains_key(&owner){continue;}if let Some(t)=types.get(&id){if let Some(rest)=t.name.strip_prefix("Zarzakh "){if let Some((word,suffix))=rest.split_once(' '){if suffix.ends_with("Roaming Spawner")&&suffix.len()>"Roaming Spawner".len(){owners.entry(npc_key(word)).or_insert(owner);}}}}}
    let mut charges=Vec::new();let mut tags=Vec::new();let mut members=Vec::new();
    for(&id,t)in &types{
        let Some((cat,name))=groups.get(&t.group)else{continue;};
        if name=="Criminal Tags"&&t.price>0.0{tags.push((t.price,id,t.name.clone()));}
        if *cat==8&&t.published&&t.meta.is_none_or(|x|x==1)&&t.attrs.contains_key(&128){let v=NPC_DAMAGE.map(|a|npc_attr(t,a));charges.push((id,t.group,npc_attr(t,128) as u32,v,v.iter().map(|x|x*x).sum::<f64>().sqrt()));}
        if *cat!=11{continue;}
        let Some((context,key,cls))=npc_group(name)else{continue;};
        let direct=t.faction.and_then(|id|if factions.contains_key(&id){Some(id)}else{corp_factions.get(&id).copied().flatten().filter(|f|factions.contains_key(f))});
        let (fid,src)=if let Some(fid)=direct{(fid,"type")}else if let Some(&fid)=keys.get(key){(fid,"group")}else{continue;};
        members.push(NpcMember{id,t,faction:fid,src,context,key,cls,needs:npc_needs(t)});
    }
    tags.sort_by(|a,b|a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut by=BTreeMap::<&str,Vec<&NpcMember<'_>>>::new();for n in &members{by.entry(n.key).or_default().push(n);}
    let mut profiles=BTreeMap::new();for(key,&fid)in &keys{if let Some(m)=by.get(key.as_str()){profiles.insert(fid,npc_profile(m,&types,&groups,&graphics,&tags,&charges));}}
    let mut fac_rows=Vec::new();let empty=NpcProfile::default();
    for(&id,f)in &factions{
        let Some(corp)=f.corp else{continue;};let profile=profiles.get(&id);let p=profile.unwrap_or(&empty);let owner=profile.map(|_|owners.get(&npc_key(&f.name)).copied().unwrap_or(corp));
        fac_rows.push([id.to_string(),corp.to_string(),f.militia.map(|v|v.to_string()).unwrap_or_default(),f.system.to_string(),f.races.clone(),owner.map(|v|v.to_string()).unwrap_or_default(),npc_join(&p.groups),npc_map(&p.wrecks),npc_join(&p.damage),npc_map(&p.ammo),p.tank.clone(),npc_join(&p.tags),p.base.clone(),p.elite.clone(),p.commander.clone(),p.stems.join(","),p.officers.join(","),p.sof.clone(),f.name.clone(),npc_map(&p.missile)].join("\t"));
    }
    let mut aliases=BTreeMap::new();let mut type_rows=Vec::new();
    for n in &members{
        let key=(n.t.group,[481,9,265,263,247].map(|id|n.t.attrs.get(&id).map(|v|if *v==0.0{0}else{v.to_bits()})),n.t.effects.clone());
        let alias=if let Some(&first)=aliases.get(&key){u32::to_string(&first)}else{aliases.insert(key,n.id);String::new()};
        let p=keys.get(n.key).and_then(|f|profiles.get(f));
        let tier=if n.cls.starts_with("Officer"){"officer"}else if n.cls.starts_with("Commander"){"commander"}else if n.context=="Deadspace"{"deadspace"}else if p.is_some_and(|p|!p.elite.is_empty()&&npc_prefix(&n.t.name)==p.elite){"elite"}else{"base"};
        type_rows.push([n.id.to_string(),n.t.group.to_string(),n.faction.to_string(),n.src.into(),n.context.into(),n.cls.into(),tier.into(),alias,n.needs.join(","),npc_role(&n.needs).into()].join("\t"));
    }
    if fac_rows.is_empty()||type_rows.is_empty(){return Err("Missing NPC faction or combat rows".into());}Ok((fac_rows,type_rows,md5))
}
// Existing content_npc_regions.py R3 rules. Counters are ordered to
// preserve deterministic ties. No station DB dependency for regional rules:
// the reference uses classic solar-system content for station owners.
type NpcRegions=BTreeMap<u32,(Option<u32>,Vec<u32>)>;
type NpcSystems=BTreeMap<u32,(u32,Option<u32>,Vec<u32>)>;
type NpcStationVotes=BTreeMap<u32,BTreeMap<u32,usize>>;
type PirateWeights=BTreeMap<u32,BTreeMap<u32,(f64,&'static str)>>;
fn pirate_argmax(c:&BTreeMap<u32,usize>)->Option<u32>{
    let mut best=None;let mut count=0;for(&id,&n)in c{if best.is_none()||n>count{best=Some(id);count=n;}}best
}
fn pirate_home(kills:&[(Option<u32>,Option<u32>)],pirates:&BTreeSet<u32>)->BTreeMap<u32,u32>{
    let mut by_pirate=BTreeMap::<u32,BTreeMap<u32,usize>>::new();
    let mut by_enemy=BTreeMap::<u32,BTreeMap<u32,usize>>::new();
    for &(o,e) in kills{
        let(Some(o),Some(e))=(o,e)else{continue;};if o==e||pirates.contains(&o){continue;}
        let target=if pirates.contains(&e){&mut by_pirate}else{&mut by_enemy};
        *target.entry(o).or_default().entry(e).or_default()+=1;
    }
    let mut home=by_pirate.iter().filter_map(|(&id,c)|pirate_argmax(c).map(|e|(id,e))).collect::<BTreeMap<_,_>>();
    let top=by_enemy.iter().filter_map(|(&id,c)|pirate_argmax(c).map(|e|(id,e))).collect::<BTreeMap<_,_>>();
    for (&o,&e) in &top{if home.contains_key(&o){continue;}
        let allies=home.keys().filter(|a|top.get(a)==Some(&e)).map(|&a|(a,by_enemy[&a][&e])).collect::<BTreeMap<_,_>>();
        if let Some(a)=pirate_argmax(&allies){home.insert(o,home[&a]);}
    }home
}
fn pirate_nearest(systems:&NpcSystems,stations:&NpcStationVotes,pirates:&BTreeSet<u32>)->BTreeMap<u32,BTreeSet<u32>>{
    let mut near=BTreeMap::new();let mut frontier=BTreeMap::new();
    for (&sid,owners) in stations{
        if !systems.contains_key(&sid){continue;}
        let own=owners.keys().filter(|p|pirates.contains(p)).copied().collect::<BTreeSet<_>>();
        if !own.is_empty(){frontier.insert(sid,own);}
    }
    while !frontier.is_empty(){
        near.extend(frontier.iter().map(|(&s,p)|(s,p.clone())));
        let mut next=BTreeMap::<u32,BTreeSet<u32>>::new();
        for(sid,own)in frontier{for &n in &systems[&sid].2{
            if systems.contains_key(&n)&&!near.contains_key(&n){next.entry(n).or_default().extend(&own);}
        }}frontier=next;
    }near
}
fn pirate_share(votes:BTreeMap<u32,f64>,rule:&'static str)->BTreeMap<u32,(f64,&'static str)>{
    let total=votes.values().sum::<f64>();if total==0.0{return BTreeMap::new();}
    votes.into_iter().map(|(id,v)|(id,(v/total,rule))).collect()
}
fn pirate_regions(regions:&NpcRegions,systems:&NpcSystems,stations:&NpcStationVotes,pirates:&BTreeSet<u32>,home:&BTreeMap<u32,u32>,hq:&BTreeMap<u32,u32>)->PirateWeights{
    let mut members=BTreeMap::<u32,Vec<u32>>::new();for (&sid,s) in systems{members.entry(s.0).or_default().push(sid);}
    let mut homes=BTreeMap::<u32,BTreeSet<u32>>::new();
    for(&p,&sid)in hq{if pirates.contains(&p){if let Some(s)=systems.get(&sid){homes.entry(s.0).or_default().insert(p);}}}
    let mut near=None;let mut out=PirateWeights::new();
    for(&rid,(faction,_))in regions{
        let mut weights=BTreeMap::new();let ids=members.get(&rid).map(Vec::as_slice).unwrap_or(&[]);
        if faction.is_none()&&homes.contains_key(&rid){for &p in &homes[&rid]{weights.insert(p,(1.0,"0"));}}
        else if let Some(p)=faction.filter(|p|pirates.contains(p)){weights.insert(p,(1.0,"1"));}
        else{
            let mut owned=BTreeMap::new();
            for sid in ids{if let Some(owners)=stations.get(sid){for (&p,&n) in owners{if pirates.contains(&p){*owned.entry(p).or_insert(0.0)+=n as f64;}}}}
            if faction.is_none()&&!owned.is_empty(){weights=pirate_share(owned,"2");}
            else if let Some(f)=faction{
                let mut votes=BTreeMap::new();for sid in ids{if let Some(&p)=home.get(&systems[sid].1.filter(|v|*v!=0).unwrap_or(*f)){*votes.entry(p).or_insert(0.0)+=1.0;}}
                weights=pirate_share(votes,"3");
            }else{
                let near=near.get_or_insert_with(||pirate_nearest(systems,stations,pirates));
                let mut votes=BTreeMap::new();for sid in ids{if let Some(ps)=near.get(sid){for &p in ps{*votes.entry(p).or_insert(0.0)+=1.0/ps.len() as f64;}}}
                weights=pirate_share(votes,"4");
            }
        }
        if !weights.is_empty(){out.insert(rid,weights);}
    }
    for(&rid,rows)in &out{if rows.values().any(|(_,r)|*r=="0"||*r=="1"){homes.entry(rid).or_default().extend(rows.keys().copied());}}
    for(&rid,rows)in &mut out{
        let neighbours=std::iter::once(&rid).chain(regions[&rid].1.iter());
        for r in neighbours{if let Some(ps)=homes.get(r){for &p in ps{rows.entry(p).or_insert((1.0/3.0,"secondary"));}}}
    }out
}
pub(super) const REGION_OVERRIDE:&str="content/npc/region-pirates.tsv";
pub(super) const REGION_SOURCE:&str="authored:/content/npc/region-pirates.tsv";
pub(super) fn region_override(root:&Path)->Result<(Vec<(u32,u32,f64)>,String),String>{
    let path=rel_path(root,REGION_OVERRIDE)?;
    let mut bytes=Vec::new();File::open(path).map_err(|e|e.to_string())?.take(1_048_577).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len()>1_048_576{return Err("Region overrides exceed limit".into());}
    let hash=super::md5::digest(bytes.as_slice()).map_err(|_|"Region override hash failed")?;
    let text=std::str::from_utf8(&bytes).map_err(|_|"Invalid override encoding")?;
    let mut lines=text.lines().filter(|s|!s.trim().is_empty()&&!s.starts_with('#'));
    if lines.next()!=Some("region_id\tfaction_id\tweight\twhy"){return Err("Invalid region override header".into());}
    let mut rows=Vec::new();
    for line in lines{
        let cols=line.split('\t').collect::<Vec<_>>();
        if cols.len()!=4{eprintln!("Skipping malformed region override");continue;}
        if let(Ok(r),Ok(f),Ok(w))=(cols[0].parse::<u32>(),cols[1].parse::<u32>(),cols[2].parse::<f64>()){
            if w.is_finite()&&w>=0.0{rows.push((r,f,w));continue;}
        }eprintln!("Skipping malformed region override");
    }Ok((rows,hash))
}
fn apply_region_overrides(table:&mut PirateWeights,rows:Vec<(u32,u32,f64)>){
    for(r,f,w)in rows{if w==0.0{if let Some(m)=table.get_mut(&r){m.remove(&f);if m.is_empty(){table.remove(&r);}}}
        else{table.entry(r).or_default().insert(f,(w,"override"));}}
}
fn walk_dungeons(raw:&[u8],mut visit:impl FnMut(&[u8],u32,usize,Arena<'_>)->Result<(),String>)->Result<usize,String>{
    let mut different=0usize;
    let n=walk("dungeons",raw,120,None,|d,id,r,a|{
        if u32_at(d,r+76)?!=id{different+=1;}
        visit(d,id,r,a)
    })?;
    if different!=0{println!("Dungeon dictionary keys used: {different}/{n} redundant record IDs differ (legacy projection uses dictionary keys).");}
    Ok(n)
}
fn npc_region_rows(root:&Path,client:&Path,read:impl Fn(&str)->Result<Vec<u8>,String>,corp_factions:&BTreeMap<u32,Option<u32>>,security:&BTreeMap<u32,f64>)->Result<(RuntimeRows,Vec<(String,String)>),String>{
    let mut factions=BTreeMap::new();let mut hq=BTreeMap::new();
    walk("factions",&read("factions")?,80,None,|d,id,r,_|{
        let p=u32_at(d,r+72)?;factions.insert(id,npc_optional(d,r,p,1,32)?);hq.insert(id,u32_at(d,r+64)?);Ok(())
    })?;
    let mut dungeons=BTreeMap::new();
    walk_dungeons(&read("dungeons")?,|d,id,r,_|{dungeons.insert(id,npc_optional(d,r,u32_at(d,r+112)?,0x80,92)?);Ok(())})?;
    let mut kills=Vec::new();
    walk("missions",&read("missions")?,224,None,|d,_,r,_|{
        let p=u32_at(d,r+216)?;
        if p&0x4000!=0&&u32_at(d,r+160)?&2!=0{
            if let Some(&enemy)=dungeons.get(&u32_at(d,r+144)?){kills.push((npc_optional(d,r,p,0x100,120)?,enemy));}
        }Ok(())
    })?;
    let floor=security.values().copied().min_by(f64::total_cmp).ok_or("Missing corporation security values")?;
    let enemies=kills.iter().filter_map(|&(o,e)|match(o,e){(Some(o),Some(e))if o!=e=>Some(e),_=>None}).collect::<BTreeSet<_>>();
    let pirates=factions.iter().filter_map(|(&f,&corp)|if enemies.contains(&f)&&corp.and_then(|c|security.get(&c)).is_some_and(|s|*s==floor){Some(f)}else{None}).collect::<BTreeSet<_>>();
    if pirates.is_empty(){return Err("No mission-derived pirate factions; check source layout".into());}
    let home=pirate_home(&kills,&pirates);
    let(regions,systems,stations,mut pins)=super::semantic_classic::npc_region_inputs(client,corp_factions)?;
    let mut table=pirate_regions(&regions,&systems,&stations,&pirates,&home,&hq);
    let(overrides,hash)=region_override(root)?;apply_region_overrides(&mut table,overrides);
    pins.push((REGION_SOURCE.into(),hash));
    if table.is_empty()||home.is_empty(){return Err("Missing regional NPC assignments".into());}
    let rows=table.into_iter().flat_map(|(r,m)|m.into_iter().map(move|(f,(w,rule))|format!("{r}\t{f}\t{w}\t{rule}"))).collect();
    let homes=home.into_iter().map(|(f,p)|format!("{f}\t{p}")).collect();
    Ok((vec![("npc/regions.tsv","#region_id\tfaction_id\tweight\trule",rows),("npc/home-pirate.tsv","#faction_id\tpirate_faction_id",homes)],pins))
}
struct LootType{cat:u32,group:u32,meta:Option<u32>,level:Option<u32>,volume:f64,name:String,size:Option<u32>,charge_groups:Vec<u32>}
fn loot_launcher(g:u32)->Option<u32>{match g{507|509=>Some(1),511|510|771=>Some(2),506|508|1245=>Some(3),_=>None}}
fn loot_measure(name:&str,suffix:&str)->Option<u32>{name.split_whitespace().find_map(|w|w.strip_suffix(suffix).and_then(|n|n.parse().ok()))}
fn loot_size(group:u32,name:&str)->Option<u32>{
    let words=name.split_whitespace().collect::<Vec<_>>();
    if words.contains(&"Capital")||(words.contains(&"Heavy")&&group!=71){return Some(0);}
    if group==46{return match loot_measure(name,"MN"){Some(1|5)=>Some(1),Some(10|50)=>Some(2),Some(100|500)=>Some(3),_=>None};}
    if group==329{return loot_measure(name,"mm").and_then(|n|if n<=200{Some(1)}else if n<=800{Some(2)}else if n<=1600{Some(3)}else{None});}
    for w in words{match w{"Micro"|"Small"=>return Some(1),"Medium"=>return Some(2),"Large"|"X-Large"|"Heavy"=>return Some(3),_=>{}}}None
}
fn loot_named_size(group:u32,name:&str)->Option<u32>{loot_launcher(group).or_else(||if name.split_whitespace().any(|w|w=="Heavy"){Some(3)}else{loot_size(group,name).filter(|n|*n!=0)})}
fn loot_capital(group:u32,name:&str)->bool{name.split_whitespace().any(|w|w=="Capital")||(group==329&&loot_measure(name,"mm").is_some_and(|n|n>1600))}
fn loot_equipment(group:u32,name:&str,tank:&str,needs:&BTreeSet<String>)->Vec<(u32,&'static str)>{
    let size=loot_size(group,name);if size==Some(0){return vec![];}
    let mut kinds=Vec::new();
    if group==46{kinds.push(("prop",false));}
    if (tank=="shield"&&[40,38].contains(&group))||(tank=="armor"&&[62,329].contains(&group)){kinds.push(("tank",false));}
    if [("SCRAM",&[52][..]),("WEB",&[65][..]),("NEUT",&[71][..]),("EWAR",&[379,201,208,291][..])].iter().any(|(n,g)|needs.contains(*n)&&g.contains(&group)){kinds.push(("ewar",group!=71));}
    if [60,61].contains(&group)||(tank=="shield"&&[77,295].contains(&group))||(tank=="armor"&&[328,326].contains(&group)){kinds.push(("utility",true));}
    let mut out=Vec::new();for(k,free)in kinds{if let Some(s)=size{out.push((s,k));}else if free{for s in 1..=3{out.push((s,k));}}}out
}
fn loot_map(s:&str)->Result<BTreeMap<u32,u32>,String>{
    s.split(';').filter(|s|!s.is_empty()).map(|s|{let(k,v)=s.split_once('=').ok_or("Invalid derived ammo group")?;Ok((k.parse().map_err(|_|"Invalid ammo size")?,v.parse().map_err(|_|"Invalid ammo group")?))}).collect()
}
fn loot_rows_native(client:&Path,read:impl Fn(&str)->Result<Vec<u8>,String>,factions:&[String],npcs:&[String])->Result<(Vec<String>,String),String>{
    let mut groups=BTreeMap::new();let mut all_tags=BTreeSet::<u32>::new();let mut needs=BTreeMap::<u32,BTreeSet<String>>::new();
    let mut profiles=Vec::new();
    for row in factions{
        let c=row.split('\t').collect::<Vec<_>>();if c.len()!=20{return Err("Invalid derived faction profile".into());}if c[6].is_empty(){continue;}
        let tags=c[11].split(',').filter(|s|!s.is_empty()).map(|s|s.parse::<u32>().map_err(|_|"Invalid faction tag")).collect::<Result<BTreeSet<_>,_>>()?;
        all_tags.extend(tags.iter().copied());profiles.push((c[0].parse::<u32>().map_err(|_|"Invalid faction ID")?,loot_map(c[9])?,loot_map(c[19])?,c[10],tags,c[14],c[15],c[16]));
    }
    for row in npcs{let c=row.split('\t').collect::<Vec<_>>();if c.len()!=10{return Err("Invalid derived NPC type".into());}needs.entry(c[2].parse::<u32>().map_err(|_|"Invalid NPC faction")?).or_default().extend(c[8].split(',').filter(|s|!s.is_empty()).map(str::to_owned));}
    walk("groups",&read("groups")?,32,Some(8),|d,id,r,_|{groups.insert(id,u32_at(d,r+4)?);Ok(())})?;
    let mut mids=BTreeSet::new();let mut raw_types=BTreeMap::new();
    walk("types",&read("types")?,152,Some(128),|d,id,r,_|{
        let group=u32_at(d,r+84)?;let cat=groups.get(&group).copied().unwrap_or(0);let p=u32_at(d,r+148)?;
        let published=p&0x8000!=0&&bool_at(d,r+145)?;
        if all_tags.contains(&id)||(published&&[7,8].contains(&cat))||[11,17].contains(&cat){
            let mid=u32_at(d,r+132)?;mids.insert(mid);
            raw_types.insert(id,(mid,LootType{cat,group,meta:npc_optional(d,r,p,0x1000,100)?,level:npc_optional(d,r,p,0x2000,104)?,volume:if p&0x800000!=0{finite(f64::from_bits(u64_at(d,r+56)?))?}else{0.0},name:String::new(),size:None,charge_groups:vec![]}));
        }Ok(())
    })?;
    let(names,md5,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let mut types=BTreeMap::new();for(id,(mid,mut t))in raw_types{t.name=names.get(&mid).map(|s|clean(s)).unwrap_or_default();if all_tags.contains(&id)||[7,8].contains(&t.cat)||t.name.contains("Clone Soldier"){types.insert(id,t);}}
    walk("typedogma",&read("typedogma")?,24,None,|d,id,r,a|{
        let Some(t)=types.get_mut(&id)else{return Ok(());};
        let(p,n)=array(d,r+8,16,&a,MAX_ARRAY)?;let mut size=None;
        for i in 0..n{let at=p+i*16;let k=u32_at(d,at+8)?;if [128,604,605,606].contains(&k){let v=finite(f64::from_bits(u64_at(d,at)?))? as u32;if k==128{size=Some(v);}else if v!=0{t.charge_groups.push(v);}}}
        let(p,n)=array(d,r+16,8,&a,MAX_ARRAY)?;
        let mut turret=false;for i in 0..n{if u32_at(d,p+i*8)?==42{turret=true;}}
        if t.cat!=7||turret{t.size=size;}Ok(())
    })?;
    let mut rows=Vec::new();let empty=BTreeSet::new();
    for(fid,ammo,missile,tank,tags,commander,stems,officers)in profiles{
        let named=[("faction","commander",4,if commander.is_empty(){vec![]}else{vec![format!("{commander} ")]}),("officer","officer",5,officers.split(',').filter(|s|!s.is_empty()).map(|s|format!("{s}'s ")).collect()),("deadspace","deadspace",6,if stems.is_empty(){vec![]}else{stems.split(',').map(|s|format!("{s} ")).collect()})];
        let caps=needs.get(&fid).unwrap_or(&empty);
        for(&tid,t)in &types{
            if t.size.is_some_and(|s|!(1..=3).contains(&s))||(t.cat==7&&t.volume>=1000.0){continue;}
            let fits=t.size.map(|s|vec![s]).unwrap_or_else(||vec![1,2,3]);
            let wfits=t.size.or_else(||loot_launcher(t.group)).map(|s|vec![s]).unwrap_or_else(||vec![1,2,3]);
            let mut pools=Vec::new();
            if t.cat==7&&t.meta==Some(1){
                pools.extend(loot_equipment(t.group,&t.name,tank,caps).into_iter().map(|(s,k)|(s,k,"base")));
                for s in wfits{if [ammo.get(&s),missile.get(&s)].into_iter().flatten().any(|g|t.charge_groups.contains(g)){pools.push((s,"weapon","base"));}}
            }
            if t.cat==8&&t.meta.is_none_or(|m|m==1){for &s in &fits{if ammo.get(&s)==Some(&t.group)||missile.get(&s)==Some(&t.group){pools.push((s,"ammo","base"));}}}
            for(kind,tier,meta,prefixes)in &named{
                if t.cat==7&&loot_capital(t.group,&t.name){continue;}
                if t.meta==Some(*meta)&&prefixes.iter().any(|p|t.name.starts_with(p)){
                    let own=if t.size.is_none()&&t.cat==7&&*kind!="deadspace"{loot_named_size(t.group,&t.name)}else{None};
                    for s in own.map(|s|vec![s]).unwrap_or_else(||fits.clone()){pools.push((s,*kind,*tier));}
                }
            }
            if tags.contains(&tid){for s in 1..=3{pools.push((s,"tag","base"));}}
            for(s,k,tier)in pools{rows.push((fid,s,k,tier,tid,t.level));if rows.len()>2_000_000{return Err("NPC loot row limit".into());}}
        }
    }
    rows.sort_unstable();let mut out=rows.into_iter().map(|(f,s,k,t,id,l)|format!("{f}\t{s}\t{k}\t{t}\t{id}\t{}",l.map(|v|v.to_string()).unwrap_or_default())).collect::<Vec<_>>();
    let tags=types.iter().filter_map(|(&id,t)|if t.cat==17{t.name.strip_prefix("Clone Soldier ").and_then(|s|s.strip_suffix(" Tag")).map(|s|(s,id))}else{None}).collect::<BTreeMap<_,_>>();
    for(&id,t)in &types{if t.cat==11{if let Some((_,rank))=t.name.split_once(" Clone Soldier "){if let Some(tag)=tags.get(rank){out.push(format!("{id}\t0\tclone-tag\tbase\t{tag}\t"));}}}}
    if out.is_empty(){return Err("Missing NPC loot pools".into());}Ok((out,md5))
}
pub(super) fn npc_station_rows(root:&Path,client:&Path)->Result<(RuntimeRows,Vec<(String,String)>),String>{
    let stems=["npccorporations","spacecomponentsbytype","stationoperations","groups","types","typedogma","factions","graphicids","missions","dungeons"];
    let pins=pins_for(client,&stems)?;
    let resources=client.parent().ok_or("Missing NPC resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing NPC source")?);
    let raw=read("npccorporations")?;
    let mut mids=BTreeSet::new();
    walk("npccorporations",&raw,224,None,|d,_,r,_|{mids.insert(u32_at(d,r+188)?);Ok(())})?;
    let(names,loc_md5,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let mut corps=BTreeMap::new();let mut corp_factions=BTreeMap::new();let mut security=BTreeMap::new();let mut trades=BTreeMap::new();
    walk("npccorporations",&raw,224,None,|d,id,r,a|{
        let p=u32_at(d,r+220)?;
        let name=names.get(&u32_at(d,r+188)?).map(|s|clean(s)).unwrap_or_default();
        let fields=[id.to_string(),signed_optional(d,r,p,0x100,160)?,signed_optional(d,r,p,0x40000,208)?,signed_optional(d,r,p,0x20000,204)?,
            signed_optional(d,r,p,0x200,164)?,signed_optional(d,r,p,0x40,156)?,f32_at(d,r+212)?.to_string(),finite(f64::from_bits(u64_at(d,r+96)?))?.to_string(),
            signed_optional(d,r,p,0x2000,176)?,clean(raw_text(d,r+112,&a)?),clean(raw_text(d,r+64,&a)?),opt_list(d,r,p,0x1000,88,&a)?,clean(raw_text(d,r+128,&a)?),name];
        corp_factions.insert(id,npc_optional(d,r,p,0x100,160)?);
        security.insert(id,finite(f64::from_bits(u64_at(d,r+96)?))?);
        if p&8!=0{
            let map=numeric_dict(d,r+16,16,8,16,8,&a,|pos|finite(f64::from_bits(u64_at(d,pos)?)))?;
            trades.insert(id,map.into_iter().map(|(tid,value)|format!("{id}\t{tid}\t{value}")).collect::<Vec<_>>());
        }corps.insert(id,fields.join("\t"));Ok(())
    })?;
    drop(raw);
    let mut components=BTreeMap::new();let mut spawns=BTreeMap::new();let mut counts=BTreeMap::new();let mut budget=0usize;let mut multipliers=BTreeMap::new();let mut component_owners=BTreeMap::new();
    let total=walk("spacecomponentsbytype",&read("spacecomponentsbytype")?,1824,None,|d,id,r,a|{
        let mut rows=Vec::new();
        for name in component_names(d,r)?{
            *counts.entry(name).or_insert(0usize)+=1;
            dungeon_row_push(&mut rows,format!("{id}\t{name}"),&mut budget)?;
        }
        components.insert(id,rows);
        if u32_at(d,r+1808)?&0x80000000!=0{
            let m=bounty_multipliers(d,r+336,&a)?;
            if !m.is_empty(){multipliers.insert(id,m);}
        }
        if u32_at(d,r+1816)?&0x40!=0{
            let base=r+696;let p=u32_at(d,base+140)?;let fields=npc_spawn_fields(d,base,true)?;if let Some(owner)=npc_optional(d,base,p,0x10,108)?{component_owners.insert(id,owner);}
            let mut rows=Vec::new();
            dungeon_row_push(&mut rows,format!("{id}\ttype\t\t{}\t{}\t{}",fields.join("\t"),f32_at(d,base+64)?,f32_at(d,base+72)?),&mut budget)?;
            for(scope,bit,off) in [("dungeon",0x40,32),("faction",0x80,48)]{
                if p&bit==0{continue;}
                let entries=numeric_dict(d,base+off,24,4,32,8,&a,|pos|npc_spawn_fields(d,pos,false))?;
                for(key,fields) in entries{
                    dungeon_row_push(&mut rows,format!("{id}\t{scope}\t{key}\t{}\t\t",fields.join("\t")),&mut budget)?;
                }
            }
            spawns.insert(id,rows);
        }
        Ok(())
    })?;
    if total>100&&counts.iter().any(|(name,n)|*n==total&&*name!="destinyServerBallClass"){return Err("Unexpected universal NPC component: pinned presence layout mismatch".into());}
    let bounty=bounty_rows(client,&read,multipliers)?;
    let(factions,npc_types,profile_md5)=npc_profile_rows(client,&read,&corp_factions,&component_owners,&components.keys().copied().collect())?;
    if profile_md5!=loc_md5{return Err("Localization changed during NPC staging".into());}
    let(loot,loot_md5)=loot_rows_native(client,&read,&factions,&npc_types)?;
    if loot_md5!=loc_md5{return Err("Localization changed during loot staging".into());}
    let mut ops=BTreeMap::new();let mut services=BTreeMap::new();
    walk("stationoperations",&read("stationoperations")?,88,None,|d,id,r,a|{
        let p=u32_at(d,r+80)?;
        let types=if p&2!=0{numeric_dict(d,r+32,8,4,16,8,&a,|pos|i32_at(d,pos))?.into_iter().map(|(k,v)|format!("{k}={v}")).collect::<Vec<_>>().join(";")}else{String::new()};
        let fields=[id.to_string(),i32_at(d,r+48)?.to_string(),id_list(d,r+24,&a)?,types,finite(f64::from_bits(u64_at(d,r+8)?))?.to_string(),finite(f64::from_bits(u64_at(d,r+16)?))?.to_string()];
        services.insert(id,fields[2].clone());ops.insert(id,fields.join("\t"));Ok(())
    })?;
    if corps.is_empty()||components.is_empty()||ops.is_empty(){return Err("Required NPC or station data empty".into());}
    let(stations,station_pins)=super::semantic_classic::station_economy_rows(client,&services)?;
    let mut sources=stems.iter().map(|s|((*s).to_owned(),pins[*s].md5.clone())).collect::<Vec<_>>();sources.push(("en-us".into(),loc_md5));sources.extend(station_pins);
    let(mut region_rows,region_pins)=npc_region_rows(root,client,&read,&corp_factions,&security)?;
    sources.extend(region_pins);
    region_rows.extend(vec![
        ("npc/loot.tsv","#faction_id\tsize\tkind\ttier\ttype_id\tmeta_level",loot),
        ("npc/trades.tsv","#corp_id\ttype_id\tvalue",trades.into_values().flatten().collect()),
        ("npc/factions.tsv","#faction_id\tcorporation_id\tmilitia_corporation_id\tsystem_id\tmember_races\towner_corp_id\tgroups\twrecks\tdamage_profile\tammo_groups\ttank\ttags\tbase_prefix\telite_prefix\tcommander_prefix\tdeadspace_stems\tofficers\tsof_faction\tname\tmissile_groups",factions),
        ("npc/types.tsv","#type_id\tgroup_id\tfaction_id\tfaction_src\tcontext\tclass\ttier\talias_of\tneeds\trole",npc_types),
        ("npc/bounty.tsv","#type_id\tbounty\tmultipliers",bounty),
        ("stations/stations.tsv","#station_id\tsystem_id\tregion_id\towner_id\toperation_id\tservices\treproc_eff\treproc_take",stations),
        ("npc/corporations.tsv","#corp_id\tfaction_id\tstation_id\tsystem_id\tfriend_id\tenemy_id\ttax_rate\tmin_security\tmain_activity_id\tsize\textent\tlp_offer_tables\tticker\tname",corps.into_values().collect()),
        ("npc/components.tsv","#type_id\tcomponent",components.into_values().flatten().collect()),
        ("npc/reactive-spawn.tsv","#type_id\tscope\tkey\tspawn_table_id\tinitial_fleet_type_id\towner_id\tfleet_counter_table_id\tbounty_payout_multiplier\tfriendly_response_threshold",spawns.into_values().flatten().collect()),
        ("stations/operations.tsv","#operation_id\tactivity_id\tservices\tstation_types\tmanufacturing_factor\tresearch_factor",ops.into_values().collect())
    ]);
    Ok((region_rows,sources))
}
pub(super) fn dungeon_rows(client:&Path)->Result<(RuntimeRows,Vec<(String,String)>),String>{
    let stems=["dungeons","archetypes","agentsinspace"];
    let pins=pins_for(client,&stems)?;
    let resources=client.parent().ok_or("Missing dungeon resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing dungeon source")?);
    let mut budget=0usize;
    let mut dungeon=BTreeMap::new();
    walk_dungeons(&read("dungeons")?,|d,id,row,a|{
        let p=u32_at(d,row+112)?;
        let tags=if p&4!=0{tag_list(d,row+32,&a)?}else{String::new()};
        let mut tables:[Vec<String>;5]=std::array::from_fn(|_|Vec::new());
        dungeon_row_push(&mut tables[0],format!("{id}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{tags}",i32_at(d,row+64)?,signed_optional(d,row,p,0x80,92)?,signed_optional(d,row,p,0x10,72)?,signed_optional(d,row,p,0x20,84)?,signed_optional(d,row,p,0x40,88)?,signed_optional(d,row,p,0x400,104)?,i32_at(d,row+80)?),&mut budget)?;
        if p&0x800!=0{
            let rooms=dungeon_dict(d,row+40,104,&a)?;
            for(&rid,&r) in &rooms{
                let rp=u32_at(d,r+88)?;
                let short=optional_text(d,r+56,&a)?;
                dungeon_row_push(&mut tables[1],format!("{id}\t{rid}\t{}\t{}\t{}\t{short}",signed_optional(d,r,rp,2,64)?,signed_optional(d,r,rp,4,68)?,signed_optional(d,r,rp,0x10,72)?),&mut budget)?;
                if rp&0x40==0{continue;}
                for(oid,o) in dungeon_dict(d,r+32,160,&a)?{
                    let op=u32_at(d,o+148)?;
                    let room_id=u32_at(d,o+136)?;
                    if !rooms.contains_key(&room_id){return Err(format!("Dungeon object references unknown room: object={oid} room={room_id}"));}
                    let g=dungeon_guard(d,o,op)?;
                    let obj=[id.to_string(),room_id.to_string(),oid.to_string(),i32_at(d,o+140)?.to_string(),
                        f32_at(d,o+116)?.to_string(),f32_at(d,o+120)?.to_string(),f32_at(d,o+124)?.to_string(),
                        opt_f32(d,o,op,0x400,128)?,opt_f32(d,o,op,0x1000,144)?,opt_f32(d,o,op,0x200,112)?,opt_f32(d,o,op,0x800,132)?,
                        g[0].clone(),g[1].clone(),g[2].clone(),g[3].clone(),signed_optional(d,o,op,0x40,104)?];
                    dungeon_row_push(&mut tables[2],obj.join("\t"),&mut budget)?;
                    if op&2==0{continue;}
                    let jitter=if op&8!=0{signed_optional(d,o+64,u32_at(d,o+96)?,1,12)?}else{String::new()};
                    for(eid,e) in dungeon_dict(d,o+16,72,&a)?{
                        // Entity ID and parent are redundant; reference uses the enclosing dictionary keys.
                        let ep=u32_at(d,e+56)?;
                        let txt=|bit,off|->Result<String,String>{if ep&bit!=0{Ok(clean(raw_text(d,e+off,&a)?))}else{Ok(String::new())}};
                        let trigger=if ep&0x80!=0{u8::from(bool_at(d,e+52)?)}else{0};
                        let spawn=[id.to_string(),room_id.to_string(),oid.to_string(),eid.to_string(),signed_optional(d,e,ep,0x20,44)?,txt(2,0)?,txt(8,8)?,trigger.to_string(),signed_optional(d,e,ep,1,32)?,
                            g[4].clone(),g[5].clone(),g[6].clone(),g[7].clone(),g[8].clone(),g[9].clone(),jitter.clone(),signed_optional(d,e,ep,4,40)?];
                        dungeon_row_push(&mut tables[4],spawn.join("\t"),&mut budget)?;
                    }
                }
            }
        }
        if p&2!=0{
            let(start,n)=array(d,row+24,24,&a,MAX_ARRAY)?;
            for i in 0..n{
                let c=start+i*24;let cp=u32_at(d,c+20)?;
                dungeon_row_push(&mut tables[3],format!("{id}\t{}\t{}\t{}\t{}",i32_at(d,c+16)?,signed_optional(d,c,cp,2,8)?,signed_optional(d,c,cp,4,12)?,opt_list(d,c,cp,1,0,&a)?),&mut budget)?;
            }
        }
        if dungeon.insert(id,tables).is_some(){return Err("Duplicate dungeon ID".into());}
        Ok(())
    })?;
    let mut tables:[Vec<String>;5]=std::array::from_fn(|_|Vec::new());
    for rows in dungeon.into_values(){for(dst,src) in tables.iter_mut().zip(rows){dst.extend(src);}}
    if tables[0].is_empty()||tables[1].is_empty()||tables[2].is_empty(){return Err("Missing dungeon geometry".into());}
    let mut archetypes=BTreeMap::new();
    walk("archetypes",&read("archetypes")?,40,None,|d,id,row,a|{
        let p=u32_at(d,row+32)?;
        let tags=if p&1!=0{tag_list(d,row+8,&a)?}else{String::new()};
        let location=if p&4!=0{clean(raw_text(d,row+16,&a)?)}else{String::new()};
        archetypes.insert(id,format!("{id}\t{}\t{tags}\t{location}",signed_optional(d,row,p,8,28)?));Ok(())
    })?;
    let mut agents=BTreeMap::new();
    walk("agentsinspace",&read("agentsinspace")?,20,None,|d,id,row,_|{
        agents.insert(id,format!("{id}\t{}\t{}\t{}\t{}",i32_at(d,row+4)?,i32_at(d,row+8)?,i32_at(d,row+12)?,i32_at(d,row+16)?));Ok(())
    })?;
    let [dungeons,rooms,objects,gates,spawns]=tables;
    Ok((vec![
        ("dungeons/dungeons.tsv","#dungeon_id\tarchetype_id\tfaction_id\tdifficulty\tentry_object_id\tentry_type_id\tobjectives_id\tname_id\tcontent_tags",dungeons),
        ("dungeons/rooms.tsv","#dungeon_id\troom_id\tempty_reset_delay\tmessage_header_id\tmessage_text_id\tshort_name",rooms),
        ("dungeons/objects.tsv","#dungeon_id\troom_id\tobject_id\ttype_id\tx\ty\tz\tradius\tyaw\tpitch\troll\tobject_min_respawn\tobject_max_respawn\tobject_delay_spawn\tobject_trigger_spawn\tname_id",objects),
        ("dungeons/gates.tsv","#dungeon_id\tfrom_object_id\tallowed_ships_list\tdisallowed_fitted_types_list\tallowed_ship_races",gates),
        ("dungeons/spawns.tsv","#dungeon_id\troom_id\tobject_id\tentity_id\tnpc_grouping_id\tbehavior_name\tgroup_behavior_name\ttrigger_spawn\tadditional_loot_id\tentity_min_respawn\tentity_max_respawn\tspawn_once\tdelay_spawn\taggression_range\torbit_range\tjitter_radius\tentity_name_id",spawns),
        ("dungeons/archetypes.tsv","#archetype_id\ttitle_id\tcontent_tags\tlocation",archetypes.into_values().collect()),
        ("dungeons/agents-in-space.tsv","#key\tdungeon_id\tsystem_id\tspawn_point_id\ttype_id",agents.into_values().collect())
    ],stems.iter().map(|s|((*s).to_owned(),pins[*s].md5.clone())).collect()))
}
pub(super) fn mission_rows(client:&Path)->Result<(RuntimeRows,Vec<(String,String)>),String>{
    let stems=["missions","dungeons","types"];
    let pins=pins_for(client,&stems)?;
    let resources=client.parent().ok_or("Missing resource parent")?.join("ResFiles");unlinked(&resources)?;
    let read=|s:&str|load(&resources,pins.get(s).ok_or("Missing mission source")?);
    let mut dungeon=BTreeMap::new();
    walk("dungeons",&read("dungeons")?,120,None,|d,id,row,_|{
        let p=u32_at(d,row+112)?;
        dungeon.insert(id,(signed_optional(d,row,p,0x10,72)?,signed_optional(d,row,p,0x80,92)?));Ok(())
    })?;
    let mut volumes=BTreeMap::new();
    walk("types",&read("types")?,152,None,|d,id,row,_|{
        if u32_at(d,row+148)?&0x800000!=0{volumes.insert(id,finite(f64::from_bits(u64_at(d,row+56)?))?);}Ok(())
    })?;
    let raw=read("missions")?;let mut mids=BTreeSet::new();
    walk("missions",&raw,224,None,|d,_,row,_|{mids.insert(u32_at(d,row+196)?);Ok(())})?;
    let(names,loc_md5,_)=super::semantic_localization::selected_messages(client,&mids)?;
    let mut canonical=BTreeMap::new();
    for(&id,name) in &names{let s=clean(name);if !s.is_empty(){canonical.entry(s).and_modify(|v:&mut u32|*v=(*v).min(id)).or_insert(id);}}
    let mut missions=BTreeMap::new();let mut messages=BTreeMap::new();let mut message_count=0usize;
    walk("missions",&raw,224,None,|d,id,row,a|{
        let p=u32_at(d,row+216)?;
        let mut template=raw_text(d,row+48,&a)?;
        template=template.strip_prefix("agent.missionTemplatizedContent_").unwrap_or(template);
        template=template.strip_suffix("Mission").unwrap_or(template);
        let family=if ["EpicArcTalkToAgent","EpicArcAgentInteraction"].contains(&template){"talk"}else if template.ends_with("Kill"){"kill"}else if template.ends_with("Courier"){"courier"}else if template.ends_with("Mining"){"mining"}else if template.ends_with("Trade"){"trade"}else{"other"};
        let kill=row+140;let kp=if p&0x4000!=0{u32_at(d,kill+20)?}else{0};
        let did=signed_optional(d,kill,kp,2,4)?;
        let (obj_type,obj_qty)=if p&0x10!=0{
            let c=row+96;(u32_at(d,c+4)?.to_string(),signed_optional(d,c,u32_at(d,c+12)?,1,0)?)
        }else{(signed_optional(d,kill,kp,0x10,16)?,signed_optional(d,kill,kp,8,12)?)};
        let volume=match (obj_type.parse::<u32>(),obj_qty.parse::<i32>()){
            (Ok(t),Ok(q))=>volumes.get(&t).map(|v|finite(*v*f64::from(q))).transpose()?,_=>None
        };
        let (difficulty,faction)=did.parse::<u32>().ok().and_then(|k|dungeon.get(&k)).cloned().unwrap_or_default();
        let (level,source)=if !difficulty.is_empty(){(difficulty,"difficulty")}else if family=="courier"&&volume.is_some(){
            let v=volume.unwrap_or(0.0);((if v<=250.0{1}else if v<=1000.0{2}else if v<=4000.0{3}else{4}).to_string(),"volume_band")
        }else{(String::new(),"none")};
        let nid=u32_at(d,row+196)?;let title=names.get(&nid).map(|s|clean(s)).unwrap_or_default();
        let name=canonical.get(&title).copied().unwrap_or(nid);
        let(chain,k,n)=mission_chain(&title);
        let msgs=if p&0x8000!=0{mission_messages(d,row+72,&a)?}else{BTreeMap::new()};
        message_count=message_count.checked_add(msgs.len()).ok_or("Mission message count overflow")?;
        if message_count>2_000_000{return Err("Mission message budget".into());}
        let next=u8::from(msgs.keys().any(|s|s.ends_with("completed.nextmission.agentsays")));
        let msg_field=msgs.iter().map(|(s,m)|format!("{s}={m}")).collect::<Vec<_>>().join(";");
        for(s,m) in msgs{messages.insert((id,s.clone()),format!("{id}\t{s}\t{m}"));}
        let r=row+164;let rp=if p&0x10000!=0{u32_at(d,r+28)?}else{0};
        let reward=if rp&4!=0{u32_at(d,r+24)?}else{0};
        let bonus=if rp&1!=0{u32_at(d,r+8)?}else{0};
        let standings=if p&0x80!=0{mission_standings(d,row+56,&a)?}else{String::new()};
        let tags=if p&4!=0{
            let(start,count)=array(d,row+40,8,&a,MAX_ARRAY)?;let mut vals=Vec::new();
            for i in 0..count{vals.push(clean(raw_text(d,start+i*8,&a)?));}vals.join(",")
        }else{String::new()};
        let fixed=if p&0x400!=0{i32_at(d,row+128)?}else{0};
        let standing=if p&0x800!=0{u8::from(bool_at(d,row+212)?)}else{0};
        let fields=vec![id.to_string(),name.to_string(),clean(template),family.into(),level,source.into(),signed_optional(d,row,p,0x100,120)?,faction,did,obj_type,obj_qty,volume.map(|v|v.to_string()).unwrap_or_default(),
            signed_optional(d,kill,kp,4,8)?,signed_optional(d,kill,kp,1,0)?,signed_optional(d,row,p,0x40,116)?,signed_optional(d,row,p,1,88)?,signed_optional(d,row,p,8,92)?,
            chain,k,n,next.to_string(),signed_optional(d,row,p,0x2000,136)?,signed_optional(d,row,p,0x1000,132)?,signed_optional(d,r+16,reward,2,4)?,signed_optional(d,r+16,reward,1,0)?,
            signed_optional(d,r,bonus,2,4)?,signed_optional(d,r,bonus,1,0)?,signed_optional(d,r,rp,2,12)?,fixed.to_string(),standing.to_string(),standings,tags,msg_field];
        missions.insert(id,fields.join("\t"));Ok(())
    })?;
    if missions.is_empty()||messages.is_empty(){return Err("Empty mission data".into());}
    let mut sources=stems.iter().map(|s|((*s).to_owned(),pins[*s].md5.clone())).collect::<Vec<_>>();sources.push(("en-us".into(),loc_md5));
    Ok((vec![
        ("agents/missions.tsv","#mission_id\tname_id\ttemplate\tfamily\tlevel\tlevel_src\toffer_faction_id\tenemy_faction_id\tdungeon_id\tobj_type_id\tobj_qty\tobj_volume_total\tobj_group_id\tdrop_item_type_id\texpire_minutes\tagent_type_id\tcorp_id\tchain_key\tchain_index\tchain_len\thas_next_slot\tgift_type_id\tgift_qty\treward_type_id\treward_qty\tbonus_type_id\tbonus_qty\tbonus_minutes\tfixed_lp\thas_standing_rewards\textra_standings\tcontent_tags\tmessages",missions.into_values().collect()),
        ("agents/mission-messages.tsv","#mission_id\tslot\tmessage_id",messages.into_values().collect())
    ],sources))
}
#[cfg(test)]
mod mission_tests{
    use super::*;
    #[test]fn chain_title(){
        assert_eq!(mission_chain("Series - Part ( 2 of 4) (extra)"),("series".into(),"2".into(),"4".into()));
        assert_eq!(mission_chain("Sign-up (1 of 3)"),("sign-up".into(),"1".into(),"3".into()));
        assert_eq!(mission_chain("No series"),(String::new(),String::new(),String::new()));
    }
}

const SKILL_STATS:[u32;3]=[275,180,181];
pub(super) struct SkillInputs{
    pub(super) defaults:[f64;3],
    pub(super) values:BTreeMap<u32,[Option<f64>;3]>,
    pub(super) required:BTreeMap<u32,BTreeMap<u32,u32>>,
    pub(super) pins:Vec<(String,String)>,
}
/// Decode only the dogma fields needed by the runtime skills format.
/// Other values remain in the source bytes; no full type dogma graph.
pub(super) fn skill_inputs(client:&Path,wanted:&BTreeSet<u32>,all_types:&BTreeSet<u32>)->Result<SkillInputs,String>{
    let pins=pins(client)?;
    let resources=client.parent().ok_or("Missing client resource parent")?.join("ResFiles");
    unlinked(&resources)?;
    let read=|stem:&str|load(&resources,pins.get(stem).ok_or("Missing skill resource pin")?);
    let mut defaults=[0.0;3];
    walk("dogmaattributes",&read("dogmaattributes")?,ATTRS.stride,ATTRS.repeat,|d,id,row,_|{
        if let Some(i)=SKILL_STATS.iter().position(|&x|x==id){
            defaults[i]=finite(f64::from(f32::from_bits(u32_at(d,row+40)?)))?;
        }
        Ok(())
    })?;
    let mut values=BTreeMap::new();
    let mut required_from_attributes=BTreeMap::new();
    walk("typedogma",&read("typedogma")?,24,None,|d,id,row,a|{
        if !wanted.contains(&id){return Ok(());}
        let mut stats=[None;3];let mut skill_values=BTreeMap::new();let mut seen=BTreeSet::new();
        let (p,n)=array(d,row+8,16,&a,MAX_ARRAY).map_err(|e|format!("attribute/list slot +8: {e}"))?;
        for i in 0..n{
            let at=p+i*16;let key=u32_at(d,at+8)?;
            if !seen.insert(key){return Err("Duplicate skill attribute".into());}
            if let Some(j)=SKILL_STATS.iter().position(|&x|x==key){stats[j]=Some(finite(f64::from_bits(u64_at(d,at)?))?);}
            if SKILL_PAIRS.iter().any(|&(x,y)|key==x||key==y){skill_values.insert(key,finite(f64::from_bits(u64_at(d,at)?))?);}
        }
        let map=skill_map(&skill_values)?;
        if !map.is_empty(){required_from_attributes.insert(id,map);}
        values.insert(id,stats);Ok(())
    })?;
    let mut required=BTreeMap::new();
    walk("requiredskillsfortypes",&read("requiredskillsfortypes")?,24,None,|d,id,row,a|{
        if !wanted.contains(&id){return Ok(());}
        let map=skill_dict(d,row,&a)?;
        for key in map.keys(){reference(all_types,*key)?;}
        let expected=required_from_attributes.remove(&id).unwrap_or_default();
        if map!=expected{return Err("Skill requirements disagree with typedogma".into());}
        required.insert(id,map);Ok(())
    })?;
    if !required_from_attributes.is_empty(){return Err("Required skill dictionary missing a type".into());}
    let sources=["dogmaattributes","typedogma","requiredskillsfortypes"].iter().map(|s|Ok(((*s).to_owned(),pins.get(*s).ok_or("Missing skill source")?.md5.clone()))).collect::<Result<Vec<_>,String>>()?;
    Ok(SkillInputs{defaults,values,required,pins:sources})
}
fn stage_paths(root:&Path,id:&str)->Result<(PathBuf,PathBuf),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid dogma preview ID".into());}
    unlinked(root)?;
    let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let final_dir=out.join(format!("semantic-dogma-{id}"));let stage=out.join(format!("semantic-dogma-{id}.pending"));
    fresh(&final_dir)?;fresh(&stage)?;Ok((stage,final_dir))
}
pub(super) fn run(root:&Path,client:&Path,id:&str)->Result<(),String>{
    super::client_verify::verify_manifest(root,client)?;
    super::client_maintenance::closed_ports()?;
    let pins=pins(client)?;
    let resources=client.parent().ok_or("Missing client resource parent")?.join("ResFiles");
    unlinked(&resources)?;
    let (stage,final_dir)=stage_paths(root,id)?;
    fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let records=extract(&resources,&pins,&stage)?;
    let receipt_path=stage.join("COMPLETE");
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(receipt_path).map_err(|e|e.to_string())?;
    writeln!(receipt,"dogma-preview-1\nbuild\t3720952").map_err(|e|e.to_string())?;
    for (stem,pin) in &pins{writeln!(receipt,"input\t{stem}\t{}\t{}",pin.size,pin.md5).map_err(|e|e.to_string())?;}
    for (name,stem,rows) in &records{writeln!(receipt,"file\t{name}\t{rows}\t{}\t{stem}",digest(&stage,name)?).map_err(|e|e.to_string())?;}
    receipt.sync_all().map_err(|e|e.to_string())?;drop(receipt);
    fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Native dogma preview: {} verified TSV tables, staged locally under out/semantic-dogma-{id}. Not a runtime content bundle.",records.len());
    Ok(())
}
#[cfg(test)]
mod tests{
    #[test]fn loot_legacy_size_rules(){
        assert_eq!(loot_size(46,"50MN Microwarpdrive"),Some(2));assert_eq!(loot_size(329,"1600mm Plate"),Some(3));
        assert_eq!(loot_size(52,"Heavy Scrambler"),Some(0));assert_eq!(loot_named_size(52,"Heavy Scrambler"),Some(3));
        assert_eq!(loot_launcher(1245),Some(3));assert!(loot_capital(329,"3200mm Plate"));
        assert_eq!(loot_equipment(60,"Damage Control","shield",&BTreeSet::new()),vec![(1,"utility"),(2,"utility"),(3,"utility")]);
    }
    #[test]fn pirate_regions_reference_rules(){
        let pirates=BTreeSet::from([1,2]);
        let kills=vec![(Some(10),Some(1)),(Some(10),Some(2)),(Some(10),Some(20)),(Some(11),Some(20))];
        let home=pirate_home(&kills,&pirates);assert_eq!(home,BTreeMap::from([(10,1),(11,1)]));
        let systems=BTreeMap::from([(100,(1000,None,vec![101])),(101,(1001,Some(10),vec![100,102])),(102,(1002,None,vec![101]))]);
        let regions=BTreeMap::from([(1000,(None,vec![1001])),(1001,(Some(10),vec![1000,1002])),(1002,(None,vec![1001]))]);
        let stations=BTreeMap::from([(100,BTreeMap::from([(1,1)])),(102,BTreeMap::from([(2,1)]))]);
        let near=pirate_nearest(&systems,&stations,&pirates);
        assert_eq!(near[&101],BTreeSet::from([1,2]));
        let mut rows=pirate_regions(&regions,&systems,&stations,&pirates,&home,&BTreeMap::from([(1,100)]));
        assert_eq!(rows[&1000][&1],(1.0,"0"));
        assert_eq!(rows[&1001][&1],(1.0,"3"));
        assert_eq!(rows[&1002][&2],(1.0,"2"));
        apply_region_overrides(&mut rows,vec![(1000,1,0.0),(1002,1,0.25)]);
        assert!(!rows.contains_key(&1000));assert_eq!(rows[&1002][&1],(0.25,"override"));
    }
    #[test]fn npc_classification_legacy_rules(){
        assert_eq!(npc_group("Ghost Sites Sansha's Nation Cruiser"),Some(("Ghost Sites","sanshas","Cruiser")));
        assert_eq!(npc_group("Asteroid Blood Raiders Commander Frigate"),Some(("Asteroid","blood","Commander Frigate")));
        assert!(npc_group("Mission Unknown Frigate").is_none());
        let t=NpcType{effects:vec![10,6741,575],attrs:BTreeMap::from([(507,1.0)]),..NpcType::default()};
        assert_eq!(npc_needs(&t),vec!["TURRET","MISSILE","WEB","REMOTE_REP"]);
        assert_eq!(npc_role(&npc_needs(&t)),"LOGISTIC");
        assert_eq!(npc_mode([3,2,3,2]),Some(2));
        assert_eq!(npc_deadspace(["Corelum Chief A".to_owned(),"Corelum Chief B".to_owned()].into_iter()),"Corelum");
        let a=NpcType{name:"Guristas A".into(),attrs:BTreeMap::from([(481,10.0)]),..NpcType::default()};
        let b=NpcType{name:"Dire A".into(),attrs:BTreeMap::from([(481,20.0)]),..NpcType::default()};
        let n=NpcMember{id:1,t:&a,faction:1,src:"group",context:"Asteroid",key:"guristas",cls:"Frigate",needs:vec![]};
        let m=NpcMember{id:2,t:&b,faction:1,src:"group",context:"Asteroid",key:"guristas",cls:"Frigate",needs:vec![]};
        assert_eq!(npc_prefixes(&[&n,&m],"guristas"),("Guristas".into(),"Dire".into()));
    }
    #[test]fn mutator_descending_endpoints_and_truthy_flags(){
        let mut d=vec![0u8;128];
        p64(&mut d,0,40);p64(&mut d,8,1);p64(&mut d,32,1);p64(&mut d,40,64);p64(&mut d,56,1);
        p32(&mut d,64,7);p32(&mut d,68,0.8f32.to_bits());p32(&mut d,72,1.2f32.to_bits());d[76]=2;p32(&mut d,80,1);
        let a=Arena{ranges:&[24..128]};
        let values=numeric_dict(&d,0,20,4,24,8,&a,|p|mutator_range(&d,p)).unwrap();
        assert_eq!(values[&7],(f64::from(1.2f32),f64::from(0.8f32),Some(2)));
        p32(&mut d,80,0);assert_eq!(mutator_range(&d,68).unwrap().2,None);
        p32(&mut d,72,f32::NAN.to_bits());
        let e=numeric_dict(&d,0,20,4,24,8,&a,|p|mutator_range(&d,p)).unwrap_err();
        assert!(e.contains("integer-key stride=20"));assert!(e.contains("min: Non-finite dogma value"));
        assert!(e.contains("string-key stride=24"));
    }
    #[test]fn bounty_multiplier_width_and_bounds(){
        let mut d=vec![0u8;256];p64(&mut d,0,40);p64(&mut d,8,1);p64(&mut d,32,1);
        p64(&mut d,40,64);p64(&mut d,56,1);p32(&mut d,64,7);p32(&mut d,68,0);
        p64(&mut d,72,1.25f64.to_bits());
        assert_eq!(bounty_multipliers(&d,0,&Arena{ranges:&[24..256]}).unwrap(),BTreeMap::from([(7,1.25)]));
        p64(&mut d,8,2);
        assert!(bounty_multipliers(&d,0,&Arena{ranges:&[24..256]}).is_err());
    }
    #[test]fn npc_component_presence_corrections(){
        let mut d=vec![0u8;1824];
        p32(&mut d,1808,0x80000000|0x04000000);
        p32(&mut d,1812,0x80000000);
        p32(&mut d,1816,0x80000000|0x40);
        assert_eq!(component_names(&d,0).unwrap(),vec!["destinyServerBallClass","entityBounty","proximityDisplacement","reactiveSpawnComponent","underConstruction"]);
        assert!(component_names(&d[..1808],0).is_err());
    }
    #[test]fn station_numeric_dict_and_spawn_presence(){
        let mut d=vec![0u8;256];
        p64(&mut d,0,40);p64(&mut d,8,1);p64(&mut d,32,1);
        p64(&mut d,40,64);p64(&mut d,56,1);p32(&mut d,64,7);p32(&mut d,68,23);
        assert_eq!(numeric_dict(&d,0,8,4,16,8,&Arena{ranges:&[24..256]},|pos|i32_at(&d,pos)).unwrap(),BTreeMap::from([(7,23)]));
        let mut row=vec![0;144];p32(&mut row,140,0x104);p32(&mut row,120,12);p32(&mut row,84,34);
        assert_eq!(npc_spawn_fields(&row,0,true).unwrap(),["12","34","",""].map(str::to_owned));
    }
    #[test]fn dungeon_guard_presence_and_values(){
        let mut d=vec![0u8;152];
        let a=super::dungeon_guard(&d,0,0).unwrap();
        assert_eq!((&a[0],&a[2],&a[8]),(&String::new(),&"0".to_owned(),&String::new()));
        d[84..88].copy_from_slice(&12i32.to_le_bytes());
        d[64..68].copy_from_slice(&2.5f32.to_le_bytes());
        d[94]=1;
        let a=super::dungeon_guard(&d,0,8).unwrap();
        assert_eq!((&a[0],&a[2],&a[8]),(&"12".to_owned(),&"1".to_owned(),&"2.5".to_owned()));
        d[94]=2;
        assert!(super::dungeon_guard(&d,0,8).is_err());
    }

    use super::*;
    fn p32(b:&mut[u8],o:usize,n:u32){b[o..o+4].copy_from_slice(&n.to_le_bytes());}
    fn p64(b:&mut[u8],o:usize,n:u64){b[o..o+8].copy_from_slice(&n.to_le_bytes());}
    fn table(stride:usize,arena:usize)->Vec<u8>{
        let mut b=vec![0;32+40+stride+arena];
        let n=(b.len()-32) as u64;p64(&mut b,24,n);
        let d=&mut b[32..];p64(d,0,24);p64(d,8,1);p64(d,16,1);p64(d,24,40);p64(d,32,1);p32(d,40,101);b
    }
    #[test]fn dungeon_nested_dictionary_bounds(){
        let mut d=vec![0u8;256];
        // One dictionary entry: one bucket pointer at 40, count at
        // 56, integer key and 96-byte room value at 64 and 72.
        p64(&mut d,0,40);p64(&mut d,8,1);p64(&mut d,32,1);
        p64(&mut d,40,64);p64(&mut d,56,1);p32(&mut d,64,7);
        let arena=Arena{ranges:&[24..256]};
        assert_eq!(dungeon_dict(&d,0,104,&arena).unwrap(),BTreeMap::from([(7,72)]));
        p64(&mut d,8,2);
        assert!(dungeon_dict(&d,0,104,&arena).is_err());
        p64(&mut d,8,1);p64(&mut d,40,240);
        assert!(dungeon_dict(&d,0,104,&arena).is_err());
    }
    #[test]fn shared_payload_pointers_and_corrupt_regions(){
        // Two buckets: fixed records [48,72), [104,128);
        // verified arenas [72,96), [128,152). The first row references
        // a string in the second arena, and vice versa.
        let mut raw=vec![0u8;32+152];p64(&mut raw,24,152);
        let d=&mut raw[32..];
        p64(d,0,24);p64(d,8,2);p64(d,16,2);
        p64(d,24,48);p64(d,32,104);p64(d,40,1);p64(d,96,1);
        p32(d,48,2);p32(d,104,3);p64(d,56,136);p64(d,112,80);
        p64(d,72,4);d[80..84].copy_from_slice(b"left");
        p64(d,128,5);d[136..141].copy_from_slice(b"right");
        let mut got=Vec::new();
        walk("shared",&raw,24,None,|d,id,row,a|{got.push((id,raw_text(d,row+8,&a)?.to_owned()));Ok(())}).unwrap();
        assert_eq!(got,vec![(2,"right".to_owned()),(3,"left".to_owned())]);
        for bad in [24,48,104,152,153,u64::MAX]{
            p64(&mut raw[32..],56,bad);
            if bad==152{p64(&mut raw[32..],144,1);}
            let e=walk("shared",&raw,24,None,|d,_,row,a|{raw_text(d,row+8,&a)?;Ok(())}).unwrap_err();
            assert!(e.contains("shared: bucket=0 key=2")&&e.contains("slot=56"),"{e}");
        }
        p64(&mut raw[32..],56,136);p64(&mut raw[32..],128,17);
        assert!(walk("shared",&raw,24,None,|d,_,row,a|{raw_text(d,row+8,&a)?;Ok(())}).is_err());
    }
    #[test]fn empty_vector_at_arena_end(){
        let mut d=vec![0u8;32];p64(&mut d,0,32);
        assert_eq!(array(&d,0,16,&Arena{ranges:&[24..32]},MAX_ARRAY).unwrap(),(32,0));
        p64(&mut d,24,1);
        assert!(array(&d,0,16,&Arena{ranges:&[24..32]},MAX_ARRAY).is_err());
    }
    #[test]fn array_and_strings_stay_in_arena(){
        let mut raw=table(24,40);let d=&mut raw[32..];
        p64(d,48,72);p64(d,64,1);p64(d,72,3.5f64.to_bits());p32(d,80,7);
        walk("fixture",&raw,24,None,|d,id,row,a|{
            assert_eq!(id,101);assert_eq!(array(d,row+8,16,&a,MAX_ARRAY)?,(72,1));
            assert_eq!(finite(f64::from_bits(u64_at(d,72)?))?,3.5);Ok(())
        }).unwrap();
        p64(&mut raw[32..],48,40);
        assert!(walk("fixture",&raw,24,None,|d,_,row,a|{array(d,row+8,16,&a,MAX_ARRAY)?;Ok(())}).is_err());
        p64(&mut raw[32..],48,72);p64(&mut raw[32..],64,u64::MAX);
        assert!(walk("fixture",&raw,24,None,|d,_,row,a|{array(d,row+8,16,&a,MAX_ARRAY)?;Ok(())}).is_err());
        assert!(finite(f64::NAN).is_err());
    }
    #[test]fn dictionary_count_and_crosscheck(){
        let mut raw=table(24,48);let d=&mut raw[32..];
        p64(d,48,72);p64(d,56,1);p64(d,64,1);p64(d,72,88);p64(d,80,1);p32(d,88,123);p32(d,92,4);
        walk("fixture",&raw,24,None,|d,_,row,a|{
            let got=skill_dict(d,row,&a)?;
            assert_eq!(got,skill_map(&BTreeMap::from([(182,123.0),(277,4.0)]))?);
            Ok(())
        }).unwrap();
        p64(&mut raw[32..],56,2);
        assert!(walk("fixture",&raw,24,None,|d,_,row,a|{skill_dict(d,row,&a)?;Ok(())}).is_err());
    }
    #[test]fn schema_field_inventory(){
        assert_eq!(ATTR_CATS.fields.len(),2);
        assert_eq!(UNITS.fields.len(),3);
        assert_eq!(ATTRS.fields.len(),18);
        assert_eq!(EFFECTS.fields.len(),26); // modifierInfo is in its own TSV
    }
    #[test]fn scalar_layout_and_presence(){
        let mut raw=table(80,16);let d=&mut raw[32..];p32(d,64,101);p64(d,56,128);p64(d,120,4);d[128..132].copy_from_slice(b"name");
        walk("fixture",&raw,80,Some(24),|d,id,row,a|{
            assert_eq!(id,101);assert_eq!(text(d,row+16,&a)?,"name");
            let f=ATTRS.fields.iter().find(|f|f.name=="categoryID").unwrap();
            assert_eq!(field(d,row,0,f,&a)?,"");Ok(())
        }).unwrap();
        p32(&mut raw[32..],64,102);
        assert!(walk("fixture",&raw,80,Some(24),|_,_,_,_|Ok(())).is_err());
    }
}
