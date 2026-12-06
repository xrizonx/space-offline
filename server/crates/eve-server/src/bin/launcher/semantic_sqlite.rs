//! Read-only SQLite rowid cache reader for pinned fsdlite resources.
//! No SQL execution, journal replay, extension loading, or writes.
use std::{collections::{BTreeMap,BTreeSet},path::Path};
type R<T>=Result<T,String>;
const MAX_RECORD:usize=16*1024*1024;
const MAX_ROWS:usize=1_000_000;
fn bad()->String{"Unsupported or malformed fsdlite SQLite cache".into()}
fn span(d:&[u8],at:usize,n:usize)->R<&[u8]>{d.get(at..at.checked_add(n).ok_or_else(bad)?).ok_or_else(bad)}
fn be16(d:&[u8],at:usize)->R<usize>{Ok(u16::from_be_bytes(span(d,at,2)?.try_into().unwrap()) as usize)}
fn be32(d:&[u8],at:usize)->R<u32>{Ok(u32::from_be_bytes(span(d,at,4)?.try_into().unwrap()))}
fn varint(d:&[u8],at:&mut usize)->R<u64>{
    let mut v=0u64;
    for i in 0..9{
        let b=*d.get(*at).ok_or_else(bad)?;*at+=1;
        if i==8{return Ok((v<<8)|u64::from(b));}
        v=(v<<7)|u64::from(b&127);
        if b&128==0{return Ok(v);}
    }Err(bad())
}
enum Value<'a>{Null,Int(i64),Real(f64),Text(&'a str),Blob}
fn record(d:&[u8])->R<Vec<Value<'_>>>{
    let mut at=0;let header=usize::try_from(varint(d,&mut at)?).map_err(|_|bad())?;
    if header<at||header>d.len(){return Err(bad());}
    let mut data=header;let mut values=Vec::new();
    while at<header{
        if values.len()>=64{return Err(bad());}
        let serial=varint(&d[..header],&mut at)?;
        let n=match serial{0|8|9=>0,1=>1,2=>2,3=>3,4=>4,5=>6,6|7=>8,10|11=>return Err(bad()),x=>usize::try_from((x-12)/2).map_err(|_|bad())?};
        let bytes=span(d,data,n)?;data+=n;
        values.push(match serial{
            0=>Value::Null,8=>Value::Int(0),9=>Value::Int(1),
            1..=6=>{let mut v=if bytes[0]&128!=0{-1i64}else{0};for &b in bytes{v=(v<<8)|i64::from(b);}Value::Int(v)},
            7=>Value::Real(f64::from_be_bytes(bytes.try_into().unwrap())),x if x%2==0=>Value::Blob,
            _=>Value::Text(std::str::from_utf8(bytes).map_err(|_|bad())?),
        });
    }
    if data!=d.len(){return Err(bad());}Ok(values)
}
struct Db<'a>{raw:&'a[u8],page_size:usize,usable:usize,count:u32}
impl<'a> Db<'a>{
    fn open(raw:&'a[u8])->R<Self>{
        if raw.len()<100||raw.get(..16)!=Some(&b"SQLite format 3\0"[..]){return Err(bad());}
        let n=be16(raw,16)?;let page_size=if n==1{65536}else{n};
        if !page_size.is_power_of_two()||!(512..=65536).contains(&page_size)||raw.len()%page_size!=0{return Err(bad());}
        if raw[18]!=1||raw[19]!=1||raw[21..24]!=[64,32,32]||be32(raw,56)?!=1||be32(raw,24)?!=be32(raw,92)?{return Err(bad());}
        let count=be32(raw,28)?;
        if count==0||count as usize!=raw.len()/page_size{return Err(bad());}
        let usable=page_size.checked_sub(usize::from(raw[20])).ok_or_else(bad)?;
        if usable<480{return Err(bad());}Ok(Self{raw,page_size,usable,count})
    }
    fn page(&self,id:u32)->R<&'a[u8]>{
        if id==0||id>self.count{return Err(bad());}
        span(self.raw,(id as usize-1)*self.page_size,self.usable)
    }
    fn payload(&self,page:&[u8],at:usize,n:usize,seen:&mut BTreeSet<u32>)->R<Vec<u8>>{
        if n==0||n>MAX_RECORD{return Err(bad());}
        let max=self.usable-35;let min=((self.usable-12)*32/255)-23;
        let local=if n<=max{n}else{let k=min+(n-min)%(self.usable-4);if k<=max{k}else{min}};
        let mut out=Vec::with_capacity(n);out.extend_from_slice(span(page,at,local)?);
        if local==n{return Ok(out);}
        let mut next=be32(page,at+local)?;
        while out.len()<n{
            if !seen.insert(next){return Err("SQLite page or overflow chain reused".into());}
            let p=self.page(next)?;next=be32(p,0)?;
            let take=(n-out.len()).min(self.usable-4);
            out.extend_from_slice(span(p,4,take)?);
        }
        if next!=0{return Err(bad());}Ok(out)
    }
    fn table(&self,root:u32,mut visit:impl FnMut(i64,&[Value<'_>])->R<()>)->R<usize>{
        let mut stack=vec![(root,0usize)];let mut seen=BTreeSet::new();let mut last=None;let mut rows=0;
        while let Some((id,depth))=stack.pop(){
            if depth>32||!seen.insert(id){return Err("SQLite b-tree cycle or depth limit".into());}
            let p=self.page(id)?;let h=if id==1{100}else{0};
            let ty=*p.get(h).ok_or_else(bad)?;
            let header=match ty{5=>12,13=>8,_=>return Err("Expected rowid table b-tree".into())};
            let n=be16(p,h+3)?;let ptr=h+header;
            let end=ptr.checked_add(n.checked_mul(2).ok_or_else(bad)?).ok_or_else(bad)?;
            span(p,ptr,n*2)?;
            let content=be16(p,h+5)?;let content=if content==0{65536}else{content};
            if content<end||content>p.len(){return Err(bad());}
            let mut cells=BTreeSet::new();let mut children=Vec::new();
            for i in 0..n{
                let mut at=be16(p,ptr+i*2)?;
                if at<content||at>=p.len()||!cells.insert(at){return Err(bad());}
                if ty==5{
                    let child=be32(p,at)?;at+=4;let _key=varint(p,&mut at)?;children.push((child,depth+1));
                }else{
                    let size=usize::try_from(varint(p,&mut at)?).map_err(|_|bad())?;
                    let key=varint(p,&mut at)? as i64;
                    if last.is_some_and(|k|k>=key){return Err("SQLite rowid order mismatch".into());}last=Some(key);
                    rows+=1;if rows>MAX_ROWS{return Err("SQLite row limit".into());}
                    let bytes=self.payload(p,at,size,&mut seen)?;visit(key,&record(&bytes)?)?;
                }
            }
            if ty==5{
                children.push((be32(p,h+8)?,depth+1));
                if stack.len()+children.len()>MAX_ROWS{return Err(bad());}
                stack.extend(children.into_iter().rev());
            }
        }Ok(rows)
    }
}
fn text<'a>(v:&Value<'a>)->R<&'a str>{if let Value::Text(s)=v{Ok(*s)}else{Err(bad())}}
fn integer(v:&Value<'_>)->R<i64>{if let Value::Int(i)=v{Ok(*i)}else{Err(bad())}}
fn cache_schema(sql:&str)->R<bool>{
    let low=sql.trim().to_ascii_lowercase();
    if !low.starts_with("create table")||low.contains("without rowid")||low.contains("virtual table"){return Err(bad());}
    let start=low.find('(').ok_or_else(bad)?;let end=low.rfind(')').ok_or_else(bad)?;
    if end<=start{return Err(bad());}
    let cols=low[start+1..end].split(',').map(str::trim).collect::<Vec<_>>();
    if cols.len()<3||cols.len()>4{return Err(bad());}
    for (i,key) in ["key","value","time"].iter().enumerate(){
        let col=cols[i].split_whitespace().next().ok_or_else(bad)?.trim_matches(|c:char| matches!(c,'"'|'\''|'['|']')||c as u32==96);
        if col!=*key{return Err("Unexpected fsdlite cache column order".into());}
    }
    if cols.len()==4&&!cols[3].starts_with("primary key"){return Err(bad());}
    let key=cols[0].split_whitespace().collect::<Vec<_>>();
    Ok(key.get(1)==Some(&"integer")&&(cols[0].contains("primary key")||cols.get(3).is_some_and(|v|v.replace(' ',"")=="primarykey(key)")))
}
fn read_cache(raw:&[u8],mut visit:impl FnMut(u32,&str)->R<()>)->R<usize>{
    let db=Db::open(raw)?;let mut cache=None;
    db.table(1,|_,v|{
        if v.len()!=5{return Err(bad());}
        if text(&v[0])?=="table"&&text(&v[1])?=="cache"{
            if cache.is_some()||text(&v[2])?!="cache"{return Err(bad());}
            cache=Some((u32::try_from(integer(&v[3])?).map_err(|_|bad())?,cache_schema(text(&v[4])?)?));
        }Ok(())
    })?;
    let(root,alias)=cache.ok_or("Missing fsdlite cache table")?;
    let mut keys=BTreeSet::new();
    db.table(root,|rowid,v|{
        if v.len()!=3{return Err(bad());}
        let key=match &v[0]{Value::Int(n)=>u32::try_from(*n).map_err(|_|bad())?,Value::Text(s)=>s.parse::<u32>().map_err(|_|bad())?,Value::Null if alias=>u32::try_from(rowid).map_err(|_|bad())?,_=>return Err(bad())};
        if !keys.insert(key){return Err("Duplicate fsdlite cache key".into());}visit(key,text(&v[1])?)
    })
}
pub(super) fn cache_rows(client:&Path,stem:&str,visit:impl FnMut(u32,&str)->R<()>)->R<String>{
    if !["skinlicenses","skins","blueprints","dbuffcollections","fighterabilities","fighterabilitiesbytype","industry_activity_modifier_sources","industry_activity_target_filters"].contains(&stem){return Err("Unsupported fsdlite resource".into());}
    let (raw,md5)=super::semantic_classic::load(client,&format!("res:/staticdata/{stem}.static"))?;
    read_cache(&raw,visit)?;Ok(md5)
}
// Station DB is a fixed client file, not an fsdlite resource. Read its
// sqlite_master table and the required columns by name, never execute SQL.
pub(super) const MAP_OBJECTS:&str="bin64/staticdata/mapObjects.db";
pub(super) const MAP_SOURCE:&str="client:/bin64/staticdata/mapObjects.db";
fn station_schema(sql:&str)->R<(Vec<String>,bool)>{
    let low=sql.trim().to_ascii_lowercase();
    if !low.starts_with("create table")||low.contains("without rowid")||low.contains("generated")||low.contains("/*")||low.contains("--"){return Err("Unsupported npcStations table layout".into());}
    let start=low.find('(').ok_or_else(bad)?;let end=low.rfind(')').ok_or_else(bad)?;
    if end<=start{return Err(bad());}
    let mut items=Vec::new();let mut begin=start+1;let mut depth=0usize;let mut quote=None;
    for (i,c) in low.char_indices().filter(|(i,_)|*i>start&&*i<end){
        if let Some(q)=quote{if c==q{quote=None;}continue;}
        match c{
            '\''|'"'|'`'=>quote=Some(c),'['=>quote=Some(']'),
            '('=>depth+=1,')'=>depth=depth.checked_sub(1).ok_or_else(bad)?,
            ',' if depth==0=>{items.push(low[begin..i].trim());begin=i+1;},_=>{}
        }
    }
    if depth!=0||quote.is_some(){return Err(bad());}items.push(low[begin..end].trim());
    let mut cols=Vec::new();let mut alias=false;
    for item in items{
        let mut words=item.split_whitespace();
        let name=words.next().ok_or_else(bad)?.trim_matches(|c:char|matches!(c,'"'|'\''|'['|']')||c as u32==96);
        if ["constraint","primary","unique","check","foreign"].contains(&name){
            let compact=item.chars().filter(|c|!c.is_whitespace()).collect::<String>();
            if compact.contains("primarykey(stationid)")&&cols.iter().any(|s:&String|s=="stationid"){alias=true;}
            continue;
        }
        if !name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')||cols.iter().any(|s|s==name){return Err(bad());}
        if name=="stationid"&&words.next()==Some("integer")&&item.contains("primary key")&&!item.contains(" desc"){alias=true;}
        cols.push(name.to_owned());
    }
    if cols.is_empty()||cols.len()>64{return Err(bad());}Ok((cols,alias))
}
fn number(v:&Value<'_>)->R<f64>{
    let n=match v{Value::Int(i)=>*i as f64,Value::Real(x)=>*x,_=>return Err(bad())};
    if !n.is_finite(){return Err(bad());}Ok(n)
}
pub(super) type Station=(u32,u32,u32,u32,f64,f64);
fn read_stations(raw:&[u8])->R<Vec<Station>>{
    let db=Db::open(raw)?;let mut schema=None;
    db.table(1,|_,v|{
        if v.len()!=5{return Err(bad());}
        if text(&v[0])?=="table"&&text(&v[1])?.eq_ignore_ascii_case("npcStations"){
            if schema.is_some()||!text(&v[2])?.eq_ignore_ascii_case("npcStations"){return Err(bad());}
            schema=Some((u32::try_from(integer(&v[3])?).map_err(|_|bad())?,station_schema(text(&v[4])?)?));
        }Ok(())
    })?;
    let(root,(cols,alias))=schema.ok_or("Missing npcStations table")?;
    let names=["stationid","solarsystemid","ownerid","operationid","reprocessingefficiency","reprocessingstationstake"];
    let ix=names.iter().map(|k|cols.iter().position(|c|c==k).ok_or_else(||format!("Missing npcStations column {k}"))).collect::<R<Vec<_>>>()?;
    let mut rows=BTreeMap::new();
    db.table(root,|rowid,v|{
        if v.len()!=cols.len(){return Err("npcStations record column count mismatch".into());}
        let id=|i:usize|->R<u32>{
            let n=if i==0&&alias&&matches!(v[ix[i]],Value::Null){rowid}else{integer(&v[ix[i]])?};
            u32::try_from(n).map_err(|_|bad())
        };
        let station=id(0)?;let row=(station,id(1)?,id(2)?,id(3)?,number(&v[ix[4]])?,number(&v[ix[5]])?);
        if rows.insert(station,row).is_some(){return Err("Duplicate npcStations stationID".into());}Ok(())
    })?;
    if rows.is_empty(){return Err("Empty npcStations table".into());}Ok(rows.into_values().collect())
}
pub(super) fn map_station_rows(client:&Path)->R<(Vec<Station>,String)>{
    use std::io::Read;
    let path=super::bundle_verify::rel_path(client,MAP_OBJECTS)?;
    for suffix in ["-wal","-shm","-journal"]{
        let side=path.with_file_name(format!("mapObjects.db{suffix}"));
        if side.try_exists().map_err(|e|e.to_string())?{return Err("mapObjects.db has SQLite sidecars; close the client and restore stock database".into());}
    }
    let mut raw=Vec::new();
    std::fs::File::open(path).map_err(|e|e.to_string())?.take(256*1024*1024+1).read_to_end(&mut raw).map_err(|e|e.to_string())?;
    if raw.len()>256*1024*1024{return Err("mapObjects.db exceeds native limit".into());}
    let rows=read_stations(&raw)?;
    let md5=super::md5::digest(raw.as_slice()).map_err(|_|"mapObjects.db hash failed")?;
    Ok((rows,md5))
}
// Strict bounded data-only JSON decoder for selected cache projections.
pub(super) enum Json{Null,Bool(bool),Int(i64),Number(f64),Text(String),List(Vec<Json>),Object(BTreeMap<String,Json>)}
struct Parser<'a>{d:&'a[u8],at:usize,left:usize}
impl Parser<'_>{
    fn ws(&mut self){while self.d.get(self.at).is_some_and(|b|matches!(b,b' '|b'\t'|b'\r'|b'\n')){self.at+=1;}}
    fn byte(&mut self,b:u8)->R<()>{self.ws();if self.d.get(self.at)!=Some(&b){return Err(bad());}self.at+=1;Ok(())}
    fn token(&mut self,s:&[u8])->R<()>{if span(self.d,self.at,s.len())?!=s{return Err(bad());}self.at+=s.len();Ok(())}
    fn hex4(&mut self)->R<u32>{
        let s=std::str::from_utf8(span(self.d,self.at,4)?).map_err(|_|bad())?;
        if !s.bytes().all(|b|b.is_ascii_hexdigit()){return Err(bad());}self.at+=4;u32::from_str_radix(s,16).map_err(|_|bad())
    }
    fn string(&mut self)->R<String>{
        self.byte(b'"')?;let mut out=String::new();let mut start=self.at;
        loop{
            let b=*self.d.get(self.at).ok_or_else(bad)?;self.at+=1;
            match b{
                b'"'|b'\\'=>{
                    out.push_str(std::str::from_utf8(&self.d[start..self.at-1]).map_err(|_|bad())?);
                    if b==b'"'{return Ok(out);}
                    let e=*self.d.get(self.at).ok_or_else(bad)?;self.at+=1;
                    out.push(match e{
                        b'"'=>'"',b'\\'=>'\\',b'/'=>'/',b'b'=>'\u{8}',b'f'=>'\u{c}',b'n'=>'\n',b'r'=>'\r',b't'=>'\t',
                        b'u'=>{let mut c=self.hex4()?;if (0xd800..=0xdbff).contains(&c){self.token(b"\\u")?;let low=self.hex4()?;if !(0xdc00..=0xdfff).contains(&low){return Err(bad());}c=0x10000+((c-0xd800)<<10)+(low-0xdc00);}char::from_u32(c).ok_or_else(bad)?},
                        _=>return Err(bad())
                    });start=self.at;
                }
                0..=31=>return Err(bad()),_=>{}
            }
        }
    }
    fn number(&mut self)->R<Json>{
        let start=self.at;if self.d.get(self.at)==Some(&b'-'){self.at+=1;}
        match self.d.get(self.at){Some(b'0')=>self.at+=1,Some(b'1'..=b'9')=>{self.at+=1;while self.d.get(self.at).is_some_and(u8::is_ascii_digit){self.at+=1;}},_=>return Err(bad())}
        let mut real=false;
        if self.d.get(self.at)==Some(&b'.'){real=true;self.at+=1;let p=self.at;while self.d.get(self.at).is_some_and(u8::is_ascii_digit){self.at+=1;}if self.at==p{return Err(bad());}}
        if matches!(self.d.get(self.at),Some(b'e'|b'E')){real=true;self.at+=1;if matches!(self.d.get(self.at),Some(b'+'|b'-')){self.at+=1;}let p=self.at;while self.d.get(self.at).is_some_and(u8::is_ascii_digit){self.at+=1;}if self.at==p{return Err(bad());}}
        let s=std::str::from_utf8(&self.d[start..self.at]).map_err(|_|bad())?;
        if !real{return Ok(Json::Int(s.parse().map_err(|_|bad())?));}
        let n=s.parse::<f64>().map_err(|_|bad())?;if !n.is_finite(){return Err(bad());}Ok(Json::Number(n))
    }
    fn value(&mut self,depth:usize)->R<Json>{
        if depth>48||self.left==0{return Err(bad());}self.left-=1;self.ws();
        match self.d.get(self.at){
            Some(b'n')=>{self.token(b"null")?;Ok(Json::Null)},Some(b't')=>{self.token(b"true")?;Ok(Json::Bool(true))},Some(b'f')=>{self.token(b"false")?;Ok(Json::Bool(false))},
            Some(b'"')=>{Ok(Json::Text(self.string()?))},Some(b'-'|b'0'..=b'9')=>self.number(),
            Some(b'[')=>{self.at+=1;self.ws();let mut v=Vec::new();
                if self.d.get(self.at)!=Some(&b']'){loop{v.push(self.value(depth+1)?);self.ws();if self.d.get(self.at)!=Some(&b','){break;}self.at+=1;}}
                self.byte(b']')?;Ok(Json::List(v))},
            Some(b'{')=>{self.at+=1;self.ws();let mut m=BTreeMap::new();
                if self.d.get(self.at)!=Some(&b'}'){loop{let key=self.string()?;self.byte(b':')?;if m.insert(key,self.value(depth+1)?).is_some(){return Err(bad());}self.ws();if self.d.get(self.at)!=Some(&b','){break;}self.at+=1;}}
                self.byte(b'}')?;Ok(Json::Object(m))},_=>Err(bad())
        }
    }
}
pub(super) fn json(s:&str)->R<Json>{
    if s.len()>MAX_RECORD{return Err(bad());}
    let mut p=Parser{d:s.as_bytes(),at:0,left:250000};let v=p.value(0)?;p.ws();if p.at!=p.d.len(){return Err(bad());}Ok(v)
}
impl Json{
    pub(super) fn field(&self,k:&str)->R<Option<&Self>>{match self{Self::Object(m)=>Ok(m.get(k)),_=>Err(bad())}}
    pub(super) fn id(&self,k:&str)->R<u32>{match self.field(k)?{Some(Self::Int(i))=>u32::try_from(*i).map_err(|_|bad()),_=>Err(bad())}}
    pub(super) fn object(&self)->R<&BTreeMap<String,Self>>{match self{Self::Object(m)=>Ok(m),_=>Err(bad())}}
    pub(super) fn list(&self,k:&str)->R<&[Self]>{match self.field(k)?{None|Some(Self::Null)=>Ok(&[]),Some(Self::List(v))=>Ok(v),_=>Err(bad())}}
    pub(super) fn string(&self,k:&str)->R<&str>{match self.field(k)?{None|Some(Self::Null)=>Ok(""),Some(Self::Text(s))=>Ok(s),_=>Err(bad())}}
    pub(super) fn opt_int(&self,k:&str)->R<Option<i64>>{match self.field(k)?{None|Some(Self::Null)=>Ok(None),Some(Self::Int(i))=>Ok(Some(*i)),_=>Err(bad())}}
    pub(super) fn opt_number(&self,k:&str)->R<Option<f64>>{match self.field(k)?{None|Some(Self::Null)=>Ok(None),Some(Self::Int(i))=>Ok(Some(*i as f64)),Some(Self::Number(n))=>Ok(Some(*n)),_=>Err(bad())}}
    pub(super) fn signed(&self,k:&str)->R<i64>{match self.field(k)?{Some(Self::Int(i))=>Ok(*i),_=>Err(bad())}}
    pub(super) fn flag(&self,k:&str)->R<u8>{match self.field(k)?{None|Some(Self::Null|Self::Bool(false)|Self::Int(0))=>Ok(0),Some(Self::Bool(true)|Self::Int(1))=>Ok(1),_=>Err(bad())}}
    pub(super) fn ids(&self,k:&str)->R<BTreeSet<u32>>{match self.field(k)?{
        None|Some(Self::Null)=>Ok(BTreeSet::new()),Some(Self::List(v))=>v.iter().map(|v|match v{Self::Int(i)=>u32::try_from(*i).map_err(|_|bad()),_=>Err(bad())}).collect(),_=>Err(bad())
    }}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn station_schema_and_real_values(){
        let(c,alias)=station_schema("CREATE TABLE npcStations (stationID INTEGER PRIMARY KEY, solarSystemID INTEGER, ownerID INT, operationID INT, reprocessingEfficiency REAL, reprocessingStationsTake REAL, CHECK (operationID >= 0))").unwrap();
        assert!(alias);assert_eq!(c.len(),6);assert_eq!(c[5],"reprocessingstationstake");
        assert!(station_schema("CREATE TABLE npcStations (stationID INTEGER) WITHOUT ROWID").is_err());
        assert!(station_schema("CREATE TABLE npcStations (stationID INT, stationID INT)").is_err());
        let mut raw=vec![2,7];raw.extend(0.125f64.to_be_bytes());
        assert_eq!(number(&record(&raw).unwrap()[0]).unwrap(),0.125);
    }
    #[test]fn record_and_json_bounds(){
        let bytes=[4,1,17,0,7,b'{',b'}'];
        let v=record(&bytes).unwrap();assert_eq!(integer(&v[0]).unwrap(),7);assert_eq!(text(&v[1]).unwrap(),"{}");
        assert!(record(&bytes[..6]).is_err());
        let j=json(r#"{"skinID":7,"types":[2,1,2],"visibleTranquility":true,"name":"\uD83D\uDE80"}"#).unwrap();
        assert_eq!(j.id("skinID").unwrap(),7);assert_eq!(j.flag("visibleTranquility").unwrap(),1);assert_eq!(j.ids("types").unwrap(),BTreeSet::from([1,2]));
        for s in ["{\"a\":1,\"a\":2}","[1,]","01","\"\\uD800\"","1e9999"]{assert!(json(s).is_err());}
        assert!(cache_schema("CREATE TABLE cache (key INTEGER PRIMARY KEY, value TEXT, time REAL)").unwrap());
        assert!(cache_schema("CREATE TABLE cache (value TEXT, key INT, time REAL)").is_err());
    }
    #[test]fn bounded_overflow(){
        let raw=vec![0;1024];let db=Db{raw:&raw,page_size:512,usable:512,count:2};
        let mut page=vec![0;512];let n=600;let min=((512-12)*32/255)-23;let k=min+(n-min)%(512-4);let local=if k>477{min}else{k};
        page[local..local+4].copy_from_slice(&2u32.to_be_bytes());
        assert_eq!(db.payload(&page,0,n,&mut BTreeSet::new()).unwrap().len(),n);
        page[local..local+4].copy_from_slice(&3u32.to_be_bytes());
        assert!(db.payload(&page,0,n,&mut BTreeSet::new()).is_err());
    }
}
