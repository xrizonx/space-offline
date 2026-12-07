//! Bounded, data-only Python 2.7 marshal/bytecode reader for the single
//! facwarMaxLPPayout literal. Never execute client code, import modules,
//! resolve callables or evaluate expressions. Uses the locally unpacked,
//! provenance-bound pyc files from the existing preparation workflow.
use std::{collections::BTreeMap,fs::File,io::Read,path::Path};
use super::bundle_verify::{rel_path,digest};
pub(super) const APP:&str="pyc:eve/common/lib/appConst.pyc";
pub(super) const GROUPS:&str="pyc:inventorycommon/const.pyc";
const CAP:usize=64*1024*1024;
const COUNT:usize=2_000_000;
const DEPTH:usize=96;
type R<T>=Result<T,String>;
fn bad()->String{"Malformed or unsupported Python 2.7 marshal".into()}
enum Value<'a>{Int(i64),Bytes(&'a[u8]),Tuple(Vec<Value<'a>>),Other}
struct Code<'a>{bytes:&'a[u8],consts:Vec<Value<'a>>,names:Vec<Value<'a>>}
struct Reader<'a>{data:&'a[u8],at:usize,intern:Vec<&'a[u8]>,nodes:usize}
impl<'a> Reader<'a>{
    fn take(&mut self,n:usize)->R<&'a[u8]>{
        let end=self.at.checked_add(n).ok_or_else(bad)?;let s=self.data.get(self.at..end).ok_or_else(bad)?;self.at=end;Ok(s)
    }
    fn byte(&mut self)->R<u8>{Ok(self.take(1)?[0])}
    fn i32(&mut self)->R<i32>{Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))}
    fn count(&mut self,limit:usize)->R<usize>{let n=usize::try_from(self.i32()?).map_err(|_|bad())?;if n>limit{return Err("Marshal length limit".into());}Ok(n)}
    fn bytes(&mut self)->R<&'a[u8]>{let n=self.count(CAP)?;self.take(n)}
    fn value(&mut self,d:usize)->R<Value<'a>>{
        if d>DEPTH||self.nodes>=COUNT{return Err("Marshal complexity limit".into());}self.nodes+=1;
        match self.byte()?{
            b'N'|b'F'|b'T'|b'S'|b'.'=>Ok(Value::Other),
            b'i'=>Ok(Value::Int(i64::from(self.i32()?))),
            b'I'=>Ok(Value::Int(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))),
            b'l'=>{
                let signed=self.i32()?;let n=signed.unsigned_abs() as usize;if n>COUNT{return Err("Marshal long limit".into());}
                let mut value=0i128;
                for i in 0..n{let digit=u16::from_le_bytes(self.take(2)?.try_into().unwrap());
                    if digit>=32768{return Err(bad());}if i<5{value|=i128::from(digit)<<(15*i);}}
                if n>5{return Ok(Value::Other);}if signed<0{value=-value;}
                Ok(i64::try_from(value).map(Value::Int).unwrap_or(Value::Other))
            }
            b's'|b'u'=>Ok(Value::Bytes(self.bytes()?)),
            b't'=>{let s=self.bytes()?;if self.intern.len()>=COUNT{return Err("Marshal intern limit".into());}self.intern.push(s);Ok(Value::Bytes(s))}
            b'R'=>{let n=self.count(COUNT)?;Ok(Value::Bytes(*self.intern.get(n).ok_or_else(bad)?))}
            b'f'=>{let n=self.byte()? as usize;self.take(n)?;Ok(Value::Other)}
            b'x'=>{for _ in 0..2{let n=self.byte()? as usize;self.take(n)?;}Ok(Value::Other)}
            b'g'=>{self.take(8)?;Ok(Value::Other)}
            b'y'=>{self.take(16)?;Ok(Value::Other)}
            b'('=>{let n=self.count(COUNT)?;let mut out=Vec::with_capacity(n.min(65536));for _ in 0..n{out.push(self.value(d+1)?);}Ok(Value::Tuple(out))}
            b'['|b'<'|b'>'=>{let n=self.count(COUNT)?;for _ in 0..n{self.value(d+1)?;}Ok(Value::Other)}
            b'{'=>{loop{if self.data.get(self.at)==Some(&b'0'){self.at+=1;break;}self.value(d+1)?;self.value(d+1)?;}Ok(Value::Other)}
            b'c'=>{self.code(d+1)?;Ok(Value::Other)}
            _=>Err(bad())
        }
    }
    fn code(&mut self,d:usize)->R<Code<'a>>{
        if d>DEPTH{return Err("Marshal code depth limit".into());}
        for _ in 0..4{self.i32()?;}
        let Value::Bytes(bytes)=self.value(d+1)?else{return Err(bad());};
        let Value::Tuple(consts)=self.value(d+1)?else{return Err(bad());};
        let Value::Tuple(names)=self.value(d+1)?else{return Err(bad());};
        // varnames, freevars, cellvars, filename, name.
        for _ in 0..5{self.value(d+1)?;}
        self.i32()?;self.value(d+1)?;
        Ok(Code{bytes,consts,names})
    }
}
fn parse(raw:&[u8])->R<Code<'_>>{
    if raw.len()<9||raw.len()>CAP||raw[..4]!=[3,243,13,10]||raw[8]!=b'c'{return Err("Not a bounded Python 2.7 code object".into());}
    let mut r=Reader{data:raw,at:9,intern:vec![],nodes:0};let code=r.code(0)?;
    if r.at!=raw.len(){return Err("Trailing marshal data".into());}Ok(code)
}
#[derive(Clone,Copy)]
struct Op{op:u8,arg:usize}
fn ops(bytes:&[u8])->R<Vec<Op>>{
    let mut out=Vec::new();let mut at=0;let mut ext=0usize;
    while at<bytes.len(){
        if out.len()>=COUNT{return Err("Bytecode instruction limit".into());}
        let op=bytes[at];at+=1;
        let arg=if op>=90{let b=bytes.get(at..at+2).ok_or_else(bad)?;at+=2;ext|u16::from_le_bytes(b.try_into().unwrap())as usize}
            else{if ext!=0{return Err("Invalid extended argument".into());}0};
        ext=0;if op==145{ext=arg.checked_mul(65536).ok_or_else(bad)?;continue;}
        out.push(Op{op,arg});
    }
    if ext!=0{return Err("Dangling extended argument".into());}Ok(out)
}
fn name<'a>(code:&'a Code<'a>,arg:usize)->R<&'a str>{
    let Some(Value::Bytes(s))=code.names.get(arg)else{return Err("Invalid bytecode name".into());};
    std::str::from_utf8(s).map_err(|_|"Invalid bytecode name encoding".into())
}
fn constant(code:&Code<'_>,arg:usize)->R<Option<i64>>{
    match code.consts.get(arg){Some(Value::Int(v))=>Ok(Some(*v)),Some(_)=>Ok(None),None=>Err("Invalid bytecode constant index".into())}
}
fn groups(code:&Code<'_>)->R<BTreeMap<String,i64>>{
    let mut out=BTreeMap::new();let mut pending=None;
    for op in ops(code.bytes)?{
        if op.op==100{pending=constant(code,op.arg)?;}
        else if op.op==90{if let Some(v)=pending.take(){out.insert(name(code,op.arg)?.to_owned(),v);}}
        else{pending=None;}
    }Ok(out)
}
fn payouts(code:&Code<'_>,groups:&BTreeMap<String,i64>)->R<Vec<String>>{
    let ops=ops(code.bytes)?;let mut end=None;
    for(i,op)in ops.iter().enumerate(){if op.op==90&&name(code,op.arg)?=="facwarMaxLPPayout"{end=Some(i);break;}}
    let mut i=end.ok_or("facwarMaxLPPayout not found")?;
    let mut rows=BTreeMap::new();
    while i>=3&&ops[i-1].op==54{
        let k=ops[i-2];let v=ops[i-3];
        if k.op!=101||v.op!=100{return Err("FW payout is not a literal name/constant entry".into());}
        let group=groups.get(name(code,k.arg)?).copied().ok_or("Unknown FW payout group constant")?;
        let value=constant(code,v.arg)?.ok_or("Non-integer FW payout")?;
        if group<=0||value<0||rows.insert(group,value).is_some(){return Err("Invalid or duplicate FW payout group".into());}
        i-=3;
    }
    if i==0||ops[i-1].op!=105||rows.is_empty(){return Err("FW payout is not a nonempty literal map".into());}
    Ok(rows.into_iter().map(|(g,v)|format!("{g}\t{v}")).collect())
}
fn verify_provenance(root:&Path,client:&Path)->R<()>{
    let mut stamp=String::new();File::open(rel_path(root,"out/pyc-source.sha256")?).map_err(|_|"Missing local pyc provenance; prepare the client code first")?.take(257).read_to_string(&mut stamp).map_err(|e|e.to_string())?;
    let want=stamp.trim();
    if want.len()!=64||!want.bytes().all(|b|b.is_ascii_hexdigit())||!digest(client,"code.ccp")?.eq_ignore_ascii_case(want){return Err("Local pyc provenance does not match selected code.ccp".into());}
    Ok(())
}
fn read(root:&Path,source:&str)->R<(Vec<u8>,String)>{
    if ![APP,GROUPS].contains(&source){return Err("Unsupported pyc source".into());}
    let rel=format!("out/pyc/{}",source.strip_prefix("pyc:").ok_or_else(bad)?);
    let mut bytes=Vec::new();File::open(rel_path(root,&rel)?).map_err(|_|"Required locally unpacked Python 2.7 file missing")?.take(CAP as u64+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len()>CAP{return Err("Local bytecode exceeds limit".into());}
    let hash=super::md5::digest(bytes.as_slice()).map_err(|_|"Local bytecode hash failed")?;Ok((bytes,hash))
}
pub(super) fn verify(root:&Path,client:&Path,source:&str,expected:&str)->R<()>{
    verify_provenance(root,client)?;let(_,hash)=read(root,source)?;
    if !hash.eq_ignore_ascii_case(expected){return Err("Local FW bytecode changed since staging".into());}Ok(())
}
pub(super) fn rows(root:&Path,client:&Path)->R<(Vec<String>,Vec<(String,String)>)>{
    verify_provenance(root,client)?;
    let(g,gh)=read(root,GROUPS)?;let groups=groups(&parse(&g)?)?;drop(g);
    let(a,ah)=read(root,APP)?;let rows=payouts(&parse(&a)?,&groups)?;
    Ok((rows,vec![(APP.into(),ah),(GROUPS.into(),gh)]))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn literal_payout_and_group_resolution(){
        let g=Code{bytes:&[100,0,0,90,0,0],consts:vec![Value::Int(25)],names:vec![Value::Bytes(b"groupFrigate")]};
        let group=groups(&g).unwrap();
        let a=Code{bytes:&[105,1,0,100,0,0,101,0,0,54,90,1,0],consts:vec![Value::Int(100)],names:vec![Value::Bytes(b"groupFrigate"),Value::Bytes(b"facwarMaxLPPayout")]};
        assert_eq!(payouts(&a,&group).unwrap(),vec!["25\t100"]);assert!(payouts(&a,&BTreeMap::new()).is_err());
        assert!(parse(&[0;9]).is_err());assert!(ops(&[145,1,0]).is_err());
    }
    #[test]fn marshal_data_only_code(){
        let mut raw=vec![3,243,13,10,0,0,0,0,b'c'];raw.extend([0;16]);
        raw.extend([b's',1,0,0,0,83]); // RETURN_VALUE
        for _ in 0..5{raw.extend([b'(',0,0,0,0]);} // consts, names, var/free/cell
        for _ in 0..2{raw.extend([b's',0,0,0,0]);}
        raw.extend([0;4]);raw.extend([b's',0,0,0,0]);
        assert_eq!(parse(&raw).unwrap().bytes,&[83]);raw.push(0);assert!(parse(&raw).is_err());
    }
}
