//! Native classic FSD embedded-schema preview. Format documented by tools/fsd.py.
//! Decode only data; do not execute embedded Python code or import modules.
//! Bounded primary and named secondary indexes; unsupported layouts refuse.
use std::{collections::{BTreeMap,BTreeSet},fs::{self,File,OpenOptions},io::{BufRead,BufReader,BufWriter,Read,Write},path::Path};
use super::{unlinked,fresh,bundle_verify::{rel_path,digest},semantic_localization::{Graph,Node,parse_schema}};
const CAP:u64=256*1024*1024;
const OUTPUT:u64=512*1024*1024;
const ITEMS:usize=1_000_000;
const DEPTH:usize=48;
const MAX_VALUE:usize=16*1024*1024;
const RESOURCES:[&str;2]=["res:/staticdata/asteroidcountbytypeidbeltid.static","res:/staticdata/solarsystemcontent.static"];
const SIDECARS:[&str;3]=["regions","constellations","systems"];
type R<T>=Result<T,String>;
fn bad()->String{"Unsupported or malformed classic FSD schema/data".into()}
fn span(d:&[u8],at:usize,n:usize)->R<&[u8]>{d.get(at..at.checked_add(n).ok_or_else(bad)?).ok_or_else(bad)}
fn u32_at(d:&[u8],at:usize)->R<u32>{Ok(u32::from_le_bytes(span(d,at,4)?.try_into().unwrap()))}
fn u64_at(d:&[u8],at:usize)->R<u64>{Ok(u64::from_le_bytes(span(d,at,8)?.try_into().unwrap()))}
fn at(d:&[u8],p:usize)->R<usize>{Ok(u32_at(d,p)? as usize)}
fn add(a:usize,b:usize)->R<usize>{a.checked_add(b).ok_or_else(bad)}
fn mul(a:usize,b:usize)->R<usize>{a.checked_mul(b).ok_or_else(bad)}
fn node(g:&Graph,id:usize)->R<&Node>{g.nodes.get(id).ok_or_else(bad)}
fn strval(g:&Graph,id:usize)->R<&str>{match node(g,id)?{Node::Text(s)=>Ok(s),_=>Err(bad())}}
fn intval(g:&Graph,id:usize)->R<i64>{match node(g,id)?{Node::Int(n)=>Ok(*n),_=>Err(bad())}}
fn number(g:&Graph,id:usize)->R<f64>{match node(g,id)?{Node::Int(n)=>Ok(*n as f64),Node::Float(n) if n.is_finite()=>Ok(*n),_=>Err(bad())}}
fn natural(g:&Graph,id:usize)->R<usize>{usize::try_from(intval(g,id)?).map_err(|_|bad())}
fn pairs(g:&Graph,id:usize)->R<&[usize]>{match node(g,id)?{Node::Dict(xs) if xs.len()%2==0&&xs.len()/2<=ITEMS=>Ok(xs),_=>Err(bad())}}
fn seq(g:&Graph,id:usize)->R<&[usize]>{match node(g,id)?{Node::List(xs)|Node::Tuple(xs) if xs.len()<=ITEMS=>Ok(xs),_=>Err(bad())}}
fn map(g:&Graph,id:usize)->R<BTreeMap<String,usize>>{
    let mut m=BTreeMap::new();
    for p in pairs(g,id)?.chunks_exact(2){if m.insert(strval(g,p[0])?.to_owned(),p[1]).is_some(){return Err("Duplicate classic schema key".into());}}
    Ok(m)
}
fn get(m:&BTreeMap<String,usize>,k:&str)->R<usize>{m.get(k).copied().ok_or_else(||format!("Missing classic schema property: {k}"))}
fn optnat(g:&Graph,m:&BTreeMap<String,usize>,k:&str)->R<Option<usize>>{m.get(k).map(|id|natural(g,*id)).transpose()}
fn flag(g:&Graph,m:&BTreeMap<String,usize>,k:&str)->R<bool>{
    match m.get(k){None=>Ok(false),Some(id)=>match node(g,*id)?{Node::Bool(b)=>Ok(*b),Node::Int(0)=>Ok(false),Node::Int(1)=>Ok(true),_=>Err(bad())}}
}
fn quote(out:&mut String,s:&str)->R<()>{
    out.push('"');
    for c in s.chars(){match c{'"'=>out.push_str("\\\""),'\\'=>out.push_str("\\\\"),'\n'=>out.push_str("\\n"),'\r'=>out.push_str("\\r"),'\t'=>out.push_str("\\t"),c if c.is_control()=>out.push_str(&format!("\\u{:04x}",u32::from(c))),c=>out.push(c)}
        if out.len()>MAX_VALUE{return Err("Classic FSD JSON value limit".into());}
    }
    out.push('"');Ok(())
}
fn literal(g:&Graph,id:usize,out:&mut String,depth:usize,budget:&mut usize)->R<()>{
    if depth>DEPTH||*budget==0{return Err(bad());}*budget-=1;
    match node(g,id)?{
        Node::None=>out.push_str("null"),
        Node::Bool(b)=>out.push_str(if *b{"true"}else{"false"}),
        Node::Int(n)=>out.push_str(&n.to_string()),
        Node::Float(n) if n.is_finite()=>out.push_str(&n.to_string()),
        Node::Text(s)=>quote(out,s)?,
        Node::List(xs)|Node::Tuple(xs)=>{out.push('[');for (i,&x) in xs.iter().enumerate(){if i>0{out.push(',');}literal(g,x,out,depth+1,budget)?;}out.push(']');}
        Node::Dict(xs)=>{
            out.push('{');let mut seen=BTreeSet::new();
            for (i,p) in xs.chunks_exact(2).enumerate(){if i>0{out.push(',');}
                let key=match node(g,p[0])?{Node::Text(s)=>s.clone(),Node::Int(n)=>n.to_string(),_=>return Err(bad())};
                if !seen.insert(key.clone()){return Err(bad());}quote(out,&key)?;out.push(':');literal(g,p[1],out,depth+1,budget)?;
            }out.push('}');
        }
        _=>return Err(bad())
    }
    if out.len()>MAX_VALUE{return Err(bad());}Ok(())
}
// YAML/pickle enum labels are scalar keys, not necessarily strings.
enum EnumLabel{Text(String),Bool(bool),Int(i64),Null,Float(f64)}
impl EnumLabel{
    fn from_node(n:&Node)->R<Self>{match n{
        Node::Text(s)=>Ok(Self::Text(s.clone())),Node::Bool(b)=>Ok(Self::Bool(*b)),
        Node::Int(i)=>Ok(Self::Int(*i)),Node::None=>Ok(Self::Null),
        Node::Float(v) if v.is_finite()=>Ok(Self::Float(*v)),
        _=>Err("Enum label is not a supported scalar key".into())
    }}
    fn json(&self,out:&mut String)->R<()>{match self{
        Self::Text(s)=>quote(out,s),Self::Bool(b)=>{out.push_str(if *b{"true"}else{"false"});Ok(())},
        Self::Int(n)=>{out.push_str(&n.to_string());Ok(())},Self::Null=>{out.push_str("null");Ok(())},
        Self::Float(n)=>{out.push_str(&n.to_string());Ok(())}
    }}
    fn scalar(&self)->String{match self{
        Self::Text(s)=>s.clone(),Self::Bool(b)=>u8::from(*b).to_string(),Self::Int(n)=>n.to_string(),
        Self::Null=>String::new(),Self::Float(n)=>n.to_string()
    }}
}
fn enum_number(n:&Node)->R<i64>{match n{
    Node::Int(v)=>Ok(*v),Node::Bool(b)=>Ok(i64::from(*b)),
    _=>Err("Enum numeric value is not an integer or boolean".into())
}}
enum Shape{
    Int(bool),Float(bool),Bool,Text(bool),Enum(usize,bool,BTreeMap<u32,EnumLabel>),
    Vector(usize,bool,Vec<(String,usize)>),Union(Vec<Schema>),
    List{item:Box<Schema>,length:Option<usize>,fixed:bool},
    Dict{value:Box<Schema>,sized:bool,key_footer:Option<Box<Schema>>,secondary:Option<Box<Secondary>>},
    Object{fields:Vec<Field>,fixed_end:usize,variable:Vec<usize>,has_mask:bool},
}
struct Schema{size:Option<usize>,shape:Shape}
struct Secondary{lookup:Schema,parts:BTreeMap<u32,Schema>,names:BTreeMap<String,Vec<u32>>}
struct Field{name:String,schema:Schema,offset:Option<usize>,mask:Option<u64>,default:Option<String>}
const INT_TYPES:[&str;19]=["int","typeID","localizationID","npcTag","deploymentType","npcEnemyFleetTypeID","groupBehaviorTreeID","npcCorporationID","spawnTableID","npcFleetCounterTableID","dungeonID","typeListID","npcFleetTypeID","metaGroupID","fsdReference","raceID","marketGroupID","ShipGroupID","certificateTemplateID"];
fn compile(g:&Graph,id:usize,depth:usize,budget:&mut usize)->R<Schema>{
    if depth>DEPTH||*budget==0{return Err("Classic schema complexity limit".into());}*budget-=1;
    let m=map(g,id)?;
    let t=strval(g,get(&m,"type")?)?;
    let size=optnat(g,&m,"size")?;
    if size.is_some_and(|n|n==0||n>CAP as usize){return Err(bad());}
    let double=match m.get("precision"){None=>false,Some(id)=>match strval(g,*id)?{"single"=>false,"double"=>true,_=>return Err(bad())}};
    let shape=(||->R<Shape>{Ok(if INT_TYPES.contains(&t)||t=="factionID"{
        let unsigned=m.get("min").map(|id|number(g,*id)).transpose()?.is_some_and(|n|n>=0.0)||
            m.get("exclusiveMin").map(|id|number(g,*id)).transpose()?.is_some_and(|n|n>=-1.0);
        Shape::Int(unsigned)
    }else{match t{
        "float"=>Shape::Float(double),"bool"=>Shape::Bool,"string"|"resPath"|"unicode"=>Shape::Text(t=="unicode"),
        "enum"=>{
            let max=enum_number(node(g,get(&m,"maxEnumValue")?)?).map_err(|e|format!("maxEnumValue: {e}"))?;
            if max<0||max>u32::MAX as i64{return Err("Enum maxEnumValue outside u32 range".into());}
            let width=if max<=255{1}else if max<=65536{2}else{4};
            let raw=flag(g,&m,"readEnumValue").map_err(|e|format!("readEnumValue: {e}"))?;
            let mut values=BTreeMap::new();
            // Legacy _enum returns immediately in numeric mode; otherwise it
            // returns the first matching label, allowing aliases.
            if !raw{
                for (i,p) in pairs(g,get(&m,"values")?)?.chunks_exact(2).enumerate(){
                    let name=EnumLabel::from_node(node(g,p[0])?).map_err(|e|format!("enum entry {i} label: {e}"))?;
                    let v=enum_number(node(g,p[1])?).map_err(|e|format!("enum entry {i} value: {e}"))?;
                    // Negative labels cannot match an unsigned stored enum.
                    if let Ok(v)=u32::try_from(v){values.entry(v).or_insert(name);}
                }
            }Shape::Enum(width,raw,values)
        }
        "vector2"|"vector3"|"vector4"|"color"=>{
            let n=match t{"vector2"=>2,"vector3"=>3,_=>4};let mut aliases=Vec::new();
            if let Some(id)=m.get("aliases"){for (name,x) in map(g,*id)?{let i=natural(g,x)?;if i>=n{return Err(bad());}aliases.push((name,i));}}
            Shape::Vector(n,double,aliases)
        }
        "union"=>{
            let mut options=Vec::new();
            for &id in seq(g,get(&m,"optionTypes")?)?{options.push(compile(g,id,depth+1,budget)?);}
            Shape::Union(options)
        }
        "list"=>{
            let item=compile(g,get(&m,"itemTypes")?,depth+1,budget)?;
            let fixed=m.contains_key("fixedItemSize");
            if fixed&&item.size.is_none(){return Err(bad());}
            Shape::List{item:Box::new(item),length:optnat(g,&m,"length")?,fixed}
        }
        "dict"=>{
            let key=map(g,get(&m,"keyTypes")?)?;
            let kind=strval(g,get(&key,"type")?)?;
            let key_footer=if kind=="int"{None}else if matches!(kind,"string"|"unicode"|"resPath"){
                Some(Box::new(compile(g,get(&m,"keyFooter")?,depth+1,budget).map_err(|e|format!("dictionary keyFooter: {e}"))?))
            }else{return Err(format!("Unsupported classic dictionary key kind: {kind}"));};
            let secondary=if flag(g,&m,"multiIndex")?{
                let lookup=compile(g,get(&m,"subIndexOffsetLookup")?,depth+1,budget)?;
                let mut parts=BTreeMap::new();
                for pair in pairs(g,get(&m,"indexableSchemas")?)?.chunks_exact(2){
                    let id=u32::try_from(intval(g,pair[0])?).map_err(|_|bad())?;
                    let schema=compile(g,pair[1],depth+1,budget)?;
                    if !matches!(&schema.shape,Shape::Dict{secondary:None,..})||parts.insert(id,schema).is_some(){return Err("Unsupported secondary index schema".into());}
                }
                let mut names=BTreeMap::new();
                for (name,id) in map(g,get(&m,"indexNameToIds")?)?{
                    if name.len()>256||name.contains(['\r','\n','\t']){return Err(bad());}
                    let ids=seq(g,id)?.iter().map(|&id|u32::try_from(intval(g,id)?).map_err(|_|bad())).collect::<R<Vec<_>>>()?;
                    if ids.is_empty()||ids.iter().any(|i|!parts.contains_key(i))||ids.iter().collect::<BTreeSet<_>>().len()!=ids.len(){return Err(bad());}
                    names.insert(name,ids);
                }
                if parts.len()>1024||names.len()>1024{return Err(bad());}
                Some(Box::new(Secondary{lookup,parts,names}))
            }else{None};
            let footer=map(g,get(&m,"keyFooter")?)?;
            let item=map(g,get(&footer,"itemTypes")?)?;
            let attrs=map(g,get(&item,"attributes")?)?;
            Shape::Dict{value:Box::new(compile(g,get(&m,"valueTypes")?,depth+1,budget)?),sized:attrs.contains_key("size"),key_footer,secondary}
        }
        "object"=>{
            let attrs=map(g,get(&m,"attributes")?)?;
            let offsets=map(g,get(&m,"constantAttributeOffsets")?)?;
            let masks=match m.get("optionalValueLookups"){None=>BTreeMap::new(),Some(id) if matches!(node(g,*id)?,Node::None)=>BTreeMap::new(),Some(id)=>map(g,*id)?};
            let fixed_end=if let Some(n)=size{n}else{optnat(g,&m,"endOfFixedSizeData")?.unwrap_or(0)};
            let mut fields=Vec::new();
            for (name,id) in attrs{
                let sub=map(g,id)?;
                let offset=offsets.get(&name).map(|x|natural(g,*x)).transpose()?;
                let mask=masks.get(&name).map(|x|intval(g,*x).and_then(|v|u64::try_from(v).map_err(|_|bad()))).transpose()?;
                if offset.is_some_and(|o|o>=fixed_end)||mask==Some(0){return Err(bad());}
                let default=if let Some(&x)=sub.get("default"){let mut s=String::new();let mut left=10000;literal(g,x,&mut s,0,&mut left)?;Some(s)}else{None};
                let schema=compile(g,id,depth+1,budget).map_err(|e|format!("schema attribute {name}: {e}"))?;
                if let (Some(o),Some(n))=(offset,schema.size){if add(o,n)?>fixed_end{return Err(bad());}}
                fields.push(Field{name,schema,offset,mask,default});
            }
            let mut variable=Vec::new();
            if size.is_none(){
                for &x in seq(g,get(&m,"attributesWithVariableOffsets")?)?{
                    let name=strval(g,x)?;
                    let i=fields.iter().position(|f|f.name==name&&f.offset.is_none()).ok_or_else(bad)?;
                    if variable.contains(&i){return Err(bad());}variable.push(i);
                }
            }
            // The legacy mapping exposes only stored attributes or defaults. A
            // declared but unstored attribute is absent, not malformed data.
            Shape::Object{fields,fixed_end,variable,has_mask:!masks.is_empty()}
        }
        _=>return Err(format!("Unsupported classic schema node {t}"))
    }})})().map_err(|e|format!("schema node {t}: {e}"))?;
    Ok(Schema{size,shape})
}
fn float(d:&[u8],double:bool)->R<f64>{
    let n=if double{f64::from_bits(u64_at(d,0)?)}else{f64::from(f32::from_bits(u32_at(d,0)?))};
    if n.is_finite(){Ok(n)}else{Err("Non-finite classic FSD scalar".into())}
}
// Integer dictionary footer. Bound every value by its explicit size or
// the following physical offset, rather than by the whole resource.
fn dict_rows(d:&[u8],sized:bool)->R<Vec<(i32,usize,usize)>>{
    let end=at(d,0)?;
    let footer_size=at(d,end)?;
    let start=end.checked_sub(footer_size).ok_or_else(bad)?;
    if start<4{return Err(bad());}
    let footer=span(d,start,footer_size)?;
    let n=at(footer,0)?;
    let stride=if sized{12}else{8};
    if n>ITEMS||add(4,mul(n,stride)?)?!=footer.len(){return Err(bad());}
    let mut rows=Vec::with_capacity(n);let mut physical=BTreeSet::new();let mut last=None;
    for i in 0..n{
        let p=4+i*stride;
        let k=u32_at(footer,p)? as i32;
        if last.is_some_and(|x|x>=k){return Err(bad());}last=Some(k);
        let v=add(4,at(footer,p+4)?)?;
        if v>=start||!physical.insert(v){return Err(bad());}
        let size=if sized{at(footer,p+8)?}else{0};
        rows.push((k,v,size));
    }
    for (_,v,size) in &mut rows{
        let limit=physical.range((std::ops::Bound::Excluded(*v),std::ops::Bound::Unbounded)).next().copied().unwrap_or(start);
        if *size==0{*size=limit-*v;}
        if add(*v,*size)?>limit{return Err(bad());}
    }
    Ok(rows)
}
#[derive(Clone,Debug,PartialEq,Eq,PartialOrd,Ord)]
enum DictKey{Int(i32),Text(String)}
impl DictKey{
    fn json(&self,out:&mut String)->R<()>{match self{Self::Int(k)=>{out.push_str(&k.to_string());Ok(())},Self::Text(k)=>quote(out,k)}}
    fn object_key(&self)->String{match self{Self::Int(k)=>k.to_string(),Self::Text(k)=>k.clone()}}
}
// Generic key footers are ordinary FSD lists of row objects. Offsets remain
// relative to the enclosing dictionary's value area (+4), not the footer.
fn key_entries(footer:&[u8],sized:bool,key_footer:Option<&Schema>)->R<Vec<(DictKey,usize,usize)>>{
    if let Some(schema)=key_footer{
        let entries=View::Data(schema,footer).list().map_err(|e|format!("string footer list: {e}"))?;
        if entries.len()>ITEMS{return Err(bad());}
        let mut rows=Vec::with_capacity(entries.len());
        for (i,entry) in entries.into_iter().enumerate(){
            let key=entry.field("key").and_then(|v|v.ok_or_else(bad)).and_then(View::scalar).map_err(|e|format!("string footer entry {i} key: {e}"))?;
            if key.len()>MAX_VALUE{return Err(bad());}
            rows.push((DictKey::Text(key),add(4,entry.id("offset")? as usize)?,if sized{entry.id("size")? as usize}else{0}));
        }Ok(rows)
    }else{
        let n=at(footer,0)?;let stride=if sized{12}else{8};
        if n>ITEMS||add(4,mul(n,stride)?)?!=footer.len(){return Err(bad());}
        (0..n).map(|i|{let p=4+i*stride;Ok((DictKey::Int(u32_at(footer,p)? as i32),add(4,at(footer,p+4)?)?,if sized{at(footer,p+8)?}else{0}))}).collect()
    }
}
fn bounded_key_entries(footer:&[u8],sized:bool,key_footer:Option<&Schema>,limit:usize,primary:bool)->R<Vec<(DictKey,usize,usize)>>{
    let mut rows=key_entries(footer,sized,key_footer)?;
    let mut physical=BTreeSet::new();let mut keys=BTreeSet::new();
    for(k,p,_)in &rows{
        if *p>=limit||*p<4{return Err("Dictionary value offset outside data area".into());}
        if primary&&!keys.insert(k){return Err("Duplicate primary dictionary key".into());}
        physical.insert(*p);
    }
    for(_,p,n)in &mut rows{
        let next=physical.range((std::ops::Bound::Excluded(*p),std::ops::Bound::Unbounded)).next().copied().unwrap_or(limit);
        if *n==0{*n=next-*p;}if add(*p,*n)?>next{return Err(bad());}
    }Ok(rows)
}
fn generic_rows(d:&[u8],sized:bool,key_footer:Option<&Schema>)->R<Vec<(DictKey,usize,usize)>>{
    // Keep the original integer reader for the established runtime projections.
    if key_footer.is_none(){return Ok(dict_rows(d,sized)?.into_iter().map(|(k,p,n)|(DictKey::Int(k),p,n)).collect());}
    let end=at(d,0)?;let size=at(d,end)?;let start=end.checked_sub(size).ok_or_else(bad)?;
    if start<4{return Err(bad());}
    bounded_key_entries(span(d,start,size)?,sized,key_footer,start,true)
}
fn physical_spans(d:&[u8],base:usize,offsets:&[usize])->R<Vec<(usize,usize)>>{
    if base>d.len()||offsets.iter().any(|&p|p<base||p>d.len()){return Err("Classic value offset outside containing data".into());}
    let physical=offsets.iter().copied().collect::<BTreeSet<_>>();
    Ok(offsets.iter().map(|&p|{let end=physical.range((std::ops::Bound::Excluded(p),std::ops::Bound::Unbounded)).next().copied().unwrap_or(d.len());(p,end-p)}).collect())
}
fn list_spans(d:&[u8],base:usize,n:usize)->R<Vec<(usize,usize)>>{
    let start=add(base,mul(n,4)?)?;span(d,0,start)?;
    let offsets=(0..n).map(|i|at(d,base+i*4)).collect::<R<Vec<_>>>()?;
    physical_spans(d,start,&offsets).map_err(|e|format!("variable list: {e}"))
}
fn object_spans(d:&[u8],fixed_end:usize,present:&[usize])->R<Vec<(usize,usize)>>{
    let table=add(fixed_end,8)?;let base=add(table,mul(present.len(),4)?)?;span(d,0,base)?;
    let offsets=(0..present.len()).map(|i|add(base,at(d,table+i*4)?)).collect::<R<Vec<_>>>()?;
    physical_spans(d,base,&offsets).map_err(|e|format!("variable object: {e}"))
}
fn decode(s:&Schema,d:&[u8],out:&mut String,depth:usize,budget:&mut usize)->R<()>{
    if depth>DEPTH||*budget==0||out.len()>MAX_VALUE{return Err("Classic value complexity limit".into());}*budget-=1;
    let d=if let Some(n)=s.size{span(d,0,n)?}else{d};
    match &s.shape{
        Shape::Int(unsigned)=>{let n=u32_at(d,0)?;out.push_str(&if *unsigned{n.to_string()}else{(n as i32).to_string()});}
        Shape::Float(double)=>out.push_str(&float(d,*double)?.to_string()),
        Shape::Bool=>out.push_str(match span(d,0,1)?[0]{0=>"false",255=>"true",_=>return Err(bad())}),
        Shape::Text(strict)=>{
            let n=at(d,0)?;if n>MAX_VALUE{return Err(bad());}let b=span(d,4,n)?;
            if *strict{quote(out,std::str::from_utf8(b).map_err(|_|bad())?)?;}else{quote(out,&String::from_utf8_lossy(b))?;}
        }
        Shape::Enum(width,raw,names)=>{
            let b=span(d,0,*width)?;let mut n=[0;4];n[..*width].copy_from_slice(b);let n=u32::from_le_bytes(n);
            if let Some(label)=names.get(&n).filter(|_|!*raw){label.json(out)?;}else{out.push_str(&n.to_string());}
        }
        Shape::Vector(n,double,aliases)=>{
            let width=if *double{8}else{4};
            if aliases.is_empty(){out.push('[');for i in 0..*n{if i>0{out.push(',');}out.push_str(&float(span(d,i*width,width)?,*double)?.to_string());}out.push(']');}
            else{out.push('{');for (i,(name,idx)) in aliases.iter().enumerate(){if i>0{out.push(',');}quote(out,name)?;out.push(':');out.push_str(&float(span(d,idx*width,width)?,*double)?.to_string());}out.push('}');}
        }
        Shape::Union(options)=>decode(options.get(at(d,0)?).ok_or_else(bad)?,d.get(4..).ok_or_else(bad)?,out,depth+1,budget)?,
        Shape::List{item,length,fixed}=>{
            let (n,base)=match length{Some(n)=>(*n,0),None=>(at(d,0)?,4)};
            if n>ITEMS||n>*budget{return Err(bad());}out.push('[');
            if *fixed{
                let size=item.size.ok_or_else(bad)?;span(d,base,mul(n,size)?)?;
                for i in 0..n{if i>0{out.push(',');}decode(item,span(d,base+i*size,size)?,out,depth+1,budget)?;}
            }else{
                for (i,(p,len)) in list_spans(d,base,n)?.into_iter().enumerate(){
                    if i>0{out.push(',');}decode(item,span(d,p,len)?,out,depth+1,budget).map_err(|e|format!("list entry {i}: {e}"))?;
                }
            }out.push(']');
        }
        Shape::Dict{value,sized,key_footer,..}=>{
            let rows=generic_rows(d,*sized,key_footer.as_deref())?;
            if rows.len()>*budget{return Err(bad());}out.push('{');
            for (i,(k,p,n)) in rows.into_iter().enumerate(){if i>0{out.push(',');}quote(out,&k.object_key())?;out.push(':');decode(value,span(d,p,n)?,out,depth+1,budget)?;}out.push('}');
        }
        Shape::Object{fields,fixed_end,variable,has_mask}=>{
            span(d,0,*fixed_end)?;
            let mut offsets=BTreeMap::new();
            if s.size.is_none(){
                let mask=if *has_mask{u64_at(d,*fixed_end)?}else{0};
                let present=variable.iter().copied().filter(|i|fields[*i].mask.is_none_or(|m|mask&m!=0)).collect::<Vec<_>>();
                for (&index,range) in present.iter().zip(object_spans(d,*fixed_end,&present)?){offsets.insert(index,range);}
            }
            out.push('{');let mut first=true;
            for (i,f) in fields.iter().enumerate(){
                let data=if let Some(p)=f.offset{
                    let end=fields.iter().filter_map(|x|x.offset).filter(|x|*x>p).min().unwrap_or(*fixed_end);
                    Some(span(d,p,end-p)?)
                }else if let Some((p,n))=offsets.get(&i){Some(span(d,*p,*n)?)}else{None};
                if data.is_none()&&f.default.is_none(){continue;}
                if !first{out.push(',');}first=false;quote(out,&f.name)?;out.push(':');
                if let Some(data)=data{decode(&f.schema,data,out,depth+1,budget).map_err(|e|format!("attribute {}: {e}",f.name))?;}else if let Some(v)=&f.default{out.push_str(v);}
            }out.push('}');
        }
    }
    if out.len()>MAX_VALUE{return Err("Classic FSD output value exceeds limit".into());}Ok(())
}
// Borrow only the fields needed for runtime projection. Do not materialize
// the full classic data tree or serialize it through a JSON intermediate.
#[derive(Clone,Copy)]
enum View<'a>{Data(&'a Schema,&'a [u8]),Default(&'a str)}
impl<'a> View<'a>{
    fn field(self,name:&str)->R<Option<Self>>{
        let Self::Data(s,d)=self else{return Err(bad());};
        let Shape::Object{fields,fixed_end,variable,has_mask}=&s.shape else{return Err(bad());};
        let d=if let Some(n)=s.size{span(d,0,n)?}else{d};
        span(d,0,*fixed_end)?;
        let Some(i)=fields.iter().position(|f|f.name==name)else{return Ok(None);};
        let f=&fields[i];
        if let Some(p)=f.offset{
            let end=fields.iter().filter_map(|f|f.offset).filter(|x|*x>p).min().unwrap_or(*fixed_end);
            return Ok(Some(Self::Data(&f.schema,span(d,p,end-p)?)));
        }
        if s.size.is_none(){
            let mask=if *has_mask{u64_at(d,*fixed_end)?}else{0};
            let present=variable.iter().copied().filter(|i|fields[*i].mask.is_none_or(|m|mask&m!=0)).collect::<Vec<_>>();
            if let Some(j)=present.iter().position(|&x|x==i){
                let ranges=object_spans(d,*fixed_end,&present)?;
                let(p,len)=ranges[j];return Ok(Some(Self::Data(&f.schema,span(d,p,len)?)));
            }
        }
        Ok(f.default.as_deref().filter(|s|*s!="null").map(Self::Default))
    }
    fn scalar(self)->R<String>{
        match self{
            Self::Default(s)=>{
                if let Some(s)=s.strip_prefix('"').and_then(|s|s.strip_suffix('"')){
                    if s.contains(['\\','"']){return Err(bad());}return Ok(s.to_owned());
                }
                if matches!(s,"true"|"false"){return Ok(if s=="true"{"1"}else{"0"}.into());}
                if s.parse::<f64>().is_ok_and(f64::is_finite){return Ok(s.into());}
                Err(bad())
            }
            Self::Data(s,d)=>match &s.shape{
                Shape::Text(strict)=>{let n=at(d,0)?;let b=span(d,4,n)?;
                    if *strict{Ok(std::str::from_utf8(b).map_err(|_|bad())?.to_owned())}else{Ok(String::from_utf8_lossy(b).into_owned())}},
                Shape::Enum(width,raw,names)=>{
                    let b=span(d,0,*width)?;let mut n=[0;4];n[..*width].copy_from_slice(b);let n=u32::from_le_bytes(n);
                    Ok(if !raw{names.get(&n).map(EnumLabel::scalar).unwrap_or_else(||n.to_string())}else{n.to_string()})
                }
                Shape::Bool=>Ok(match span(d,0,1)?[0]{0=>"0",255=>"1",_=>return Err(bad())}.into()),
                Shape::Int(unsigned)=>{let n=u32_at(d,0)?;Ok(if *unsigned{n.to_string()}else{(n as i32).to_string()})},
                Shape::Float(double)=>Ok(float(d,*double)?.to_string()),
                _=>Err(bad())
            }
        }
    }
    fn get(self,key:&str)->R<String>{self.field(key)?.map(Self::scalar).transpose().map(Option::unwrap_or_default)}
    fn id(self,key:&str)->R<u32>{self.get(key)?.parse().map_err(|_|bad())}
    fn optional_id(self,key:&str)->R<u32>{let s=self.get(key)?;if s.is_empty(){Ok(0)}else{s.parse().map_err(|_|bad())}}
    fn real(self,key:&str)->R<f64>{let s=self.get(key)?;let v=s.parse::<f64>().map_err(|_|bad())?;if v.is_finite(){Ok(v)}else{Err(bad())}}
    fn optional_real(self,key:&str)->R<f64>{if self.field(key)?.is_none(){Ok(0.0)}else{self.real(key)}}
    fn truth(self,key:&str)->R<&'static str>{Ok(match self.get(key)?.as_str(){""|"0"=>"0","1"=>"1",_=>return Err(bad())})}
    fn entries(self)->R<Vec<(u32,Self)>>{
        match self{
            Self::Default("{}")=>Ok(Vec::new()),
            Self::Data(s,d)=>{
                let Shape::Dict{value,sized,key_footer:None,..}=&s.shape else{return Err("Expected integer dictionary for runtime projection".into());};
                dict_rows(d,*sized)?.into_iter().map(|(k,p,n)|Ok((u32::try_from(k).map_err(|_|bad())?,Self::Data(value,span(d,p,n)?)))).collect()
            },_=>Err(bad())
        }
    }
    fn children(self,key:&str)->R<Vec<(u32,Self)>>{self.field(key)?.map(Self::entries).transpose().map(Option::unwrap_or_default)}
    fn list(self)->R<Vec<Self>>{
        match self{
            Self::Default("[]")=>Ok(Vec::new()),
            Self::Data(s,d)=>{
                let Shape::List{item,length,fixed}=&s.shape else{return Err(bad());};
                let(n,base)=match length{Some(n)=>(*n,0),None=>(at(d,0)?,4)};
                if n>ITEMS{return Err(bad());}
                let mut out=Vec::with_capacity(n);
                if *fixed{let size=item.size.ok_or_else(bad)?;span(d,base,mul(n,size)?)?;
                    for i in 0..n{out.push(Self::Data(item,span(d,base+i*size,size)?));}}
                else{for(p,len)in list_spans(d,base,n)?{out.push(Self::Data(item,span(d,p,len)?));}}
                Ok(out)
            },_=>Err(bad())
        }
    }
    fn xyz(self)->R<[f64;3]>{
        if let Self::Data(s,d)=self{
            if let Shape::Vector(n,double,aliases)=&s.shape{
                if *n!=3{return Err(bad());}let width=if *double{8}else{4};let mut out=[0.0;3];
                for (i,key) in ["x","y","z"].iter().enumerate(){
                    let j=if aliases.is_empty(){i}else{aliases.iter().find(|(k,_)|k.as_str()==*key).ok_or_else(bad)?.1};
                    out[i]=float(span(d,j*width,width)?,*double)?;
                }return Ok(out)
            }
        }
        Ok([self.real("x")?,self.real("y")?,self.real("z")?])
    }
    fn position(self)->R<[f64;3]>{self.field("position")?.map(Self::xyz).transpose().map(|v|v.unwrap_or([0.0;3]))}
}
fn embedded(raw:&[u8])->R<(Schema,&[u8])>{
    let n=at(raw,0)?;if n==0||n>8*1024*1024{return Err(bad());}
    let (g,id)=parse_schema(span(raw,4,n)?)?;
    let mut budget=100000;
    let s=compile(&g,id,0,&mut budget)?;
    Ok((s,raw.get(add(4,n)?..).ok_or_else(bad)?))
}
// Secondary footer locations and values are relative to the containing
// dictionary. A footer cannot overlap the lookup or another footer.
fn secondary_entries<'a>(schema:&'a Schema,d:&'a[u8])->R<Vec<(String,DictKey,View<'a>)>>{
    let Shape::Dict{secondary:Some(sec),..}=&schema.shape else{return Ok(Vec::new());};
    let end=at(d,0)?;let footer_size=at(d,end)?;
    let footer=end.checked_sub(footer_size).ok_or_else(bad)?;
    let lut_size_at=footer.checked_sub(4).ok_or_else(bad)?;
    let lut_start=lut_size_at.checked_sub(at(d,lut_size_at)?).ok_or_else(bad)?;
    if lut_start<4{return Err(bad());}
    let lookup=View::Data(&sec.lookup,span(d,lut_start,lut_size_at-lut_start)?).entries()?;
    let mut ranges=BTreeMap::new();let mut intervals=Vec::new();
    for (id,row) in lookup{
        let start=row.id("offset")? as usize;
        let n=row.id("size")? as usize;let stop=add(start,n)?;
        if start<4||n<4||stop>lut_start||!sec.parts.contains_key(&id)||ranges.insert(id,(start,n)).is_some(){return Err("Invalid secondary footer span".into());}
        intervals.push((start,stop));
    }
    intervals.sort_unstable();
    if intervals.windows(2).any(|v|v[0].1>v[1].0){return Err("Overlapping secondary index footers".into());}
    let value_limit=intervals.first().map(|v|v.0).unwrap_or(lut_start);
    let mut output=Vec::new();
    for (name,ids) in &sec.names{
        for id in ids{
            let(start,n)=*ranges.get(id).ok_or("Missing secondary index lookup entry")?;
            let part=sec.parts.get(id).ok_or_else(bad)?;
            let Shape::Dict{value,sized,key_footer,..}=&part.shape else{return Err(bad());};
            let entries=bounded_key_entries(span(d,start,n)?,*sized,key_footer.as_deref(),value_limit,false).map_err(|e|format!("secondary index {name} id={id}: {e}"))?;
            if output.len().saturating_add(entries.len())>ITEMS{return Err(bad());}
            for(key,off,n)in entries{output.push((name.clone(),key,View::Data(value,span(d,off,n)?)));}
        }
    }
    Ok(output)
}
fn write_secondary(schema:&Schema,d:&[u8],out:&mut impl Write)->R<usize>{
    let entries=secondary_entries(schema,d)?;
    let mut bytes=0u64;
    for (name,key,view) in &entries{
        let View::Data(s,data)=view else{return Err(bad());};
        let mut line=String::from("[");quote(&mut line,name)?;line.push(',');key.json(&mut line)?;line.push(',');
        let mut budget=ITEMS;decode(s,data,&mut line,0,&mut budget).map_err(|e|format!("secondary index {name} value: {e}"))?;line.push(']');
        bytes=bytes.checked_add(line.len() as u64+1).ok_or_else(bad)?;
        if bytes>OUTPUT{return Err("Secondary index output limit".into());}
        writeln!(out,"{line}").map_err(|e|e.to_string())?;
    }
    Ok(entries.len())
}
fn extract(raw:&[u8],out:&mut impl Write)->R<usize>{
    let (schema,data)=embedded(raw)?;
    extract_rows(&schema,data,out)
}
fn extract_rows(schema:&Schema,data:&[u8],out:&mut impl Write)->R<usize>{
    let Shape::Dict{value,sized,key_footer,..}=&schema.shape else{return Err("Classic table root is not a dictionary".into());};
    let rows=generic_rows(data,*sized,key_footer.as_deref()).map_err(|e|format!("primary dictionary footer: {e}"))?;
    let mut bytes=0u64;
    for (i,(key,offset,size)) in rows.iter().enumerate(){
        let mut json=String::from("[");key.json(&mut json)?;json.push(',');let mut budget=ITEMS;
        decode(value,span(data,*offset,*size)?,&mut json,0,&mut budget).map_err(|e|format!("primary row {i} offset={offset} size={size}: {e}"))?;json.push(']');
        bytes=bytes.checked_add(json.len() as u64+1).ok_or_else(bad)?;
        if bytes>OUTPUT{return Err("Classic table output exceeds limit".into());}
        writeln!(out,"{json}").map_err(|e|e.to_string())?;
    }Ok(rows.len())
}
pub(super) fn load(client:&Path,resource:&str)->R<(Vec<u8>,String)>{
    let mut reader=BufReader::new(File::open(rel_path(client,"resfileindex.txt")?).map_err(|e|e.to_string())?);
    let mut line=String::new();let mut pin=None;
    for i in 0..=5_000_000{
        line.clear();let n=(&mut reader).take(65537).read_line(&mut line).map_err(|_|bad())?;
        if n==0{break;}if n>65536||i==5_000_000{return Err(bad());}
        let cols:Vec<_>=line.trim().split(',').collect();
        if cols.first()!=Some(&resource){continue;}
        if cols.len()!=5||pin.is_some()||cols[2].len()!=32||!cols[2].bytes().all(|b|b.is_ascii_hexdigit()){return Err(bad());}
        let size=cols[3].parse::<u64>().map_err(|_|bad())?;
        if size==0||size>CAP{return Err(bad());}
        pin=Some((cols[1].to_owned(),cols[2].to_owned(),size));
    }
    let (rel,md5,size)=pin.ok_or("Classic resource absent")?;
    let resources=client.parent().ok_or_else(bad)?.join("ResFiles");unlinked(&resources)?;
    let mut bytes=Vec::new();
    File::open(rel_path(&resources,&rel)?).map_err(|_|bad())?.take(size+1).read_to_end(&mut bytes).map_err(|_|bad())?;
    if bytes.len() as u64!=size||!super::md5::digest(bytes.as_slice()).map_err(|_|bad())?.eq_ignore_ascii_case(&md5){return Err("Classic resource hash or length mismatch".into());}
    Ok((bytes,md5))
}
pub(super) fn run(root:&Path,client:&Path,id:&str)->R<()>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid classic preview ID".into());}
    super::client_verify::verify_manifest(root,client)?;
    super::client_maintenance::closed_ports()?;
    unlinked(root)?;
    let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let name=format!("semantic-classic-{id}");let final_dir=out.join(&name);let stage=out.join(format!("{name}.pending"));
    fresh(&final_dir)?;fresh(&stage)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let mut receipt=String::from("classic-preview-1\nbuild\t3720952\n");
    for resource in RESOURCES{
        let (raw,md5)=load(client,resource)?;
        let filename=format!("{}.jsonl",resource.strip_prefix("res:/staticdata/").ok_or_else(bad)?.strip_suffix(".static").ok_or_else(bad)?);
        let mut w=BufWriter::new(OpenOptions::new().write(true).create_new(true).open(stage.join(&filename)).map_err(|e|e.to_string())?);
        let rows=extract(&raw,&mut w).map_err(|e|format!("{resource}: {e}"))?;
        w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
        receipt.push_str(&format!("file\t{filename}\t{rows}\t{}\t{md5}\n",digest(&stage,&filename)?));
        println!("Classic preview: {filename}, {rows} primary rows");
    }
    for stem in SIDECARS{
        let (raw,md5)=load(client,&format!("res:/staticdata/{stem}.static"))?;
        let (schema_bytes,schema_md5)=load(client,&format!("res:/staticdata/{stem}.schema"))?;
        let (graph,root)=super::semantic_yaml::parse(&schema_bytes)?;
        let schema=compile(&graph,root,0,&mut 100000)?;
        let filename=format!("{stem}.jsonl");
        let mut w=BufWriter::new(OpenOptions::new().write(true).create_new(true).open(stage.join(&filename)).map_err(|e|e.to_string())?);
        let rows=extract_rows(&schema,&raw,&mut w).map_err(|e|format!("{stem}: {e}"))?;
        w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
        receipt.push_str(&format!("file\t{filename}\t{rows}\t{}\t{md5}\nschema\t{stem}\t{schema_md5}\n",digest(&stage,&filename)?));
        println!("Classic sidecar preview: {filename}, {rows} primary rows");
    }
    let mut w=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    w.write_all(receipt.as_bytes()).and_then(|_|w.sync_all()).map_err(|e|e.to_string())?;drop(w);
    fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Classic FSD preview completed: out/{name}. Not a runtime bundle.");Ok(())
}
// Own each table's bytes for its borrowing views. Sidecar schemas are
// compiled separately; the actual resource bytes stay in their original layout.
struct Source{schema:Schema,raw:Vec<u8>,offset:usize,pins:Vec<(String,String)>}
impl Source{
    fn open(client:&Path,stem:&str,sidecar:bool)->R<Self>{
        Self::open_inner(client,stem,sidecar).map_err(|e|format!("classic {stem} source/schema: {e}"))
    }
    fn open_inner(client:&Path,stem:&str,sidecar:bool)->R<Self>{
        let res=format!("res:/staticdata/{stem}.static");
        let (raw,md5)=load(client,&res)?;let mut pins=vec![(res,md5)];
        let (schema,offset)=if sidecar{
            let res=format!("res:/staticdata/{stem}.schema");let (bytes,md5)=load(client,&res)?;
            let (g,id)=super::semantic_yaml::parse(&bytes)?;pins.push((res,md5));(compile(&g,id,0,&mut 100000)?,0)
        }else{let (s,d)=embedded(&raw)?;(s,raw.len()-d.len())};
        Ok(Self{schema,raw,offset,pins})
    }
    fn view(&self)->View<'_>{View::Data(&self.schema,&self.raw[self.offset..])}
}
struct Tsv{w:BufWriter<File>,rows:usize,bytes:u64}
impl Tsv{
    fn new(dir:&Path,name:&str,header:&str)->R<Self>{
        let path=dir.join(name);fresh(&path)?;
        let mut t=Self{w:BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|e.to_string())?),rows:0,bytes:0};
        t.line(header,false)?;Ok(t)
    }
    fn line(&mut self,s:&str,data:bool)->R<()>{
        self.bytes=self.bytes.checked_add(s.len() as u64+1).ok_or_else(bad)?;
        if self.bytes>OUTPUT||self.rows>2_000_000{return Err("Universe output limit".into());}
        writeln!(self.w,"{s}").map_err(|e|e.to_string())?;
        if data{self.rows+=1;}Ok(())
    }
    fn finish(mut self)->R<usize>{self.w.flush().and_then(|_|self.w.get_ref().sync_all()).map_err(|e|e.to_string())?;Ok(self.rows)}
}
fn first(a:String,b:String)->String{if a.is_empty(){b}else{a}}
fn clean(s:&str)->String{s.replace(['\r','\n','\t']," ")}
fn name(names:&BTreeMap<u32,String>,id:u32)->String{names.get(&id).map(|s|clean(s)).unwrap_or_default()}
fn write_area(table:&[(u32,View<'_>)],col:&str,names:&BTreeMap<u32,String>,out:&mut Tsv)->R<()>{
    for &(id,v) in table{
        let neighbours=v.field("neighbours")?.map(View::list).transpose()?.unwrap_or_default().into_iter().map(View::scalar).collect::<R<Vec<_>>>()?.join(",");
        out.line(&[id.to_string(),v.get(col)?,v.get("factionID")?,v.get("wormholeClassID")?,neighbours,name(names,v.optional_id("nameID")?)].join("\t"),true)?;
    }Ok(())
}
fn write_centers(kind:&str,table:&[(u32,View<'_>)],out:&mut Tsv)->R<()>{
    for &(id,v) in table{
        let [x,y,z]=v.field("center")?.ok_or("Missing galaxy center")?.xyz()?;
        out.line(&format!("{kind}\t{id}\t{x}\t{y}\t{z}"),true)?;
    }Ok(())
}
fn celestial(out:&mut Tsv,kind:&str,id:u32,v:View<'_>,system:u32,radius:f64,pos:[f64;3],dest:u32,dest_system:u32)->R<()>{
    let [x,y,z]=pos;let tid=v.id("typeID")?;
    out.line(&format!("{kind}\t{id}\t{tid}\t{radius:.1}\t{x:.1}\t{y:.1}\t{z:.1}\t{system}\t{dest}\t{dest_system}"),true)
}
fn stations(out:&mut Tsv,v:View<'_>,system:u32)->R<()>{
    for(id,s) in v.children("npcStations")?{celestial(out,"station",id,s,system,s.optional_real("radius")?,s.position()?,0,0)?;}Ok(())
}
fn write_celestials(content:&[(u32,View<'_>)],systems:&BTreeMap<u32,View<'_>>,radii:&BTreeMap<u32,f64>,out:&mut Tsv)->R<()>{
    let mut gates=BTreeMap::new();
    for &(sid,v) in content{
        for(id,_) in v.children("stargates")?{
            if gates.insert(id,sid).is_some(){return Err("Duplicate universe stargate ID".into());}
        }
        let info=systems.get(&sid);
        let c=info.map(|s|s.optional_id("constellationID")).transpose()?.unwrap_or(0);
        let r=info.map(|s|s.optional_id("regionID")).transpose()?.unwrap_or(0);
        out.line(&format!("#system\t{sid}\t{c}\t{r}"),false)?;
    }
    for &(sid,v) in content{
        if let Some(star)=v.field("star")?{
            celestial(out,"star",star.id("id")?,star,sid,star.optional_real("radius")?,[0.0;3],0,0)?;
            stations(out,star,sid)?;
        }
        for(pid,planet) in v.children("planets")?{
            celestial(out,"planet",pid,planet,sid,planet.optional_real("radius")?,planet.position()?,0,0)?;
            for(mid,moon) in planet.children("moons")?{
                celestial(out,"moon",mid,moon,sid,moon.optional_real("radius")?,moon.position()?,0,0)?;
                stations(out,moon,sid)?;
            }
            for(bid,belt) in planet.children("asteroidBelts")?{celestial(out,"belt",bid,belt,sid,0.0,belt.position()?,0,0)?;}
            stations(out,planet,sid)?;
        }
        for(gid,gate) in v.children("stargates")?{
            let mut radius=gate.optional_real("radius")?;
            if radius==0.0{radius=radii.get(&gate.id("typeID")?).copied().unwrap_or(0.0);}
            let dest=gate.optional_id("destination")?;
            celestial(out,"gate",gid,gate,sid,radius,gate.position()?,dest,gates.get(&dest).copied().unwrap_or(0))?;
        }
    }Ok(())
}
pub(super) fn run_universe(root:&Path,client:&Path,id:&str)->R<()>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid universe stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let regions=Source::open(client,"regions",true)?;
    let constellations=Source::open(client,"constellations",true)?;
    let systems=Source::open(client,"systems",true)?;
    let content=Source::open(client,"solarsystemcontent",false)?;
    let owning=Source::open(client,"factionsowningsolarsystems",true)?;
    let rr=regions.view().entries()?;let cr=constellations.view().entries()?;
    let sr=systems.view().entries()?;let sc=content.view().entries()?;
    let info=sr.iter().copied().collect::<BTreeMap<_,_>>();
    let owners=owning.view().list()?.into_iter().map(|v|v.scalar()?.parse::<u32>().map_err(|_|bad())).collect::<R<BTreeSet<_>>>()?;
    let mut wanted=BTreeSet::new();
    for (_,v) in rr.iter().chain(&cr){wanted.insert(v.optional_id("nameID")?);}
    for (_,v) in &sc{wanted.insert(v.optional_id("solarSystemNameID")?);}
    wanted.remove(&0);
    let(names,loc_md5,_)=super::semantic_localization::selected_messages(client,&wanted)?;
    let(radii,type_md5)=super::semantic_taxonomy::type_radii(client)?;
    unlinked(root)?;let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let label=format!("semantic-universe-{id}");let stage=out.join(format!("{label}.pending"));let final_dir=out.join(&label);
    fresh(&stage)?;fresh(&final_dir)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let dir=stage.join("universe");fs::create_dir(&dir).map_err(|e|e.to_string())?;
    let mut files=Vec::new();
    let mut w=Tsv::new(&dir,"regions.tsv","#region_id\tnebula_id\tfaction_id\twormhole_class_id\tneighbours\tname")?;
    write_area(&rr,"nebulaID",&names,&mut w)?;files.push(("regions.tsv",w.finish()?));
    let mut w=Tsv::new(&dir,"constellations.tsv","#constellation_id\tregion_id\tfaction_id\twormhole_class_id\tneighbours\tname")?;
    write_area(&cr,"regionID",&names,&mut w)?;files.push(("constellations.tsv",w.finish()?));
    let mut w=Tsv::new(&dir,"centers.tsv","#kind\tid\tx\ty\tz")?;
    write_centers("s",&sr,&mut w)?;write_centers("c",&cr,&mut w)?;write_centers("r",&rr,&mut w)?;files.push(("centers.tsv",w.finish()?));
    let mut w=Tsv::new(&dir,"systems.tsv","#system_id\tregion_id\tconstellation_id\tfaction_id\towner_faction\tsecurity\tsecurity_class\thub\tborder\tfringe\tcorridor\tregional\tinternational\twormhole_class_id\tdisallow_scanning\tdscan_range\tsun_type_id\tname")?;
    let mut effects=Tsv::new(&dir,"system-effects.tsv","#system_id\tbeacon_type_id\tsun_type_id\tsun_item_id\tx\ty\tz")?;
    for &(sid,v) in &sc{
        let s=info.get(&sid);
        let get=|key:&str|s.map(|s|s.get(key)).transpose().map(Option::unwrap_or_default);
        let faction=get("factionID")?;
        let owner=if faction.parse::<u32>().is_ok_and(|id|owners.contains(&id)){faction.clone()}else{String::new()};
        let row=[sid.to_string(),get("regionID")?,get("constellationID")?,faction,owner,v.real("security")?.to_string(),
            first(v.get("securityClass")?,get("securityClass")?),v.truth("hub")?.into(),v.truth("border")?.into(),v.truth("fringe")?.into(),v.truth("corridor")?.into(),v.truth("regional")?.into(),v.truth("international")?.into(),
            first(v.get("wormholeClassID")?,get("wormholeClassID")?),v.truth("disallowScanning")?.into(),v.get("dscanRange")?,v.get("sunTypeID")?,name(&names,v.optional_id("solarSystemNameID")?)];
        w.line(&row.join("\t"),true)?;
        if let Some(sun)=v.field("secondarySun")?{
            let beacon=sun.optional_id("effectBeaconTypeID")?;
            if beacon!=0{let [x,y,z]=sun.position()?;effects.line(&format!("{sid}\t{beacon}\t{}\t{}\t{x}\t{y}\t{z}",sun.get("typeID")?,sun.get("itemID")?),true)?;}
        }
    }
    files.push(("systems.tsv",w.finish()?));files.push(("system-effects.tsv",effects.finish()?));
    let mut w=Tsv::new(&dir,"celestials.tsv","#kind\tid\ttype_id\tradius\tx\ty\tz\tsystem\tdest\tdest_system")?;
    write_celestials(&sc,&info,&radii,&mut w)?;files.push(("celestials.tsv",w.finish()?));
    let (locator_rows,locator_pins)=super::semantic_taxonomy::dock_locator_rows(client)?;
    let mut w=Tsv::new(&dir,"dock-locators.tsv","#station_type_id\tgraphic_id\tgraphic_location_id\tcategory\tname\tpx\tpy\tpz\tdx\tdy\tdz\thull")?;
    for row in locator_rows{w.line(&row,true)?;}
    files.push(("dock-locators.tsv",w.finish()?));
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    writeln!(receipt,"runtime-universe-preview-1\nbuild\t3720952").map_err(|e|e.to_string())?;
    for src in [&regions,&constellations,&systems,&content,&owning]{for (res,md5) in &src.pins{writeln!(receipt,"input\t{res}\t{md5}").map_err(|e|e.to_string())?;}}
    writeln!(receipt,"input\tres:/staticdata/types.fsdbinary\t{type_md5}\ninput\tres:/localizationfsd/localization_fsd_en-us.pickle\t{loc_md5}").map_err(|e|e.to_string())?;
    for (stem,md5) in locator_pins{
        if stem=="types"{if md5!=type_md5{return Err("Type resource pin changed between universe readers".into());}continue;}
        writeln!(receipt,"input\tres:/staticdata/{stem}.fsdbinary\t{md5}").map_err(|e|e.to_string())?;
    }
    for (file,count) in files{let rel=format!("universe/{file}");writeln!(receipt,"file\t{rel}\t{count}\t{}",digest(&stage,&rel)?).map_err(|e|e.to_string())?;println!("{rel}: {count} rows");}
    receipt.sync_all().map_err(|e|e.to_string())?;drop(receipt);fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Seven runtime-format universe files staged in out/{label}. Full bundle publication remains separate.");Ok(())
}
// Additional sidecars remain separate from the established classic action.
pub(super) fn run_more(root:&Path,client:&Path,id:&str)->R<()>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid classic stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    unlinked(root)?;let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let label=format!("semantic-classic-more-{id}");let stage=out.join(format!("{label}.pending"));let final_dir=out.join(&label);
    fresh(&stage)?;fresh(&final_dir)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let mut receipt=String::from("classic-extra-preview-1\nbuild\t3720952\n");
    for stem in ["jumps","dialogs","factionsowningsolarsystems"]{
        let src=Source::open(client,stem,true)?;
        let filename=format!("{stem}.jsonl");
        let mut w=BufWriter::new(OpenOptions::new().write(true).create_new(true).open(stage.join(&filename)).map_err(|e|e.to_string())?);
        let n=match &src.schema.shape{
            Shape::Dict{..}=>extract_rows(&src.schema,&src.raw[src.offset..],&mut w).map_err(|e|format!("classic {stem} primary: {e}"))?,
            Shape::List{..}=>{
                let entries=src.view().list()?;let mut bytes=0u64;
                for(i,view) in entries.iter().enumerate(){
                    let View::Data(s,d)=view else{return Err(bad());};
                    let mut line=format!("[{i},");let mut budget=ITEMS;decode(s,d,&mut line,0,&mut budget)?;line.push(']');
                    bytes=bytes.checked_add(line.len() as u64+1).ok_or_else(bad)?;
                    if bytes>OUTPUT{return Err(bad());}writeln!(w,"{line}").map_err(|e|e.to_string())?;
                }entries.len()
            }
            _=>return Err("Unsupported classic sidecar root".into())
        };
        w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
        receipt.push_str(&format!("file\t{filename}\t{n}\t{}\n",digest(&stage,&filename)?));
        if matches!(&src.schema.shape,Shape::Dict{secondary:Some(_),..}){
            let name=format!("{stem}.secondary.jsonl");
            let mut w=BufWriter::new(OpenOptions::new().write(true).create_new(true).open(stage.join(&name)).map_err(|e|e.to_string())?);
            let n=write_secondary(&src.schema,&src.raw[src.offset..],&mut w).map_err(|e|format!("classic {stem} secondary: {e}"))?;
            w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
            receipt.push_str(&format!("file\t{name}\t{n}\t{}\n",digest(&stage,&name)?));
        }
        for(res,md5) in src.pins{receipt.push_str(&format!("input\t{res}\t{md5}\n"));}
        println!("{stem}: {n} primary rows");
    }
    let mut w=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    w.write_all(receipt.as_bytes()).and_then(|_|w.sync_all()).map_err(|e|e.to_string())?;drop(w);
    fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Additional classic sidecar preview: out/{label}. Integer and schema-described string-key indexes.");Ok(())
}
pub(super) fn npc_region_inputs(client:&Path,corps:&BTreeMap<u32,Option<u32>>)->R<(BTreeMap<u32,(Option<u32>,Vec<u32>)>,BTreeMap<u32,(u32,Option<u32>,Vec<u32>)>,BTreeMap<u32,BTreeMap<u32,usize>>,Vec<(String,String)>)>{
    let regions=Source::open(client,"regions",true)?;
    let systems=Source::open(client,"systems",true)?;
    let content=Source::open(client,"solarsystemcontent",false)?;
    let mut rr=BTreeMap::new();let mut ss=BTreeMap::new();let mut votes=BTreeMap::new();
    fn faction(v:View<'_>)->R<Option<u32>>{let s=v.get("factionID")?;if s.is_empty(){Ok(None)}else{Ok(Some(s.parse().map_err(|_|bad())?))}}
    for (id,v) in regions.view().entries()?{
        let ns=v.field("neighbours")?.map(View::list).transpose()?.unwrap_or_default().into_iter().map(|n|n.scalar()?.parse::<u32>().map_err(|_|bad())).collect::<R<Vec<_>>>()?;
        rr.insert(id,(faction(v)?,ns));
    }
    for (id,v) in systems.view().entries()?{
        let ns=v.field("neighbours")?.map(View::list).transpose()?.unwrap_or_default().into_iter().map(|n|n.id("solarSystemID")).collect::<R<Vec<_>>>()?;
        ss.insert(id,(v.id("regionID")?,faction(v)?,ns));
    }
    for (id,v) in content.view().entries()?{
        let mut owners=BTreeMap::new();
        let mut add=|parent:View<'_>|->R<()>{
            for(_,st)in parent.children("npcStations")?{
                if let Some(Some(f))=corps.get(&st.optional_id("ownerID")?){*owners.entry(*f).or_insert(0usize)+=1;}
            }Ok(())
        };
        if let Some(star)=v.field("star")?{add(star)?;}
        for(_,planet)in v.children("planets")?{add(planet)?;for(_,moon)in planet.children("moons")?{add(moon)?;}}
        if !owners.is_empty(){votes.insert(id,owners);}
    }
    let mut pins=regions.pins;pins.extend(systems.pins);pins.extend(content.pins);Ok((rr,ss,votes,pins))
}
pub(super) fn station_economy_rows(client:&Path,services:&BTreeMap<u32,String>)->R<(Vec<String>,Vec<(String,String)>)>{
    let systems=Source::open(client,"systems",true)?;
    let mut regions=BTreeMap::new();
    for(sid,row) in systems.view().entries()?{regions.insert(sid,row.optional_id("regionID")?);}
    let(stations,md5)=super::semantic_sqlite::map_station_rows(client)?;
    let mut out=Vec::with_capacity(stations.len());
    for(id,system,owner,op,eff,take) in stations{
        let region=regions.get(&system).filter(|v|**v!=0).map(u32::to_string).unwrap_or_default();
        let svc=services.get(&op).map(String::as_str).unwrap_or("");
        out.push(format!("{id}\t{system}\t{region}\t{owner}\t{op}\t{svc}\t{eff}\t{take}"));
    }
    let mut pins=systems.pins;pins.push((super::semantic_sqlite::MAP_SOURCE.into(),md5));
    Ok((out,pins))
}
pub(super) fn station_system_rows(client:&Path)->R<(BTreeMap<u32,u32>,Vec<(String,String)>)>{
    let content=Source::open(client,"solarsystemcontent",false)?;
    let mut out=BTreeMap::new();
    for(sid,v) in content.view().entries()?{
        let mut add_stations=|parent:View<'_>|->R<()>{
            for(st,_) in parent.children("npcStations")?{if out.insert(st,sid).is_some(){return Err("Duplicate station ID".into());}}
            Ok(())
        };
        if let Some(star)=v.field("star")?{add_stations(star)?;}
        for(_,planet) in v.children("planets")?{
            add_stations(planet)?;
            for(_,moon) in planet.children("moons")?{add_stations(moon)?;}
        }
    }
    if out.is_empty(){return Err("Missing station-to-system map".into());}
    Ok((out,content.pins))
}
pub(super) fn moon_beacon_rows(client:&Path)->R<(Vec<String>,Vec<(String,String)>)>{
    let content=Source::open(client,"solarsystemcontent",false)?;
    let mut rows=BTreeMap::new();
    for (sid,system) in content.view().entries()?{
        for (_,planet) in system.children("planets")?{
            for(mid,moon) in planet.children("moons")?{
                let Some(beacon)=moon.field("miningBeacon")? else{continue;};
                let[x,y,z]=beacon.field("position")?.ok_or("Missing moon beacon position")?.xyz()?;
                let[mx,my,mz]=moon.position()?;
                let delta=(x-mx).hypot(y-my).hypot(z-mz);
                if delta>4_250_000.0+moon.optional_real("radius")?{return Err("Moon beacon position frame mismatch".into());}
                if rows.insert(mid,format!("{mid}\t{sid}\t{x}\t{y}\t{z}\t{}",beacon.optional_id("itemID")?)).is_some(){return Err("Duplicate moon beacon".into());}
                if rows.len()>1_000_000{return Err("Moon beacon row limit".into());}
            }
        }
    }
    if rows.is_empty(){return Err("No moon beacons in full universe".into());}
    Ok((rows.into_values().collect(),content.pins))
}
// Dungeon resource projection follows content_dungeons.py's R4 rule.
// Counts are integers: strictly more than 1% of a type's total, not >=.
fn security_band(security:f64)->usize{if security>=0.45{0}else if security>0.0{1}else{2}}
fn type_band(counts:[u64;3])->R<Option<usize>>{
    let total=counts.into_iter().try_fold(0u64,|sum,n|sum.checked_add(n).ok_or_else(bad))?;
    Ok(counts.iter().position(|&n|u128::from(n)*100>u128::from(total)))
}
fn ore_site_band(types:&[u32],bands:&BTreeMap<u32,usize>)->&'static str{
    if types.is_empty(){return "";}
    let mut highest=0;
    for t in types{
        let Some(&band)=bands.get(t)else{return "special";};
        highest=highest.max(band);
    }
    ["high","low","null"][highest]
}
pub(super) fn run_dungeon_resources(root:&Path,client:&Path,id:&str)->R<()>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid dungeon resource stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let mut pins=BTreeMap::new();
    let mut record=|source:&Source|->R<()>{
        for(res,md5) in &source.pins{
            if let Some(old)=pins.insert(res.clone(),md5.clone()){if old!=*md5{return Err("Dungeon resource source changed".into());}}
        }Ok(())
    };
    // Keep one decoded mapping of systems and belt bands, then release
    // the large classic files before opening the asteroid count tables.
    let belt_bands={
        let systems=Source::open(client,"systems",true)?;record(&systems)?;
        let mut bands=BTreeMap::new();
        for(sid,v) in systems.view().entries()?{
            if v.field("securityStatus")?.is_some(){bands.insert(sid,security_band(v.real("securityStatus")?));}
        }
        drop(systems);
        let content=Source::open(client,"solarsystemcontent",false)?;record(&content)?;
        let mut belts=BTreeMap::new();
        for(sid,system) in content.view().entries()?{
            let Some(&band)=bands.get(&sid)else{continue;};
            for(_,planet) in system.children("planets")?{
                for(bid,_) in planet.children("asteroidBelts")?{
                    if belts.insert(bid,band).is_some(){return Err("Duplicate belt in dungeon resource source".into());}
                }
            }
        }
        belts
    };
    let bands={
        let counts=Source::open(client,"asteroidcountbytypeidbeltid",false)?;record(&counts)?;
        let mut per:BTreeMap<u32,[u64;3]>=BTreeMap::new();
        for(bid,types) in counts.view().entries()?{
            let Some(&band)=belt_bands.get(&bid)else{continue;};
            for(tid,n) in types.entries()?{
                let n=n.scalar()?.parse::<u64>().map_err(|_|bad())?;
                let value=&mut per.entry(tid).or_default()[band];
                *value=value.checked_add(n).ok_or_else(bad)?;
            }
        }
        let mut result=BTreeMap::new();
        for(tid,counts) in per{if let Some(b)=type_band(counts)?{result.insert(tid,b);}}
        result
    };
    drop(belt_bands);
    if bands.is_empty(){return Err("No verified belt ore bands".into());}
    unlinked(root)?;let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let label=format!("semantic-dungeon-resources-{id}");let stage=out.join(format!("{label}.pending"));let final_dir=out.join(&label);
    fresh(&stage)?;fresh(&final_dir)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let dir=stage.join("dungeons");fs::create_dir(&dir).map_err(|e|e.to_string())?;
    let mut resources=BTreeMap::new();let mut bytes=0usize;
    for(rank,(kind,stem)) in [("ore","oretypesbydungeonid"),("gas","gastypesbydungeonid"),("ice","icetypesbydungeonid")].into_iter().enumerate(){
        let source=Source::open(client,stem,false)?;record(&source)?;
        for(did,v) in source.view().entries()?{
            let types=v.list()?.into_iter().map(|t|t.scalar()?.parse::<u32>().map_err(|_|bad())).collect::<R<Vec<_>>>()?;
            let band=if rank==0{ore_site_band(&types,&bands)}else{""};
            let ids=types.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
            let row=format!("{did}\t{kind}\t{ids}\t{band}");
            bytes=bytes.checked_add(row.len()+1).ok_or_else(bad)?;
            if bytes>64*1024*1024||resources.len()>=2_000_000{return Err("Dungeon resource output limit".into());}
            resources.insert((did,rank),row);
        }
    }
    if resources.is_empty(){return Err("No dungeon resources in selected client".into());}
    let mut w=Tsv::new(&dir,"resources.tsv","#dungeon_id\tkind\ttype_ids\tore_band")?;
    for row in resources.into_values(){w.line(&row,true)?;}
    let resource_count=w.finish()?;
    let mut w=Tsv::new(&dir,"room-rocks.tsv","#dungeon_id\troom_id\ttype_id\tcount")?;
    {
        let source=Source::open(client,"asteroidcountbytypeidroomiddungeonid",false)?;record(&source)?;
        for(did,rooms) in source.view().entries()?{
            for(rid,types) in rooms.entries()?{
                for(tid,count) in types.entries()?{
                    let n=count.scalar()?.parse::<u64>().map_err(|_|bad())?;
                    w.line(&format!("{did}\t{rid}\t{tid}\t{n}"),true)?;
                }
            }
        }
    }
    let rock_count=w.finish()?;
    if rock_count==0{return Err("No dungeon room rocks in selected client".into());}
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    writeln!(receipt,"runtime-dungeon-resources-preview-1\nbuild\t3720952").map_err(|e|e.to_string())?;
    for(rel,count) in [("dungeons/resources.tsv",resource_count),("dungeons/room-rocks.tsv",rock_count)]{
        writeln!(receipt,"file\t{rel}\t{count}\t{}",digest(&stage,rel)?).map_err(|e|e.to_string())?;
        println!("{rel}: {count} rows");
    }
    for(res,md5) in pins{writeln!(receipt,"input\t{res}\t{md5}").map_err(|e|e.to_string())?;}
    receipt.sync_all().map_err(|e|e.to_string())?;drop(receipt);
    fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Dungeon resource and room rock tables staged in out/{label}; geometry and NPC spawning remain separate.");Ok(())
}
pub(super) fn run_belts(root:&Path,client:&Path,id:&str)->R<()>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid belts stage ID".into());}
    super::client_verify::verify_manifest(root,client)?;super::client_maintenance::closed_ports()?;
    let counts=Source::open(client,"asteroidcountbytypeidbeltid",false)?;
    let content=Source::open(client,"solarsystemcontent",false)?;
    let by_belt=counts.view().entries()?.into_iter().enumerate().map(|(i,(key,v))|(key,(i,v))).collect::<BTreeMap<_,_>>();
    let mut rows=Vec::new();let mut types=BTreeSet::new();
    for(sid,system) in content.view().entries()?{
        for(_,planet) in system.children("planets")?{
            for(bid,_) in planet.children("asteroidBelts")?{
                if let Some((ordinal,counts))=by_belt.get(&bid){
                    for(tid,count) in counts.entries()?{
                        let count=count.scalar()?.parse::<u32>().map_err(|_|bad())?;
                        if rows.len()>=2_000_000{return Err("Asteroid belt row budget exceeded".into());}
                        rows.push((sid,bid,*ordinal,tid,count));types.insert(tid);
                    }
                }
            }
        }
    }
    rows.sort_unstable_by_key(|r|(r.0,r.1,r.3));
    let attrs=super::semantic_dogma::selected_attrs(client,&types,&[1980,1981,2727])?;
    if [1980,1981,2727].iter().any(|id|!attrs.defaults.contains_key(id)){return Err("Missing ore radius attribute default".into());}
    unlinked(root)?;let out=root.join("out");
    match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let label=format!("semantic-belts-{id}");let stage=out.join(format!("{label}.pending"));let final_dir=out.join(&label);
    fresh(&stage)?;fresh(&final_dir)?;fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let dir=stage.join("belts");fs::create_dir(&dir).map_err(|e|e.to_string())?;
    let mut w=Tsv::new(&dir,"rocks.tsv","#belt_id\tordinal\ttype_id\tcount\tsystem\tgrowth\tunit_size\tmax_radius")?;
    for(sid,bid,ordinal,tid,count) in rows{
        w.line(&format!("{bid}\t{ordinal}\t{tid}\t{count}\t{sid}\t{}\t{}\t{}",attrs.value(tid,1980,0.0),attrs.value(tid,1981,0.0),attrs.value(tid,2727,0.0)),true)?;
    }
    let n=w.finish()?;
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    writeln!(receipt,"runtime-belts-preview-1\nbuild\t3720952\nfile\tbelts/rocks.tsv\t{n}\t{}",digest(&stage,"belts/rocks.tsv")?).map_err(|e|e.to_string())?;
    for src in [&counts,&content]{for(res,md5) in &src.pins{writeln!(receipt,"input\t{res}\t{md5}").map_err(|e|e.to_string())?;}}
    for(stem,md5) in attrs.pins{writeln!(receipt,"input\tres:/staticdata/{stem}.fsdbinary\t{md5}").map_err(|e|e.to_string())?;}
    receipt.sync_all().map_err(|e|e.to_string())?;drop(receipt);fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Native asteroid belt runtime section: {n} rows in out/{label}. Parity required before publication.");Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn dungeon_ore_band_threshold_and_special(){
        assert_eq!([security_band(0.45),security_band(0.449),security_band(0.0)],[0,1,2]);
        assert_eq!(type_band([1,2,97]).unwrap(),Some(1));
        assert_eq!(type_band([2,0,98]).unwrap(),Some(0));
        assert_eq!(type_band([0,0,0]).unwrap(),None);
        assert!(type_band([u64::MAX,1,0]).is_err());
        let bands=BTreeMap::from([(11,0),(22,1),(33,2)]);
        assert_eq!(ore_site_band(&[],&bands),"");
        assert_eq!(ore_site_band(&[11,22],&bands),"low");
        assert_eq!(ore_site_band(&[33,11],&bands),"null");
        assert_eq!(ore_site_band(&[33,99],&bands),"special");
    }

    #[test]fn embedded_ordered_schema_is_data_only(){
        let p=b"ccollections\nOrderedDict\n(tRS'type'\nS'int'\nsS'min'\nI0\nsS'size'\nI4\ns.";
        let mut raw=(p.len() as u32).to_le_bytes().to_vec();raw.extend_from_slice(p);raw.extend_from_slice(&123u32.to_le_bytes());
        let (s,d)=embedded(&raw).unwrap();
        let mut out=String::new();decode(&s,d,&mut out,0,&mut 10).unwrap();assert_eq!(out,"123");
        assert!(parse_schema(b"cos\nsystem\n(tR.").is_err());
    }
    #[test]fn enum_boolean_labels_aliases_and_raw_mode(){
        fn check(raw:&[u8],n:u8,expected:&str){
            let(g,id)=super::super::semantic_yaml::parse(raw).unwrap();
            let s=compile(&g,id,0,&mut 100).unwrap();let mut out=String::new();
            decode(&s,&[n],&mut out,0,&mut 100).unwrap();assert_eq!(out,expected);
        }
        let schema=b"type: enum\nmaxEnumValue: 2\nsize: 1\nvalues: {false: 0, true: 1, alias: 1, 17: 2}\n";
        check(schema,0,"false");check(schema,1,"true");check(schema,2,"17");check(schema,3,"3");
        check(b"type: enum\nmaxEnumValue: 1\nsize: 1\nvalues: {'false': 0, 'true': 1}\n",1,"\"true\"");
        check(b"type: enum\nmaxEnumValue: 1\nsize: 1\nreadEnumValue: true\n",1,"1");
        check(b"type: enum\nmaxEnumValue: true\nsize: 1\nvalues: {No: false, Yes: true}\n",1,"true");
        check(b"type: enum\nmaxEnumValue: 1\nsize: 1\nvalues: {first: 1, second: 1}\n",1,"\"first\"");
    }
    #[test]fn yaml_schema_compiles_and_decodes(){
        let (g,id)=super::super::semantic_yaml::parse(b"type: object\nattributes: {a: &s {type: int, size: 4}, b: *s}\nconstantAttributeOffsets: {a: 0, b: 4}\nsize: 8\n").unwrap();
        let s=compile(&g,id,0,&mut 100).unwrap();
        let mut out=String::new();
        decode(&s,&[1,0,0,0,2,0,0,0],&mut out,0,&mut 100).unwrap();
        assert_eq!(out,r#"{"a":1,"b":2}"#);
    }
    #[test]fn runtime_field_projection(){
        let (g,id)=super::super::semantic_yaml::parse(b"type: object\nattributes: {id: {type: int, size: 4}, center: {type: vector3, size: 12}, missing: {type: int, default: 0}}\nconstantAttributeOffsets: {id: 0, center: 4}\nsize: 16\n").unwrap();
        let s=compile(&g,id,0,&mut 100).unwrap();
        let mut bytes=42u32.to_le_bytes().to_vec();for v in [1.0f32,2.0,3.0]{bytes.extend_from_slice(&v.to_le_bytes());}
        let v=View::Data(&s,&bytes);
        assert_eq!(v.id("id").unwrap(),42);
        assert_eq!(v.field("center").unwrap().unwrap().xyz().unwrap(),[1.0,2.0,3.0]);
        assert_eq!(v.get("missing").unwrap(),"0");
        assert_eq!(v.get("absent").unwrap(),"");
    }
    #[test]fn secondary_integer_index_fixture(){
        fn int()->Schema{Schema{size:Some(4),shape:Shape::Int(true)}}
        fn dict(value:Schema,sized:bool)->Schema{Schema{size:None,shape:Shape::Dict{value:Box::new(value),sized,key_footer:None,secondary:None}}}
        let row=Schema{size:Some(8),shape:Shape::Object{fixed_end:8,variable:vec![],has_mask:false,fields:vec![
            Field{name:"offset".into(),schema:int(),offset:Some(0),mask:None,default:None},
            Field{name:"size".into(),schema:int(),offset:Some(4),mask:None,default:None}
        ]}};
        let schema=Schema{size:None,shape:Shape::Dict{value:Box::new(int()),sized:true,key_footer:None,secondary:Some(Box::new(Secondary{
            lookup:dict(row,true),parts:BTreeMap::from([(1,dict(int(),true))]),names:BTreeMap::from([("byName".into(),vec![1])])
        }))}};
        let words=[76u32,99,1,7,0,4,28,8,16,1,1,0,8,16,32,1,42,0,4,16];
        let raw=words.iter().flat_map(|n|n.to_le_bytes()).collect::<Vec<_>>();
        let mut w=Vec::new();assert_eq!(write_secondary(&schema,&raw,&mut w).unwrap(),1);
        assert_eq!(String::from_utf8(w).unwrap(),"[\"byName\",7,99]\n");
        let mut bad=raw.clone();bad[28..32].copy_from_slice(&1000u32.to_le_bytes());
        assert!(secondary_entries(&schema,&bad).is_err());
    }
    #[test]fn classic_string_key_footer(){
        let int=||Schema{size:Some(4),shape:Shape::Int(true)};
        let object=Schema{size:None,shape:Shape::Object{fixed_end:4,has_mask:false,variable:vec![1],fields:vec![
            Field{name:"offset".into(),schema:int(),offset:Some(0),mask:None,default:None},
            Field{name:"key".into(),schema:Schema{size:None,shape:Shape::Text(true)},offset:None,mask:None,default:None}
        ]}};
        let footer=Schema{size:None,shape:Shape::List{item:Box::new(object),length:None,fixed:false}};
        // list offset 8, object offset 0, reserved mask, relative field offset 0, key "abc"
        let mut raw=Vec::new();
        for n in [1u32,8,0,0,0,0,3]{raw.extend(n.to_le_bytes());}
        raw.extend(b"abc");
        assert_eq!(bounded_key_entries(&raw,false,Some(&footer),8,true).unwrap(),vec![(DictKey::Text("abc".into()),4,4)]);
        raw[8..12].copy_from_slice(&100u32.to_le_bytes());
        assert!(bounded_key_entries(&raw,false,Some(&footer),8,true).is_err());
    }
    #[test]fn classic_physical_offsets_and_shared_values(){
        let raw=[0u8;32];
        assert_eq!(physical_spans(&raw,12,&[24,12,24,16]).unwrap(),vec![(24,8),(12,4),(24,8),(16,8)]);
        assert!(physical_spans(&raw,12,&[11]).is_err());assert!(physical_spans(&raw,12,&[33]).is_err());
        let mut list=Vec::new();for n in [3u32,20,16,20,99,42]{list.extend(n.to_le_bytes());}
        assert_eq!(list_spans(&list,4,3).unwrap(),vec![(20,4),(16,4),(20,4)]);
        let mut object=Vec::new();for n in [0u32,0,4,0,4,99,42]{object.extend(n.to_le_bytes());}
        assert_eq!(object_spans(&object,0,&[0,1,2]).unwrap(),vec![(24,4),(20,4),(24,4)]);
    }
    #[test]fn checked_integer_footer(){
        // one invented key and four-byte scalar, footer at 8, end at 20
        let words=[20u32,99,1,7,0,12];
        let data=words.iter().flat_map(|n|n.to_le_bytes()).collect::<Vec<_>>();
        assert_eq!(dict_rows(&data,false).unwrap(),vec![(7,4,4)]);
        let mut corrupt=data.clone();corrupt[16..20].copy_from_slice(&100u32.to_le_bytes());
        assert!(dict_rows(&corrupt,false).is_err());
    }
    #[test]fn variable_offsets_and_presence(){
        let s=Schema{size:None,shape:Shape::Object{fixed_end:0,has_mask:true,variable:vec![0],fields:vec![Field{
            name:"text".into(),schema:Schema{size:None,shape:Shape::Text(true)},offset:None,mask:Some(1),default:None
        }]}};
        let mut bytes=1u64.to_le_bytes().to_vec();bytes.extend_from_slice(&0u32.to_le_bytes());bytes.extend_from_slice(&2u32.to_le_bytes());bytes.extend_from_slice(b"ok");
        let mut out=String::new();decode(&s,&bytes,&mut out,0,&mut 10).unwrap();assert_eq!(out,r#"{"text":"ok"}"#);
        bytes[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(&s,&bytes,&mut String::new(),0,&mut 10).is_err());
    }
}
