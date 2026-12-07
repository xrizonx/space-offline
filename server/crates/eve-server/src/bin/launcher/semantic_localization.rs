//! Data-only reader for the pinned en-us protocol-0 localization pickle.
//! Layout: (language, {messageID: (text, metadata, tokens)}), documented in
//! tools/loctable.py. It never imports Python, constructs classes, calls
//! functions, executes reducers, or interprets localization tokens.
use std::{collections::BTreeMap,fs::{self,File,OpenOptions},io::{BufRead,BufReader,BufWriter,Read,Write},path::{Path,PathBuf}};
use super::{unlinked,fresh,bundle_verify::{rel_path,digest}};
const RESOURCE:&str="res:/localizationfsd/localization_fsd_en-us.pickle";
pub(super) const MAIN_RESOURCE:&str="res:/localizationfsd/localization_fsd_main.pickle";
const CAP:u64=128*1024*1024;
const MAX_TEXT:usize=128*1024*1024;
const MAX_NODES:usize=3_000_000;
const MAX_EDGES:usize=6_000_000;
const MAX_MEMO:usize=2_000_000;
const MAX_STACK:usize=65_536;
const MAX_LINE:usize=2*1024*1024;
const MAX_MESSAGES:usize=500_000;
const MARK:usize=usize::MAX;
pub(super) enum Node{None,Bool(bool),Int(i64),Float(f64),Scalar,Text(String),Tuple(Vec<usize>),List(Vec<usize>),Dict(Vec<usize>),OrderedConstructor}
fn err()->String{"Malformed or unsupported data-only localization pickle".into()}
fn hex(b:u8)->Option<u32>{match b{b'0'..=b'9'=>Some(u32::from(b-b'0')),b'a'..=b'f'=>Some(u32::from(b-b'a'+10)),b'A'..=b'F'=>Some(u32::from(b-b'A'+10)),_=>None}}
fn hex_num(bytes:&[u8])->Result<u32,String>{bytes.iter().try_fold(0u32,|n,&b|n.checked_mul(16).and_then(|v|hex(b).and_then(|h|v.checked_add(h))).ok_or_else(err))}
fn quoted(bytes:&[u8])->Result<String,String>{
    let quote=*bytes.first().ok_or_else(err)?;
    if !matches!(quote,b'\''|b'"')||bytes.len()<2||bytes.last()!=Some(&quote){return Err(err());}
    let raw=&bytes[1..bytes.len()-1];
    let mut out=String::with_capacity(raw.len());let mut i=0;
    while i<raw.len(){
        let c=raw[i];i+=1;
        if c==quote{return Err(err());}
        if c!=b'\\'{out.push(char::from(c));continue;}
        let e=*raw.get(i).ok_or_else(err)?;i+=1;
        let b=match e{
            b'\\'|b'\''|b'"'=>e,b'n'=>10,b'r'=>13,b't'=>9,b'a'=>7,b'b'=>8,b'f'=>12,b'v'=>11,
            b'x'=>{let x=hex_num(raw.get(i..i+2).ok_or_else(err)?)?;i+=2;x as u8},
            b'0'..=b'7'=>{
                let mut n=u32::from(e-b'0');
                for _ in 0..2{if let Some(&v @ b'0'..=b'7')=raw.get(i){n=n*8+u32::from(v-b'0');i+=1;}else{break;}}
                u8::try_from(n).map_err(|_|err())?
            }
            _=>{out.push('\\');e}
        };
        out.push(char::from(b));
    }Ok(out)
}
fn unicode(bytes:&[u8])->Result<String,String>{
    let mut out=String::with_capacity(bytes.len());let mut i=0;
    while i<bytes.len(){
        if bytes[i]!=b'\\'{out.push(char::from(bytes[i]));i+=1;continue;}
        let kind=bytes.get(i+1).copied();
        let width=match kind{Some(b'u')=>4,Some(b'U')=>8,_=>{out.push('\\');i+=1;continue;}};
        let mut cp=hex_num(bytes.get(i+2..i+2+width).ok_or_else(err)?)?;i+=2+width;
        if (0xd800..=0xdbff).contains(&cp){
            if bytes.get(i..i+2)!=Some(&b"\\u"[..]){return Err(err());}
            let low=hex_num(bytes.get(i+2..i+6).ok_or_else(err)?)?;i+=6;
            if !(0xdc00..=0xdfff).contains(&low){return Err(err());}
            cp=0x10000+((cp-0xd800)<<10)+(low-0xdc00);
        }
        out.push(char::from_u32(cp).ok_or_else(err)?);
    }Ok(out)
}
pub(super) struct Graph{
    pub(super) nodes:Vec<Node>,stack:Vec<usize>,memo:BTreeMap<u32,usize>,text:usize,edges:usize
}
impl Graph{
    pub(super) fn from_schema_nodes(nodes:Vec<Node>)->Self{Self{nodes,stack:Vec::new(),memo:BTreeMap::new(),text:0,edges:0}}
    fn new()->Self{Self{nodes:Vec::new(),stack:Vec::new(),memo:BTreeMap::new(),text:0,edges:0}}
    fn push(&mut self,id:usize)->Result<(),String>{
        if self.stack.len()>=MAX_STACK{return Err("Localization stack limit".into());}
        self.stack.push(id);Ok(())
    }
    fn node(&mut self,node:Node)->Result<(),String>{
        if self.nodes.len()>=MAX_NODES{return Err("Localization node limit".into());}
        if let Node::Text(s)=&node{
            self.text=self.text.checked_add(s.len()).ok_or_else(err)?;
            if self.text>MAX_TEXT{return Err("Localization decoded text limit".into());}
        }
        let id=self.nodes.len();self.nodes.push(node);self.push(id)
    }
    fn top(&self)->Result<usize,String>{self.stack.last().copied().filter(|&id|id!=MARK).ok_or_else(err)}
    fn pop(&mut self)->Result<usize,String>{let id=self.top()?;self.stack.pop();Ok(id)}
    fn count_edges(&mut self,n:usize)->Result<(),String>{
        self.edges=self.edges.checked_add(n).ok_or_else(err)?;
        if self.edges>MAX_EDGES{return Err("Localization container edge limit".into());}Ok(())
    }
    fn marked(&mut self)->Result<Vec<usize>,String>{
        let at=self.stack.iter().rposition(|&i|i==MARK).ok_or_else(err)?;
        let values=self.stack.split_off(at+1);self.stack.pop();
        self.count_edges(values.len())?;Ok(values)
    }
    fn append(&mut self)->Result<(),String>{
        let v=self.pop()?;let id=self.top()?;self.count_edges(1)?;
        if let Some(Node::List(xs))=self.nodes.get_mut(id){xs.push(v);Ok(())}else{Err(err())}
    }
    fn item(&mut self)->Result<(),String>{
        let value=self.pop()?;let key=self.pop()?;let id=self.top()?;self.count_edges(2)?;
        if let Some(Node::Dict(xs))=self.nodes.get_mut(id){xs.extend([key,value]);Ok(())}else{Err(err())}
    }
}
fn line<'a>(raw:&'a[u8],at:&mut usize)->Result<&'a[u8],String>{
    let remaining=raw.get(*at..).ok_or_else(err)?;
    let end=remaining.iter().take(MAX_LINE+1).position(|&b|b==b'\n').ok_or("Unterminated or overlong localization scalar")?;
    *at=at.checked_add(end+1).ok_or_else(err)?;
    Ok(&remaining[..end])
}
fn decimal(s:&[u8])->Result<&str,String>{
    let s=std::str::from_utf8(s).map_err(|_|err())?;
    let digits=s.strip_prefix('-').or_else(||s.strip_prefix('+')).unwrap_or(s);
    if digits.is_empty()||!digits.bytes().all(|b|b.is_ascii_digit())||digits.len()>128{return Err(err());}Ok(s)
}
fn parse(raw:&[u8])->Result<(Graph,usize),String>{parse_mode(raw,false)}
pub(super) fn parse_schema(raw:&[u8])->Result<(Graph,usize),String>{
    if raw.len()>8*1024*1024{return Err("Classic FSD schema exceeds 8 MiB".into());}
    parse_mode(raw,true)
}
fn parse_mode(raw:&[u8],schema:bool)->Result<(Graph,usize),String>{
    if raw.is_empty()||raw.len() as u64>CAP{return Err("Localization resource size limit".into());}
    let mut g=Graph::new();let mut at=0usize;let mut ops=0usize;
    while let Some(&op)=raw.get(at){
        at+=1;ops+=1;if ops>20_000_000{return Err("Localization opcode limit".into());}
        match op{
            b'('=>g.push(MARK)?,
            b'N'=>g.node(Node::None)?,
            b'I'|b'L'=>{
                let s=line(raw,&mut at)?;
                if op==b'I'&&(s==b"00"||s==b"01"){g.node(Node::Bool(s==b"01"))?;continue;}
                let s=if op==b'L'{s.strip_suffix(b"L").ok_or_else(err)?}else{s};
                let s=decimal(s)?;
                // Other valid integer metadata is kept inert when it exceeds
                // i64; message IDs must still be actual u32 integers.
                g.node(s.parse::<i64>().map(Node::Int).unwrap_or(Node::Scalar))?;
            }
            b'F'=>{
                let s=std::str::from_utf8(line(raw,&mut at)?).map_err(|_|err())?;
                if s.len()>128{return Err(err());}
                let value=s.parse::<f64>().map_err(|_|err())?;
                g.node(Node::Float(value))?;
            }
            b'S'=>g.node(Node::Text(quoted(line(raw,&mut at)?)?))?,
            b'V'=>g.node(Node::Text(unicode(line(raw,&mut at)?)?))?,
            b't'=>{let items=g.marked()?;g.node(Node::Tuple(items))?;}
            b'l'=>{let items=g.marked()?;g.node(Node::List(items))?;}
            b'd'=>{let items=g.marked()?;if items.len()%2!=0{return Err(err());}g.node(Node::Dict(items))?;}
            b'a'=>g.append()?,
            b's'=>g.item()?,
            b'p'=>{
                let memo=decimal(line(raw,&mut at)?)?.parse::<u32>().map_err(|_|err())?;
                let value=g.top()?;
                if g.memo.len()>=MAX_MEMO||g.memo.insert(memo,value).is_some(){return Err("Localization memo limit or duplicate".into());}
            }
            b'g'=>{
                let memo=decimal(line(raw,&mut at)?)?.parse::<u32>().map_err(|_|err())?;
                let value=*g.memo.get(&memo).ok_or_else(err)?;g.push(value)?;
            }
            // Only the schema reader recognizes the exact symbolic
            // collections.OrderedDict constructor. No callable is resolved.
            b'c' if schema=>{
                let module=line(raw,&mut at)?;let name=line(raw,&mut at)?;
                if module!=b"collections"||name!=b"OrderedDict"{return Err("Unsupported schema global".into());}
                g.node(Node::OrderedConstructor)?;
            }
            b'R' if schema=>{
                let args=g.pop()?;let ctor=g.pop()?;
                if !matches!(g.nodes.get(ctor),Some(Node::OrderedConstructor)){return Err("Unsupported schema reducer".into());}
                let Some(Node::Tuple(items))=g.nodes.get(args)else{return Err(err());};
                let mut pairs=Vec::new();
                if items.len()==1{
                    let Some(Node::List(rows)|Node::Tuple(rows))=g.nodes.get(items[0])else{return Err(err());};
                    if rows.len()>65536{return Err(err());}
                    for &id in rows{
                        let Some(Node::List(row)|Node::Tuple(row))=g.nodes.get(id)else{return Err(err());};
                        if row.len()!=2{return Err(err());}
                        pairs.extend_from_slice(row);
                    }
                }else if !items.is_empty(){return Err(err());}
                g.count_edges(pairs.len())?;
                g.node(Node::Dict(pairs))?;
            }
            b'0'=>{g.stack.pop().ok_or_else(err)?;}
            b'1'=>{let _=g.marked()?;}
            b'2'=>{let id=g.top()?;g.push(id)?;}
            b'.'=>{
                if at!=raw.len()||g.stack.len()!=1{return Err(err());}
                let root=g.top()?;return Ok((g,root));
            }
            // GLOBAL, REDUCE, BUILD, INST, OBJ, persistent IDs and all binary
            // opcodes are rejected before any operation could execute.
            _=>return Err(format!("Unsupported localization opcode 0x{op:02x}")),
        }
    }
    Err("Localization pickle missing STOP".into())
}
fn messages(g:&Graph,root:usize)->Result<BTreeMap<u32,usize>,String>{
    let Some(Node::Tuple(root))=g.nodes.get(root)else{return Err(err());};
    if root.len()!=2||!matches!(g.nodes.get(root[0]),Some(Node::Text(s)) if s=="en-us"){return Err("Unexpected localization language or root".into());}
    let Some(Node::Dict(rows))=g.nodes.get(root[1])else{return Err(err());};
    if rows.len()%2!=0||rows.is_empty()||rows.len()/2>MAX_MESSAGES{return Err("Localization message count outside bounds".into());}
    let mut out=BTreeMap::new();
    for pair in rows.chunks_exact(2){
        let Some(Node::Int(id))=g.nodes.get(pair[0])else{return Err(err());};
        let id=u32::try_from(*id).map_err(|_|err())?;
        let Some(Node::Tuple(values))=g.nodes.get(pair[1])else{return Err(err());};
        if values.len()!=3||!matches!(g.nodes.get(values[0]),Some(Node::Text(_)))||
            !matches!(g.nodes.get(values[1]),Some(Node::None|Node::Dict(_)))||
            !matches!(g.nodes.get(values[2]),Some(Node::None|Node::Dict(_))){
            return Err("Localization message shape mismatch".into());
        }
        if out.insert(id,values[0]).is_some(){return Err("Duplicate localization message ID".into());}
    }
    Ok(out)
}
fn label_rows(g:&Graph,root:usize)->Result<BTreeMap<String,u32>,String>{
    fn field(g:&Graph,root:usize,key:&str)->Result<Option<usize>,String>{
        let Some(Node::Dict(xs))=g.nodes.get(root)else{return Err("Expected label mapping".into());};
        Ok(xs.chunks_exact(2).find(|p|matches!(g.nodes.get(p[0]),Some(Node::Text(s))if s==key)).map(|p|p[1]))
    }
    let label_node=field(g,root,"labels")?.ok_or("Localization label index absent")?;
    let Some(Node::Dict(xs))=g.nodes.get(label_node)else{return Err("Invalid localization label index".into());};
    if xs.len()/2>MAX_MESSAGES{return Err("Localization label limit".into());}
    let mut out=BTreeMap::new();
    for p in xs.chunks_exact(2){
        let Some(Node::Int(mid))=g.nodes.get(p[0])else{return Err("Invalid localization label ID".into());};
        let mid=u32::try_from(*mid).map_err(|_|"Invalid localization label ID")?;
        let label=field(g,p[1],"label")?.ok_or("Missing localization label")?;
        let Some(Node::Text(label))=g.nodes.get(label)else{return Err("Invalid localization label text".into());};
        let full=field(g,p[1],"FullPath")?;
        let path=match full.and_then(|n|g.nodes.get(n)){
            Some(Node::Text(s))if !s.is_empty()=>format!("{s}/{label}"),
            None|Some(Node::None)|Some(Node::Text(_))=>label.clone(),_=>return Err("Invalid localization label path".into())
        };
        if path.len()>65536{return Err("Localization label path exceeds bound".into());}
        out.insert(path,mid);
    }Ok(out)
}
pub(super) fn label_index(client:&Path)->Result<(BTreeMap<String,u32>,String),String>{
    let(raw,hash)=load_resource(client,MAIN_RESOURCE)?;
    let(g,root)=parse(&raw)?;drop(raw);Ok((label_rows(&g,root)?,hash))
}
pub(super) fn escape(s:&str)->String{
    let mut out=String::with_capacity(s.len());
    for c in s.chars(){match c{'\\'=>out.push_str("\\\\"),'\t'=>out.push_str("\\t"),'\r'=>out.push_str("\\r"),'\n'=>out.push_str("\\n"),c if c.is_control()=>out.push_str(&format!("\\u{:04x}",u32::from(c))),c=>out.push(c)}}
    out
}
fn load(client:&Path)->Result<(Vec<u8>,String),String>{load_resource(client,RESOURCE)}
fn load_resource(client:&Path,resource:&str)->Result<(Vec<u8>,String),String>{
    let mut r=BufReader::with_capacity(65536,File::open(rel_path(client,"resfileindex.txt")?).map_err(|e|e.to_string())?);
    let mut line=String::new();let mut count=0;let mut found=None;
    loop{
        line.clear();let n=(&mut r).take(65537).read_line(&mut line).map_err(|_|"Invalid resource index")?;
        if n==0{break;}count+=1;
        if n>65536||count>5_000_000{return Err("Resource index limit".into());}
        let cols:Vec<_>=line.trim().split(',').collect();
        if !cols.first().is_some_and(|s|s.eq_ignore_ascii_case(resource)){continue;}
        if found.is_some()||cols.len()!=5||cols[2].len()!=32||!cols[2].bytes().all(|b|b.is_ascii_hexdigit()){return Err("Invalid or duplicate localization pin".into());}
        let size=cols[3].parse::<u64>().map_err(|_|"Invalid localization size")?;
        if size==0||size>CAP{return Err("Localization source exceeds limit".into());}
        found=Some((cols[1].to_owned(),cols[2].to_ascii_lowercase(),size));
    }
    let (rel,md5,size)=found.ok_or_else(||format!("Localization resource missing: {resource}"))?;
    let resources=client.parent().ok_or("Missing resource parent")?.join("ResFiles");unlinked(&resources)?;
    let mut raw=Vec::new();
    File::open(rel_path(&resources,&rel)?).map_err(|_|"Localization resource unavailable")?.take(size+1).read_to_end(&mut raw).map_err(|_|"Localization resource read failed")?;
    if raw.len() as u64!=size||!super::md5::digest(raw.as_slice()).map_err(|_|"Localization source hash failed")?.eq_ignore_ascii_case(&md5){return Err("Localization size/MD5 mismatch".into());}
    Ok((raw,md5))
}
/// Resolve only requested message IDs from the verified local English corpus.
/// The graph and source bytes are dropped before returning. Escaping is
/// applied by the caller's TSV writer; raw substitution tokens remain inert.
pub(super) fn selected_messages(client:&Path,wanted:&std::collections::BTreeSet<u32>)->Result<(BTreeMap<u32,String>,String,usize),String>{
    let (raw,md5)=load(client)?;
    let size=raw.len();
    let (g,root)=parse(&raw)?;drop(raw);
    let rows=messages(&g,root)?;
    let mut selected=BTreeMap::new();
    let mut total=0usize;
    for id in wanted{
        if let Some(&node)=rows.get(id){
            let Node::Text(s)=&g.nodes[node]else{return Err(err());};
            total=total.checked_add(s.len()).ok_or_else(err)?;
            if total>64*1024*1024{return Err("Selected localization text limit".into());}
            selected.insert(*id,s.clone());
        }
    }
    Ok((selected,md5,size))
}
fn stage_paths(root:&Path,id:&str)->Result<(PathBuf,PathBuf),String>{
    if id.len()!=32||!id.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid localization stage ID".into());}
    unlinked(root)?;
    let out=root.join("out");match fs::create_dir(&out){Ok(())=>{},Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},Err(e)=>return Err(e.to_string())}
    unlinked(&out)?;
    let final_dir=out.join(format!("semantic-localization-{id}"));let stage=out.join(format!("semantic-localization-{id}.pending"));
    fresh(&final_dir)?;fresh(&stage)?;Ok((stage,final_dir))
}
pub(super) fn run(root:&Path,client:&Path,id:&str)->Result<(),String>{
    super::client_verify::verify_manifest(root,client)?;
    super::client_maintenance::closed_ports()?;
    let (stage,final_dir)=stage_paths(root,id)?;
    let (raw,md5)=load(client)?;let size=raw.len();
    let (g,root_id)=parse(&raw)?;drop(raw);
    let rows=messages(&g,root_id)?;
    fs::create_dir(&stage).map_err(|e|e.to_string())?;
    let mut w=BufWriter::new(OpenOptions::new().write(true).create_new(true).open(stage.join("messages.tsv")).map_err(|e|e.to_string())?);
    writeln!(w,"#message_id\traw_text").map_err(|e|e.to_string())?;
    let mut total=0usize;
    for (id,node) in &rows{
        let Node::Text(s)=&g.nodes[*node]else{return Err(err());};
        let escaped=escape(s);
        total=total.checked_add(escaped.len()+32).ok_or_else(err)?;
        if total>256*1024*1024{return Err("Localization output limit".into());}
        writeln!(w,"{id}\t{escaped}").map_err(|e|e.to_string())?;
    }
    w.flush().and_then(|_|w.get_ref().sync_all()).map_err(|e|e.to_string())?;drop(w);
    let mut receipt=OpenOptions::new().write(true).create_new(true).open(stage.join("COMPLETE")).map_err(|e|e.to_string())?;
    writeln!(receipt,"localization-preview-1\nbuild\t3720952\nlanguage\ten-us\ninput\t{size}\t{md5}\nfile\tmessages.tsv\t{}\t{}",rows.len(),digest(&stage,"messages.tsv")?).and_then(|_|receipt.sync_all()).map_err(|e|e.to_string())?;
    drop(receipt);fresh(&final_dir)?;fs::rename(&stage,&final_dir).map_err(|e|e.to_string())?;
    println!("Native English localization preview: {} message IDs; local staging only, no token evaluation.",rows.len());Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn protocol_zero_data_and_memo(){
        let raw=b"(S'en-us'\n(dI10\n(VHello\\u0020world\\u0021\np1\nNNtsI11\n(g1\nNNtst.";
        let (g,root)=parse(raw).unwrap();let rows=messages(&g,root).unwrap();
        assert_eq!(rows.len(),2);assert_eq!(rows[&10],rows[&11]);
        assert!(matches!(&g.nodes[rows[&10]],Node::Text(s) if s=="Hello world!"));
    }
    #[test]fn escaping_and_unicode(){
        assert_eq!(quoted(b"'caf\\xe9\\n\\t\\\\'").unwrap(),"caf\u{e9}\n\t\\");
        assert_eq!(unicode(b"\\uD83D\\uDE80").unwrap(),"\u{1f680}");
        assert!(unicode(b"\\uD800").is_err());
        assert_eq!(escape("one\ttwo\r\n\\"),"one\\ttwo\\r\\n\\\\");
    }
    #[test]fn rejects_executable_and_malformed_inputs(){
        for raw in [&b"cos\nsystem\n."[..],&b"R."[..],&b"Pbad\n."[..],&b"\x80\x02."[..],&b"(I1\n."[..],&b"g1\n."[..],&b"N.junk"[..]]{assert!(parse(raw).is_err());}
        let duplicate=b"(S'en-us'\n(dI10\n(Vx\nNNtsI10\n(Vy\nNNtst.";
        let (g,root)=parse(duplicate).unwrap();assert!(messages(&g,root).is_err());
        let foreign=b"(S'de'\n(dI10\n(Vx\nNNtst.";
        let (g,root)=parse(foreign).unwrap();assert!(messages(&g,root).is_err());
    }
}
