//! Restricted optimized FSD YAML sidecar grammar from tools/fsd.py.
//! No tags, constructors, includes or merge keys; aliases reference inert
//! nodes already parsed. Not a general-purpose YAML parser.
use std::collections::BTreeMap;
use super::semantic_localization::{Graph,Node};
const CAP:usize=8*1024*1024;
const MAX_NODES:usize=100_000;
const DEPTH:usize=48;
type R<T>=Result<T,String>;
fn bad()->String{"Unsupported or malformed optimized FSD YAML".into()}
struct Parser{nodes:Vec<Node>,anchors:BTreeMap<String,usize>}
fn name(s:&str)->bool{!s.is_empty()&&s.len()<=128&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-')}
impl Parser{
    fn put(&mut self,n:Node)->R<usize>{if self.nodes.len()>=MAX_NODES{return Err(bad());}let i=self.nodes.len();self.nodes.push(n);Ok(i)}
    fn anchor(&mut self,key:&str,id:usize)->R<usize>{if !name(key)||self.anchors.insert(key.to_owned(),id).is_some(){return Err(bad());}Ok(id)}
    fn scalar(&mut self,s:&str)->R<usize>{
        let s=s.trim();
        if let Some(key)=s.strip_prefix('*'){return self.anchors.get(key).copied().ok_or_else(bad);}
        if s.starts_with(['!','&','[','{','|','>'])||s=="<<"{return Err(bad());}
        let n=if s.starts_with('\'')&&s.ends_with('\'')&&s.len()>=2{
            let inner=&s[1..s.len()-1];let mut out=String::new();let mut it=inner.chars().peekable();
            while let Some(c)=it.next(){if c=='\''&&it.next_if_eq(&'\'').is_none(){return Err(bad());}out.push(c);}Node::Text(out)
        }else if s.starts_with('"')&&s.ends_with('"')&&s.len()>=2{
            let inner=&s[1..s.len()-1];if inner.contains(['\\','"']){return Err(bad());}Node::Text(inner.to_owned())
        }else if s.starts_with(['\'','"']){return Err(bad());}
        else{match s{"null"|"Null"|"NULL"|"~"|""=>Node::None,"true"|"True"|"TRUE"|"yes"|"Yes"|"YES"|"on"|"On"|"ON"=>Node::Bool(true),"false"|"False"|"FALSE"|"no"|"No"|"NO"|"off"|"Off"|"OFF"=>Node::Bool(false),_=>{
            if let Ok(n)=s.parse::<i64>(){Node::Int(n)}
            else if let Ok(n)=s.parse::<f64>(){if !n.is_finite(){return Err(bad());}Node::Float(n)}
            else{if s.contains(['[',']','{','}',',']){return Err(bad());}Node::Text(s.to_owned())}
        }}};
        self.put(n)
    }
    fn value(&mut self,s:&str,depth:usize)->R<usize>{
        if depth>DEPTH{return Err(bad());}
        let s=s.trim();
        if let Some(rest)=s.strip_prefix('&'){
            let end=rest.find(char::is_whitespace).ok_or_else(bad)?;
            let id=self.value(rest[end..].trim(),depth+1)?;return self.anchor(&rest[..end],id);
        }
        if let Some(inner)=s.strip_prefix('{').and_then(|v|v.strip_suffix('}')){
            let mut pairs=Vec::new();
            for part in split(inner,',')?{
                let (k,v)=mapping(part)?;
                pairs.push(self.scalar(k)?);pairs.push(self.value(v,depth+1)?);
            }return self.put(Node::Dict(pairs));
        }
        if let Some(inner)=s.strip_prefix('[').and_then(|v|v.strip_suffix(']')){
            let mut vals=Vec::new();for v in split(inner,',')?{vals.push(self.value(v,depth+1)?);}
            return self.put(Node::List(vals));
        }
        self.scalar(s)
    }
    fn block(&mut self,lines:&[(usize,String)],i:&mut usize,indent:usize,depth:usize)->R<usize>{
        if depth>DEPTH{return Err(bad());}
        let mut pairs=Vec::new();
        while let Some((n,s))=lines.get(*i){
            if *n<indent{break;}if *n!=indent{return Err(bad());}
            let (k,v)=mapping(s)?;let key=self.scalar(k)?;*i+=1;
            let (anchor,v)=if let Some(rest)=v.strip_prefix('&'){
                let end=rest.find(char::is_whitespace).unwrap_or(rest.len());
                (Some(&rest[..end]),rest[end..].trim())
            }else{(None,v)};
            let child=if v.is_empty()&&lines.get(*i).is_some_and(|(n,_)|*n>indent){
                self.block(lines,i,lines[*i].0,depth+1)?
            }else{self.value(v,depth+1)?};
            if let Some(a)=anchor{self.anchor(a,child)?;}
            pairs.extend([key,child]);
            if pairs.len()>MAX_NODES*2{return Err(bad());}
        }
        self.put(Node::Dict(pairs))
    }
}
// Scan separators outside quoted strings and flow collections. Wrapped
// collections are joined only if their bracket stack is still open.
fn scan(s:&str,separator:char,complete:bool)->R<(Vec<usize>,usize)>{
    let mut stack=Vec::new();let mut quote=None;let mut hits=Vec::new();let mut it=s.char_indices().peekable();
    while let Some((i,c))=it.next(){
        if let Some(q)=quote{
            if c==q{if q=='\''&&it.peek().is_some_and(|(_,v)|*v=='\''){it.next();}else{quote=None;}}
            else if q=='"'&&c=='\\'{return Err(bad());}
            continue;
        }
        match c{
            '\''|'"'=>quote=Some(c),
            '['|'{'=>{stack.push(c);if stack.len()>DEPTH{return Err(bad());}},
            ']'|'}'=>{let expected=if c==']'{'['}else{'{'};if stack.pop()!=Some(expected){return Err(bad());}},
            _ if c==separator&&stack.is_empty()=>hits.push(i),
            _=>{}
        }
    }
    if quote.is_some()||(complete&&!stack.is_empty()){return Err(bad());}Ok((hits,stack.len()))
}
fn split(s:&str,separator:char)->R<Vec<&str>>{
    if s.trim().is_empty(){return Ok(Vec::new());}
    let (hits,_)=scan(s,separator,true)?;let mut parts=Vec::new();let mut start=0;
    for p in hits.into_iter().chain(std::iter::once(s.len())){
        let part=s[start..p].trim();if part.is_empty(){return Err(bad());}parts.push(part);start=p.saturating_add(1);
    }Ok(parts)
}
fn mapping(s:&str)->R<(&str,&str)>{
    let (hits,_)=scan(s,':',true)?;let p=*hits.first().ok_or_else(bad)?;
    let key=s[..p].trim();if key.is_empty()||key=="<<"{return Err(bad());}
    Ok((key,s[p+1..].trim()))
}
pub(super) fn parse(raw:&[u8])->R<(Graph,usize)>{
    if raw.is_empty()||raw.len()>CAP{return Err(bad());}
    let text=std::str::from_utf8(raw).map_err(|_|bad())?;
    let mut lines:Vec<(usize,String)>=Vec::new();let mut open=0;
    for raw in text.lines(){
        if raw.trim().is_empty(){continue;}
        if raw.contains('\t'){return Err(bad());}
        let indent=raw.len()-raw.trim_start_matches(' ').len();
        let body=raw.trim();if indent>256||body.starts_with(['#','%'])||body=="---"||body=="..."{return Err(bad());}
        if open>0{
            let last=lines.last_mut().ok_or_else(bad)?;last.1.push(' ');last.1.push_str(body);
            if last.1.len()>512*1024{return Err(bad());}
            open=scan(&last.1,',',false)?.1;
        }else{open=scan(body,',',false)?.1;lines.push((indent,body.to_owned()));}
        if lines.len()>MAX_NODES{return Err(bad());}
    }
    if open!=0||lines.is_empty(){return Err(bad());}
    let mut p=Parser{nodes:Vec::new(),anchors:BTreeMap::new()};let mut i=0;
    let root=p.block(&lines,&mut i,lines[0].0,0)?;
    if i!=lines.len(){return Err(bad());}Ok((Graph::from_schema_nodes(p.nodes),root))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn flow_and_alias(){
        let (g,id)=parse(b"type: object\nattributes: {a: &s {type: int, size: 4},\n  b: *s}\nconstantAttributeOffsets: {a: 0, b: 4}\nsize: 8\n").unwrap();
        let Node::Dict(root)=&g.nodes[id]else{panic!("mapping")};
        let Node::Dict(attrs)=&g.nodes[root[3]]else{panic!("attributes")};
        assert_eq!(attrs[1],attrs[3]);
        for raw in [b"a: !python/object x".as_slice(),b"a: *missing",b"a: [1, 2",b"a: {x: 1,, y: 2}"]{assert!(parse(raw).is_err());}
    }
}
