//! Native classic FSD embedded-schema preview. Format documented by tools/fsd.py.
//! Decode only data; do not execute embedded Python code or import modules.
//! This is the primary index decoder, not the YAML/SQLite/secondary-index reader.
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
fn get(m:&BTreeMap<String,usize>,k:&str)->R<usize>{m.get(k).copied().ok_or_else(bad)}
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
enum Shape{
    Int(bool),Float(bool),Bool,Text(bool),Enum(usize,bool,BTreeMap<u32,String>),
    Vector(usize,bool,Vec<(String,usize)>),Union(Vec<Schema>),
    List{item:Box<Schema>,length:Option<usize>,fixed:bool},
    Dict{value:Box<Schema>,sized:bool},
    Object{fields:Vec<Field>,fixed_end:usize,variable:Vec<usize>,has_mask:bool},
}
struct Schema{size:Option<usize>,shape:Shape}
struct Field{name:String,schema:Schema,offset:Option<usize>,mask:Option<u64>,default:Option<String>}
const INT_TYPES:[&str;19]=["int","typeID","localizationID","npcTag","deploymentType","npcEnemyFleetTypeID","groupBehaviorTreeID","npcCorporationID","spawnTableID","npcFleetCounterTableID","dungeonID","typeListID","npcFleetTypeID","metaGroupID","fsdReference","raceID","marketGroupID","ShipGroupID","certificateTemplateID"];
fn compile(g:&Graph,id:usize,depth:usize,budget:&mut usize)->R<Schema>{
    if depth>DEPTH||*budget==0{return Err("Classic schema complexity limit".into());}*budget-=1;
    let m=map(g,id)?;
    let t=strval(g,get(&m,"type")?)?;
    let size=optnat(g,&m,"size")?;
    if size.is_some_and(|n|n==0||n>CAP as usize){return Err(bad());}
    let double=match m.get("precision"){None=>false,Some(id)=>match strval(g,*id)?{"single"=>false,"double"=>true,_=>return Err(bad())}};
    let shape=if INT_TYPES.contains(&t)||t=="factionID"{
        let unsigned=m.get("min").map(|id|number(g,*id)).transpose()?.is_some_and(|n|n>=0.0)||
            m.get("exclusiveMin").map(|id|number(g,*id)).transpose()?.is_some_and(|n|n>=-1.0);
        Shape::Int(unsigned)
    }else{match t{
        "float"=>Shape::Float(double),"bool"=>Shape::Bool,"string"|"resPath"|"unicode"=>Shape::Text(t=="unicode"),
        "enum"=>{
            let max=natural(g,get(&m,"maxEnumValue")?)?;
            let width=if max<=255{1}else if max<=65536{2}else{4};
            let mut values=BTreeMap::new();
            for p in pairs(g,get(&m,"values")?)?.chunks_exact(2){
                let name=strval(g,p[0])?.to_owned();let v=u32::try_from(intval(g,p[1])?).map_err(|_|bad())?;
                if values.insert(v,name).is_some(){return Err(bad());}
            }Shape::Enum(width,flag(g,&m,"readEnumValue")?,values)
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
            if strval(g,get(&key,"type")?)?!="int"{return Err("Classic non-integer dictionary footer not implemented".into());}
            if flag(g,&m,"multiIndex")?{return Err("Classic secondary indexes not implemented".into());}
            let footer=map(g,get(&m,"keyFooter")?)?;
            let item=map(g,get(&footer,"itemTypes")?)?;
            let attrs=map(g,get(&item,"attributes")?)?;
            Shape::Dict{value:Box::new(compile(g,get(&m,"valueTypes")?,depth+1,budget)?),sized:attrs.contains_key("size")}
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
                let schema=compile(g,id,depth+1,budget)?;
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
            if fields.iter().enumerate().any(|(i,f)|f.offset.is_none()&&!variable.contains(&i)&&f.default.is_none()){return Err(bad());}
            Shape::Object{fields,fixed_end,variable,has_mask:!masks.is_empty()}
        }
        _=>return Err(format!("Unsupported classic schema node {t}"))
    }};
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
            if !raw&&names.contains_key(&n){quote(out,&names[&n])?;}else{out.push_str(&n.to_string());}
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
                let start=add(base,mul(n,4)?)?;span(d,0,start)?;
                for i in 0..n{
                    let p=at(d,base+4*i)?;let end=if i+1<n{at(d,base+4*(i+1))?}else{d.len()};
                    if p<start||p>end{return Err(bad());}
                    if i>0{out.push(',');}decode(item,span(d,p,end-p)?,out,depth+1,budget)?;
                }
            }out.push(']');
        }
        Shape::Dict{value,sized}=>{
            let rows=dict_rows(d,*sized)?;
            if rows.len()>*budget{return Err(bad());}out.push('{');
            for (i,(k,p,n)) in rows.into_iter().enumerate(){if i>0{out.push(',');}quote(out,&k.to_string())?;out.push(':');decode(value,span(d,p,n)?,out,depth+1,budget)?;}out.push('}');
        }
        Shape::Object{fields,fixed_end,variable,has_mask}=>{
            span(d,0,*fixed_end)?;
            let mut offsets=BTreeMap::new();
            if s.size.is_none(){
                let mask=if *has_mask{u64_at(d,*fixed_end)?}else{0};
                let present=variable.iter().copied().filter(|i|fields[*i].mask.is_none_or(|m|mask&m!=0)).collect::<Vec<_>>();
                let table=add(*fixed_end,8)?;let base=add(table,mul(present.len(),4)?)?;span(d,0,base)?;
                for (i,index) in present.iter().enumerate(){
                    let p=add(base,at(d,table+i*4)?)?;let end=if i+1<present.len(){add(base,at(d,table+(i+1)*4)?)?}else{d.len()};
                    if p>end||end>d.len(){return Err(bad());}offsets.insert(*index,(p,end-p));
                }
            }
            out.push('{');let mut first=true;
            for (i,f) in fields.iter().enumerate(){
                let data=if let Some(p)=f.offset{
                    let end=fields.iter().filter_map(|x|x.offset).filter(|x|*x>p).min().unwrap_or(*fixed_end);
                    Some(span(d,p,end-p)?)
                }else if let Some((p,n))=offsets.get(&i){Some(span(d,*p,*n)?)}else{None};
                if data.is_none()&&f.default.is_none(){continue;}
                if !first{out.push(',');}first=false;quote(out,&f.name)?;out.push(':');
                if let Some(data)=data{decode(&f.schema,data,out,depth+1,budget)?;}else if let Some(v)=&f.default{out.push_str(v);}
            }out.push('}');
        }
    }
    if out.len()>MAX_VALUE{return Err("Classic FSD output value exceeds limit".into());}Ok(())
}
fn embedded(raw:&[u8])->R<(Schema,&[u8])>{
    let n=at(raw,0)?;if n==0||n>8*1024*1024{return Err(bad());}
    let (g,id)=parse_schema(span(raw,4,n)?)?;
    let mut budget=100000;
    let s=compile(&g,id,0,&mut budget)?;
    Ok((s,raw.get(add(4,n)?..).ok_or_else(bad)?))
}
fn extract(raw:&[u8],out:&mut impl Write)->R<usize>{
    let (schema,data)=embedded(raw)?;
    extract_rows(&schema,data,out)
}
fn extract_rows(schema:&Schema,data:&[u8],out:&mut impl Write)->R<usize>{
    let Shape::Dict{value,sized}=&schema.shape else{return Err("Classic table root is not an integer dictionary".into());};
    let rows=dict_rows(data,*sized)?;
    let mut bytes=0u64;
    for (key,offset,size) in &rows{
        let mut json=format!("[{key},");let mut budget=ITEMS;
        decode(value,span(data,*offset,*size)?,&mut json,0,&mut budget)?;json.push(']');
        bytes=bytes.checked_add(json.len() as u64+1).ok_or_else(bad)?;
        if bytes>OUTPUT{return Err("Classic table output exceeds limit".into());}
        writeln!(out,"{json}").map_err(|e|e.to_string())?;
    }Ok(rows.len())
}
fn load(client:&Path,resource:&str)->R<(Vec<u8>,String)>{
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
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn embedded_ordered_schema_is_data_only(){
        let p=b"ccollections\nOrderedDict\n(tRS'type'\nS'int'\nsS'min'\nI0\nsS'size'\nI4\ns.";
        let mut raw=(p.len() as u32).to_le_bytes().to_vec();raw.extend_from_slice(p);raw.extend_from_slice(&123u32.to_le_bytes());
        let (s,d)=embedded(&raw).unwrap();
        let mut out=String::new();decode(&s,d,&mut out,0,&mut 10).unwrap();assert_eq!(out,"123");
        assert!(parse_schema(b"cos\nsystem\n(tR.").is_err());
    }
    #[test]fn yaml_schema_compiles_and_decodes(){
        let (g,id)=super::super::semantic_yaml::parse(b"type: object\nattributes: {a: &s {type: int, size: 4}, b: *s}\nconstantAttributeOffsets: {a: 0, b: 4}\nsize: 8\n").unwrap();
        let s=compile(&g,id,0,&mut 100).unwrap();
        let mut out=String::new();
        decode(&s,&[1,0,0,0,2,0,0,0],&mut out,0,&mut 100).unwrap();
        assert_eq!(out,r#"{"a":1,"b":2}"#);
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
