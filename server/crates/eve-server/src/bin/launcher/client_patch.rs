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
    for site in pin.sites {
        let begin=site.offset-site.window;
        let end=site.offset+site.bytes.len()+site.window;
        if sha(&data[begin..end])!=site.patched { return Err("Prepared patch window mismatch".into()); }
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
pub(super) fn plan(root:&Path,client:&Path)->Result<(),String>{
    // At most one pinned file buffer alive at a time.
    for pin in PINS {
        let (_,changed)=generate(root,client,pin)?;
        println!("{}: {}",pin.rel,if changed {"native output matches pinned patched hash"} else {"already prepared"});
    }
    println!("Binary patch generation verified in memory; no files written. Archive, INI, preferences and registry are not included.");
    Ok(())
}
pub(super) fn output(root:&Path,client:&Path,rel:&str)->Result<(),String>{
    let pin=PINS.iter().find(|p|p.rel==rel).ok_or("Unsupported pinned binary")?;
    let (data,_)=generate(root,client,pin)?;
    std::io::stdout().lock().write_all(&data).map_err(|e|e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(apply(&pin,&mut *b"abcdeg").is_err());
    }
}
