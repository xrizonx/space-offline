//! Pinned offline client patch generation preview. No file publication.
//! Only the compiled, exact manifest is accepted; no arbitrary offsets.
use std::io::{Read, Write};
use std::path::Path;
use super::{client_verify::{sha,verify_manifest},bundle_verify::rel_path};
struct Site { offset: usize, bytes: &'static [u8], window: usize, stock: &'static str, patched: &'static str }
struct Pin { rel: &'static str, size: usize, stock: &'static str, patched: &'static str, sites: &'static [Site] }
const PINS: &[Pin] = &[
    Pin { rel: "bin64/blue.dll", size: 12078768, stock: "b0f414928f17d745d0f84b21babdf81f3f80f37ff5ef5ccaf52111bd96989518", patched: "6e7a147623aa5be03f856959b6ccb11c1111d0884953fd3ebd96b0f5c421da1a", sites: &[
        Site { offset: 2051478, bytes: &[72, 49, 219, 144], window: 16, stock: "f276b3d534e4cc869353586dd367ea38bb7f5f47178dcccd547942764bf6dd43", patched: "87b0b6416b1fae17e5f80a8c2db87081a988b8cd36e82cccea2d4580b73f7f95" },
    ] },
    Pin { rel: "bin64/exefile.exe", size: 1003184, stock: "0576f516229b54fa20c38c2b2f08ba7543be2c99c85a5de30890597fa510bc0b", patched: "3e28b2625083b490225fba08bf426b4ba38c364a0b2919bed5da7aa569d3bf13", sites: &[
        Site { offset: 43732, bytes: &[0, 0, 0, 0], window: 16, stock: "c48a6da991fd9051236ca7b99c5951d102c6181f90ad86545194088f4289baf5", patched: "4f3c94e6bb84fbf00835d280cc827c7589fc17d68ba1824b4f66d5d69f289320" },
    ] },
    Pin { rel: "bin64/launchdarkly_stackless_client_sdk.pyd", size: 11090096, stock: "638326cfa4b3939fc4bbe39355325070926c1a2583dbdf4155162d94b3b6b1ea", patched: "7e34b8475f9283049ce26416baeb426ca468f5e3ca300a6a6c2de383ef06de7e", sites: &[
        Site { offset: 8300079, bytes: &[108, 110, 100, 97, 114, 107, 108, 121, 46, 105, 110, 118, 97, 108, 105, 100], window: 16, stock: "5a794030296da025e8bfb74dcf9aea046c131eb1f98d24f68a6b820c7bc7d1c5", patched: "dba68cf10f8d4f68bf34094afed11acc4c47aee5dba2da683ddf42e95eb1f6e9" },
        Site { offset: 8300117, bytes: &[108, 110, 100, 97, 114, 107, 108, 121, 46, 105, 110, 118, 97, 108, 105, 100], window: 16, stock: "9a5c351b936d4c1521bbd1a6ec4e3c18972da83b2474d533b64e2c9c2f462a45", patched: "6606727b9558dc0440a914e3ba977220319ec60c06e5ecea4d0b0675a5b58a0e" },
        Site { offset: 8300154, bytes: &[108, 110, 100, 97, 114, 107, 108, 121, 46, 105, 110, 118, 97, 108, 105, 100], window: 16, stock: "882b43f8cfe5811bb78ba60ee5103aa9508fcaf6fe1c061277f10304b90b28e1", patched: "31f996d7466f82e7ef891dd59ba4f61f7e0799bdfb1b1f0805ad021e2d8a74f4" },
        Site { offset: 8300191, bytes: &[108, 110, 100, 97, 114, 107, 108, 121, 46, 105, 110, 118, 97, 108, 105, 100], window: 16, stock: "8b3274df36e7cc374a3d18415d41681410d859a1630d93f51897b32c53db0d2d", patched: "c2cda118ecc6efc1f2f64c4d3afec99e4dcfd9ab731c39e061d65a06abd3a855" },
        Site { offset: 8300223, bytes: &[108, 110, 100, 97, 114, 107, 108, 121, 46, 105, 110, 118, 97, 108, 105, 100], window: 16, stock: "9f0f63f051f9f5ebf4833a76706856940617550f1cc1620bf7cc368da5abf20d", patched: "cfb70f6ec278d532e48c9b61b28b0343f61224c9defc4716aaca24d402bbb132" },
        Site { offset: 8300252, bytes: &[108, 110, 100, 97, 114, 107, 108, 121, 46, 105, 110, 118, 97, 108, 105, 100], window: 16, stock: "8224d2ede31ddd7e83766547164e0cd996a41bfbd660dfede434b3e2f3c15993", patched: "760091e9f587bdeeeccc76053d6fd207005c2f7a790d7789245e26419f7fa0d1" },
    ] },
    Pin { rel: "bin64/_trinity_dx12.dll", size: 29400240, stock: "7122458d26214e770919e2ca59fefa3628df82b11c13b45217cca2cf6dd7704f", patched: "1ac433a2e97d72954415d551f7257369cdcef3d7a7a38a3125d189cc29a86a42", sites: &[
        Site { offset: 16658334, bytes: &[1], window: 16, stock: "fc5acc748a09b0bb051f98cea65d4fb71dd9c412f9619051fa2737ee4741df7f", patched: "3ccd6519239fab462a3a04d1fa604197705dfe4fea338022786259f3fa1f7540" },
    ] },
];

fn apply(pin: &Pin, data: &mut [u8]) -> Result<bool,String> {
    if data.len()!=pin.size { return Err("Pinned file size mismatch".into()); }
    let original=sha(data);
    if original==pin.patched { return Ok(false); }
    if original!=pin.stock { return Err("Pinned stock hash mismatch".into()); }
    for site in pin.sites {
        let begin=site.offset.checked_sub(site.window).ok_or("Invalid patch window")?;
        let end=site.offset.checked_add(site.bytes.len()).and_then(|v|v.checked_add(site.window)).ok_or("Invalid patch window")?;
        if sha(data.get(begin..end).ok_or("Invalid patch window")?)!=site.stock {
            return Err("Stock patch window mismatch".into());
        }
    }
    for site in pin.sites {
        data.get_mut(site.offset..site.offset+site.bytes.len()).ok_or("Invalid patch site")?.copy_from_slice(site.bytes);
    }
    // Adjacent patch windows may overlap. The exact final whole-file hash
    // is authoritative; check each replacement itself rather than comparing
    // a per-site window which may describe only its individual edit.
    for site in pin.sites {
        if data.get(site.offset..site.offset+site.bytes.len())!=Some(site.bytes) {
            return Err("Prepared replacement mismatch".into());
        }
        let begin=site.offset-site.window;
        let end=site.offset+site.bytes.len()+site.window;
        if !pin.sites.iter().any(|other| other.offset!=site.offset && other.offset<end && other.offset+other.bytes.len()>begin)
            && sha(&data[begin..end])!=site.patched { return Err("Prepared isolated window mismatch".into()); }
    }
    if sha(data)!=pin.patched {return Err("Prepared file hash mismatch".into());}
    Ok(true)
}

fn generate(root:&Path,client:&Path,pin:&Pin)->Result<(Vec<u8>,bool),String>{
    verify_manifest(root,client)?;
    let path=rel_path(client,pin.rel)?;
    let mut data=Vec::new();
    std::fs::File::open(path).map_err(|e|e.to_string())?.take(pin.size as u64+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
    let changed=apply(pin,&mut data)?;
    Ok((data,changed))
}

const INI_STOCK: &str = "37d10cbd7bfbb5d69b1f234afd72661bffe0a06b490083d6e712594d13ea2899";
const INI_PATCHED: &str = "474f46c83c735c316294d450571a9d3e8264c6c8b2c9419034dbbdcdf223a5d9";
const ARCHIVE_STOCK: &str = "bb7e901a198af51c8a5578e8689cc9bb8eab1497e97f80db165606aa9ba5c236";
const ARCHIVE_PATCHED: &str = "198d353c15365848f6964deb3609f368cec47bf957528c0a5490bdca98b1a4b8";
const ARCHIVE_SIZE: usize = 32383830;
struct StringSite { offset:usize, old:usize, replacement:&'static [u8] }
struct ArchiveMember { name:&'static str, slot:usize, stock:&'static str, patched:&'static str, sites:&'static [StringSite] }
const ARCHIVE_MEMBERS:&[ArchiveMember]=&[
    ArchiveMember { name: "autoexec_client_core.pyj", slot: 4263, stock: "e04f9d0671f013ef721e9719d302d57d0aa4007e7bdd867af9051f0e10def680", patched: "d9daabcbc95e43cb33604d7aaa3eaff4ec2532487d0d324b8c54a1272db1c988", sites: &[
        StringSite { offset: 5970, old: 38, replacement: b"http://127.0.0.1:9/" },
        StringSite { offset: 556, old: 58, replacement: b"http://0@127.0.0.1:9/0" },
    ] },
    ArchiveMember { name: "carbon/common/lib/autoexec_client_core.pyj", slot: 4263, stock: "e04f9d0671f013ef721e9719d302d57d0aa4007e7bdd867af9051f0e10def680", patched: "d9daabcbc95e43cb33604d7aaa3eaff4ec2532487d0d324b8c54a1272db1c988", sites: &[
        StringSite { offset: 5970, old: 38, replacement: b"http://127.0.0.1:9/" },
        StringSite { offset: 556, old: 58, replacement: b"http://0@127.0.0.1:9/0" },
    ] },
    ArchiveMember { name: "remotefilecache/__init__.pyj", slot: 2678, stock: "92674a2607fa88c1b62c8cc0cca825a2527478fa699938e15b2938fe117cf3f7", patched: "028ccda6aa49c127574873b3c95c4e7112129c4082e3868426f42606f5d0e093", sites: &[
        StringSite { offset: 2851, old: 38, replacement: b"http://127.0.0.1:9/" },
        StringSite { offset: 2663, old: 33, replacement: b"http://127.0.0.1:9/" },
    ] },
    ArchiveMember { name: "monolithipify/__init__.pyj", slot: 578, stock: "a4e002b1cc14e9f8c25112fd54f6c179b53edf62166b10790a61aebede5446ee", patched: "78822afe9d3671411343b33624aa81fbb44fc5997293700352b8ee9dcedc08b6", sites: &[
        StringSite { offset: 128, old: 21, replacement: b"http://0.0.0.0:9/" },
    ] },
    ArchiveMember { name: "charactercreator/client/characterCreationMetrics.pyj", slot: 3056, stock: "47c3ae4d7cf7ef2e104db5ae59fb35a89846e6c78c6857c6877d54c19d418c3d", patched: "e603d95f5f4e430ac3b41715d98675ae79aeaf065c4a5ac7ba768fa80810c3eb", sites: &[
        StringSite { offset: 7819, old: 40, replacement: b"http://127.0.0.1:9/" },
    ] },
    ArchiveMember { name: "eve/client/script/ui/services/bugReporting.pyj", slot: 21882, stock: "f88558eb61fd21d956cf04a620f823e4af2f28987dfe94a0059fb75aa6758946", patched: "44d539980f597c035c5bc6382943a07c4ff5f8d6ce877d685c7b4dc0ec818dae", sites: &[
        StringSite { offset: 2080, old: 36, replacement: b"http://127.0.0.1:9/v1" },
    ] },
    ArchiveMember { name: "victoriametrics/metrics_reporter.pyj", slot: 1844, stock: "1c5f7c70d488c6f274ae707192df41790439cd2842db917d62bd847f25a384a1", patched: "a380e9229749a231b473aeccaa01561b77df5d34e4e3d67efe3f54d24afd6149", sites: &[
        StringSite { offset: 281, old: 52, replacement: b"http://127.0.0.1:9/?" },
    ] },
    ArchiveMember { name: "publicGateway/grpc/connectionConfig.pyj", slot: 993, stock: "6d47517388dec2e72a5833a6a3173f2478cf271293a6d049cd2d24ba72d8ae77", patched: "b6a18b7346638358c5d2313844df5b1d2962a5baf1f3b368a4a65f9786e2efa2", sites: &[
        StringSite { offset: 1374, old: 11, replacement: b"gateway.invalid" },
        StringSite { offset: 975, old: 11, replacement: b"gateway.invalid" },
    ] },
];

fn trim(mut b:&[u8])->&[u8]{
    while b.first().is_some_and(u8::is_ascii_whitespace){b=&b[1..];}
    while b.last().is_some_and(u8::is_ascii_whitespace){b=&b[..b.len()-1];}
    b
}
fn ini_transform(data:&[u8])->Result<Vec<u8>,String>{
    let mut out=Vec::with_capacity(data.len());
    let mut main=false;
    let mut hits=0;
    for line in data.split_inclusive(|&b|b==b'\n'){
        let lf=line.ends_with(b"\n");
        let body=if lf {line.strip_suffix(b"\n").unwrap().strip_suffix(b"\r").unwrap_or(&line[..line.len()-1])}else{line};
        let clean=trim(body);
        if clean.starts_with(b"[") && clean.ends_with(b"]"){
            main=trim(&clean[1..clean.len()-1]).eq_ignore_ascii_case(b"main");
            out.extend_from_slice(body);
        }else if main && body.splitn(2,|&b|b==b'=').next().is_some_and(|k|trim(k).eq_ignore_ascii_case(b"cryptoPack")) && body.contains(&b'='){
            hits+=1;out.extend_from_slice(b"cryptoPack = Placebo");
        }else{out.extend_from_slice(body);}
        if lf{out.push(b'\n');}
    }
    if hits!=1{return Err("INI main.cryptoPack must occur once".into());}
    Ok(out)
}
fn patch_raw(raw:&mut Vec<u8>,sites:&[StringSite])->Result<(),String>{
    let mut prior=raw.len();
    for s in sites{
        let head=s.offset.checked_add(5).ok_or("Marshal header overflow")?;
        let end=head.checked_add(s.old).ok_or("Marshal string overflow")?;
        if end>prior || end>raw.len() || !matches!(raw.get(s.offset),Some(b's'|b't')) ||
            u32::from_le_bytes(raw[s.offset+1..head].try_into().unwrap()) as usize!=s.old{
            return Err("Pinned marshal string mismatch".into());
        }
        raw.splice(head..end,s.replacement.iter().copied());
        raw[s.offset+1..head].copy_from_slice(&(s.replacement.len() as u32).to_le_bytes());
        prior=s.offset;
    }
    Ok(())
}
fn archive_transform(data:&mut [u8])->Result<(),String>{
    use super::client_verify::{le16,le32,span,crc32};
    // Exact stock hash checked before interpreting the directory.
    let end=data.windows(4).rposition(|w|w==b"PK\x05\x06").ok_or("Missing archive end")?;
    let count=le16(data,end+10)?;
    let mut cd=le32(data,end+16)?;
    let cd_end=cd.checked_add(le32(data,end+12)?).ok_or("Directory overflow")?;
    if cd_end>end || end+22!=data.len(){return Err("Invalid archive end".into());}
    let mut records=std::collections::BTreeMap::new();
    for _ in 0..count{
        if span(data,cd,4)?!=b"PK\x01\x02"{return Err("Invalid central header".into());}
        let nl=le16(data,cd+28)?;
        let name=span(data,cd+46,nl)?;
        for m in ARCHIVE_MEMBERS {
            if name==m.name.as_bytes() && records.insert(m.name,cd).is_some(){return Err("Duplicate archive member".into());}
        }
        cd=cd.checked_add(46+nl+le16(data,cd+30)?+le16(data,cd+32)?).ok_or("Directory offset overflow")?;
        if cd>cd_end{return Err("Truncated central record".into());}
    }
    if cd!=cd_end{return Err("Directory length mismatch".into());}
    for m in ARCHIVE_MEMBERS{
        let cd=*records.get(m.name).ok_or("Pinned member missing")?;
        let lo=le32(data,cd+42)?;
        if span(data,lo,4)?!=b"PK\x03\x04" || le16(data,lo+6)?!=0 || le16(data,lo+8)?!=0 || le16(data,cd+8)?!=0 || le16(data,cd+10)?!=0{return Err("Unsupported archive header".into());}
        let nl=le16(data,lo+26)?;
        if span(data,lo+30,nl)?!=m.name.as_bytes(){return Err("Local member mismatch".into());}
        let body=lo.checked_add(30+nl+le16(data,lo+28)?).ok_or("Member offset overflow")?;
        let cs=le32(data,cd+20)?;
        if cs!=m.slot || le32(data,cd+24)?!=cs || le32(data,lo+18)?!=cs || le32(data,lo+22)?!=cs{return Err("Pinned member slot mismatch".into());}
        let compressed=span(data,body,cs)?;
        let crc=crc32(compressed) as usize;
        if le32(data,cd+16)?!=crc || le32(data,lo+14)?!=crc{return Err("Member CRC mismatch".into());}
        let mut raw=eve_inflate::inflate_zlib_capped(compressed,16*1024*1024).map_err(|_|"Invalid stock compressed member")?;
        if sha(&raw)!=m.stock{return Err("Stock member hash mismatch".into());}
        patch_raw(&mut raw,m.sites)?;
        if sha(&raw)!=m.patched{return Err("Patched member hash mismatch".into());}
        let packed=eve_inflate::deflate_zlib(&raw);
        if packed.len()>m.slot{return Err(format!("Native compressor cannot fit pinned member {}; no files written",m.name));}
        if eve_inflate::inflate_zlib_capped(&packed,16*1024*1024).map_err(|_|"Native compression roundtrip failed")?!=raw{return Err("Native compression roundtrip mismatch".into());}
        data[body..body+cs].fill(0);
        data[body..body+packed.len()].copy_from_slice(&packed);
        let crc=crc32(&packed).to_le_bytes();
        let size=(packed.len() as u32).to_le_bytes();
        for base in [lo+14,cd+16]{
            data[base..base+4].copy_from_slice(&crc);
            data[base+4..base+8].copy_from_slice(&size);
            data[base+8..base+12].copy_from_slice(&size);
        }
    }
    Ok(())
}
fn read_bounded(root:&Path,client:&Path,rel:&str,max:usize)->Result<Vec<u8>,String>{
    verify_manifest(root,client)?;
    let mut data=Vec::new();
    std::fs::File::open(rel_path(client,rel)?).map_err(|e|e.to_string())?.take(max as u64+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
    if data.len()>max{return Err("Pinned input exceeds bound".into());}
    Ok(data)
}
fn generate_extra(root:&Path,client:&Path,rel:&str)->Result<(Vec<u8>,bool),String>{
    match rel{
        "start.ini"=>{
            let data=read_bounded(root,client,rel,65536)?;
            let hash=sha(&data);
            if hash==INI_PATCHED{return Ok((data,false));}
            if hash!=INI_STOCK{return Err("Stock INI hash mismatch".into());}
            let data=ini_transform(&data)?;
            if sha(&data)!=INI_PATCHED{return Err("Prepared INI hash mismatch".into());}
            Ok((data,true))
        }
        "code.ccp"=>{
            let mut data=read_bounded(root,client,rel,ARCHIVE_SIZE)?;
            if data.len()!=ARCHIVE_SIZE{return Err("Pinned archive size mismatch".into());}
            if sha(&data)!=ARCHIVE_STOCK{
                if super::client_verify::canonical_bytes(&data)?==ARCHIVE_PATCHED{return Ok((data,false));}
                return Err("Stock archive hash mismatch".into());
            }
            archive_transform(&mut data)?;
            if super::client_verify::canonical_bytes(&data)?!=ARCHIVE_PATCHED{return Err("Prepared canonical archive hash mismatch".into());}
            Ok((data,true))
        }
        _=>Err("Unsupported pinned file".into()),
    }
}

// Exercise actual stock bytes even on an already prepared installation.
// Read the verified original backups only; no temporary or live client writes.
pub(super) fn stock_plan(root:&Path,client:&Path)->Result<(),String>{
    verify_manifest(root,client)?;
    for pin in PINS{
        let mut data=read_bounded(root,client,&format!("{}.eveoffline-orig",pin.rel),pin.size)?;
        if data.len()!=pin.size||sha(&data)!=pin.stock{return Err(format!("Original backup is not pinned stock: {}",pin.rel));}
        if !apply(pin,&mut data)?{return Err("Stock test did not transform bytes".into());}
        println!("{}: stock backup regenerated and exact patched hash verified",pin.rel);
    }
    let data=read_bounded(root,client,"start.ini.eveoffline-orig",65536)?;
    if sha(&data)!=INI_STOCK||sha(&ini_transform(&data)?)!=INI_PATCHED{return Err("Original INI generation mismatch".into());}
    println!("start.ini: stock backup regenerated and exact patched hash verified");
    let mut archive=read_bounded(root,client,"code.ccp.eveoffline-orig",ARCHIVE_SIZE)?;
    if archive.len()!=ARCHIVE_SIZE||sha(&archive)!=ARCHIVE_STOCK{return Err("Original archive is not pinned stock".into());}
    archive_transform(&mut archive)?;
    if super::client_verify::canonical_bytes(&archive)?!=ARCHIVE_PATCHED{return Err("Regenerated archive canonical hash mismatch".into());}
    println!("code.ccp: stock backup regenerated; slot fit and canonical hash verified");
    println!("PASS: six stock backups transformed in memory; no files written. Publication and interrupted-operation testing are separate.");
    Ok(())
}
pub(super) fn plan(root:&Path,client:&Path)->Result<(),String>{
    // At most one pinned file buffer alive at a time.
    for pin in PINS {
        let (_,changed)=generate(root,client,pin)?;
        println!("{}: {}",pin.rel,if changed {"native output matches pinned patched hash"} else {"already prepared"});
    }
    for rel in ["start.ini","code.ccp"]{
        let (_,changed)=generate_extra(root,client,rel)?;
        println!("{rel}: {}",if changed {"native generation verified"}else{"already prepared"});
    }
    println!("Native file generation verified in memory; no files written. Preferences and registry are not included.");
    Ok(())
}
pub(super) fn generated(root:&Path,client:&Path,rel:&str)->Result<(Vec<u8>,bool),String>{
    if let Some(pin)=PINS.iter().find(|p|p.rel==rel){generate(root,client,pin)}else{generate_extra(root,client,rel)}
}
pub(super) fn output(root:&Path,client:&Path,rel:&str)->Result<(),String>{
    let (data,_)=generated(root,client,rel)?;
    std::io::stdout().lock().write_all(&data).map_err(|e|e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ini_and_marshal_transform() {
        assert_eq!(ini_transform(b"[main]\r\ncryptoPack=Other\r\n[other]\r\ncryptoPack=Keep\n").unwrap(),b"[main]\ncryptoPack = Placebo\n[other]\ncryptoPack=Keep\n");
        assert!(ini_transform(b"[main]\ncryptoPack=a\ncryptoPack=b\n").is_err());
        let mut raw=b"s\x03\0\0\0abc".to_vec();
        patch_raw(&mut raw,&[StringSite{offset:0,old:3,replacement:b"xy"}]).unwrap();
        assert_eq!(raw,b"s\x02\0\0\0xy");
        assert!(patch_raw(&mut raw,&[StringSite{offset:0,old:3,replacement:b"x"}]).is_err());
    }
    #[test]
    fn exact_hash_and_window_gate() {
        let mut data=*b"abcdef";
        let stock=sha(&data);
        let patched=sha(b"abXYef");
        let window_stock=sha(b"bcde");
        let window_patched=sha(b"bXYe");
        // Static strings are intentional fixture-only leaks, bounded to four small hashes.
        let site=Site{offset:2,bytes:b"XY",window:1,stock:Box::leak(window_stock.into_boxed_str()),patched:Box::leak(window_patched.into_boxed_str())};
        let pin=Pin{rel:"fixture",size:6,stock:Box::leak(stock.into_boxed_str()),patched:Box::leak(patched.into_boxed_str()),sites:Box::leak(Box::new([site]))};
        assert!(apply(&pin,&mut data).unwrap());
        assert_eq!(&data,b"abXYef");
        assert!(!apply(&pin,&mut data).unwrap());
        let mut wrong = *b"abcdeg";
        assert!(apply(&pin,&mut wrong).is_err());
        assert_eq!(&wrong,b"abcdeg");
    }
}
