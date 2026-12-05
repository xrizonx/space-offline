//! Native read-only portrait HTTP engine. Transport-independent so the
//! Windows exclusive socket adapter can be qualified separately.
//! No networking or filesystem writes occur here.
use super::portrait_index::{Index, regular};
use std::io::{Read, Write};
use std::path::Path;

const MAX_REQUEST: usize = 8192;
const MAX_IMAGE: u64 = 8 * 1024 * 1024;
const SIZES: [u16; 7] = [16, 32, 64, 128, 256, 512, 1024];

#[derive(Debug, PartialEq, Eq)]
struct Route { id: u64, size: u16, format: Option<&'static str> }

fn decimal(s: &str, width: usize, no_zero: bool) -> Option<u64> {
    if s.is_empty() || s.len() > width || !s.bytes().all(|b| b.is_ascii_digit())
        || (no_zero && s.starts_with('0')) { return None; }
    s.parse().ok()
}

fn route(target: &str) -> Option<Route> {
    // No percent-encoded path, absolute URL, fragments, traversal, or
    // arbitrary path joins. Only the exact two supported route families.
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (target, None),
    };
    let pieces: Vec<_> = path.split('/').collect();
    let (id, size, format) = match pieces.as_slice() {
        ["", family, filename] if family.eq_ignore_ascii_case("Character") && query.is_none() => {
            let (stem, ext) = filename.rsplit_once('.')?;
            let (id, size) = stem.split_once('_')?;
            let fmt = match ext.to_ascii_lowercase().as_str() {
                "jpg" | "jpeg" => "jpg",
                "png" => "png",
                _ => return None,
            };
            (decimal(id, 19, true)?, decimal(size, 4, false)? as u16, Some(fmt))
        }
        ["", family, id, action] if family.eq_ignore_ascii_case("characters") && action.eq_ignore_ascii_case("portrait") => {
            let size = query?.strip_prefix("size=")?;
            (decimal(id, 19, true)?, decimal(size, 4, false)? as u16, None)
        }
        _ => return None,
    };
    SIZES.contains(&size).then_some(Route { id, size, format })
}

fn image(path: &Path, format: &str) -> Option<Vec<u8>> {
    regular(path).ok()?;
    let mut data = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_IMAGE + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 > MAX_IMAGE { return None; }
    let valid = match format {
        "jpg" => data.starts_with(b"\xff\xd8\xff") && data.ends_with(b"\xff\xd9"),
        "png" => data.starts_with(b"\x89PNG\r\n\x1a\n") && data.ends_with(b"IEND\xaeB\x60\x82"),
        _ => false,
    };
    valid.then_some(data)
}

fn find(index: &Index, route: Route) -> Option<(&'static str, Vec<u8>)> {
    let formats: &[&str] = match route.format {
        Some("jpg") => &["jpg"],
        Some("png") => &["png"],
        _ => &["jpg", "png"],
    };
    for size in [Some(route.size), None] {
        for &format in formats {
            if let Some(path) = index.images.get(&(route.id, size, format)) {
                if let Some(data) = image(path, format) { return Some((format, data)); }
            }
        }
    }
    None
}

fn response(output: &mut impl Write, status: &str, mime: &str, body: &[u8], head: bool) -> std::io::Result<()> {
    write!(output, "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nCache-Control: {}\r\n\r\n",
           body.len(), if status == "200 OK" { "private, max-age=3600" } else { "no-store" })?;
    if !head { output.write_all(body)?; }
    output.flush()
}

pub(super) fn handle(index: &Index, request: &[u8], output: &mut impl Write) -> std::io::Result<()> {
    let error = |output: &mut _, status: &str, head| response(output, status, "text/plain; charset=utf-8", status.as_bytes(), head);
    if request.len() > MAX_REQUEST {
        return error(output, "431 Request Header Fields Too Large", false);
    }
    let Ok(text) = std::str::from_utf8(request) else { return error(output, "400 Bad Request", false); };
    let Some((headers, body)) = text.split_once("\r\n\r\n") else { return error(output, "400 Bad Request", false); };
    let mut lines = headers.split("\r\n");
    let first = lines.next().unwrap_or("");
    let parts: Vec<_> = first.split(' ').collect();
    let [method, target, version] = parts.as_slice() else { return error(output, "400 Bad Request", false); };
    let head = *method == "HEAD";
    if !matches!(*version, "HTTP/1.0" | "HTTP/1.1") || !body.is_empty() {
        return error(output, "400 Bad Request", head);
    }
    if !matches!(*method, "GET" | "HEAD") {
        return error(output, "405 Method Not Allowed", false);
    }
    for line in lines {
        let Some((key, value)) = line.split_once(':') else { return error(output, "400 Bad Request", head); };
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || key.eq_ignore_ascii_case("Transfer-Encoding")
            || (key.eq_ignore_ascii_case("Content-Length") && value.trim() != "0")
            || value.bytes().any(|b| b < 32 && b != b'\t' || b == 127) {
            return error(output, "400 Bad Request", head);
        }
    }
    if let Some((format, data)) = route(target).and_then(|r| find(index, r)) {
        let mime = if format == "jpg" { "image/jpeg" } else { "image/png" };
        return response(output, "200 OK", mime, &data, head);
    }
    error(output, "404 Not Found", head)
}

// One private framed index per session; subsequent requests cannot add paths.
const MAX_INDEX: usize = 32 * 1024 * 1024;
const MAX_REPLY: usize = MAX_IMAGE as usize + 1024;

fn frame_with_start(input: &mut impl Read, max: usize, initial: bool) -> Result<Option<Vec<u8>>, String> {
    let mut prefix = [0_u8; 4];
    if input.read(&mut prefix[..1]).map_err(|e| e.to_string())? == 0 {
        return Ok(None);
    }
    input.read_exact(&mut prefix[1..]).map_err(|_| "Incomplete portrait frame length")?;
    // Windows .NET Framework's redirected StandardInput StreamWriter may
    // emit an encoding preamble before BaseStream is used. Only the first
    // explicitly negotiated roster handshake may consume a single UTF-8 BOM.
    if initial && prefix[..3] == [0xef, 0xbb, 0xbf] {
        prefix[0] = prefix[3];
        input.read_exact(&mut prefix[1..]).map_err(|_| "Incomplete initial portrait frame length")?;
    }
    let n = u32::from_le_bytes(prefix) as usize;
    if n == 0 || n > max { return Err(format!("Portrait frame length {n} exceeds limit {max}")); }
    let mut data = vec![0_u8; n];
    input.read_exact(&mut data).map_err(|_| "Incomplete portrait frame")?;
    Ok(Some(data))
}
fn frame(input: &mut impl Read, max: usize) -> Result<Option<Vec<u8>>, String> {
    frame_with_start(input,max,false)
}

fn reply(output: &mut impl Write, data: &[u8]) -> Result<(), String> {
    if data.is_empty() || data.len() > MAX_REPLY { return Err("Invalid portrait reply length".into()); }
    output.write_all(&(data.len() as u32).to_le_bytes())
        .and_then(|_| output.write_all(data))
        .and_then(|_| output.flush()).map_err(|e| e.to_string())
}

fn supplied_index(root: &Path, data: &[u8]) -> Result<Index, String> {
    use std::path::Component;
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    super::unlinked(&root)?;
    if !root.is_dir() { return Err("Portrait root is not a directory".into()); }
    let text = std::str::from_utf8(data).map_err(|_| "Invalid portrait index encoding")?;
    let text = text.strip_suffix('\0').ok_or("Incomplete portrait index")?;
    let mut fields = text.split('\0');
    if fields.next() != Some("portrait-worker-1") { return Err("Unknown portrait worker protocol".into()); }
    let mut index = Index::default();
    while let Some(raw_id) = fields.next() {
        let raw_size = fields.next().ok_or("Incomplete image key")?;
        let fmt = match fields.next() {
            Some("jpg") => "jpg", Some("png") => "png",
            _ => return Err("Invalid image format".into()),
        };
        let rel = fields.next().ok_or("Missing image path")?;
        let id = decimal(raw_id, 19, true).ok_or("Invalid image ID")?;
        let size = decimal(raw_size, 4, false).ok_or("Invalid image size")? as u16;
        if size != 0 && !SIZES.contains(&size) { return Err("Unsupported image size".into()); }
        let size = (size != 0).then_some(size);
        let relative = Path::new(rel);
        if rel.is_empty() || rel.contains(':') ||
            relative.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err("Invalid relative portrait path".into());
        }
        let path = root.join(relative);
        let key = (id, size, fmt);
        if super::portrait_index::parse_name(&path) != Some(key) {
            return Err("Portrait path does not match image key".into());
        }
        if index.images.len() >= 200_000 || index.images.insert(key, path).is_some() {
            return Err("Duplicate or oversized portrait index".into());
        }
    }
    if index.images.is_empty() { return Err("Empty portrait index".into()); }
    Ok(index)
}

pub(super) fn serve_pipe(root: &Path) -> Result<(), String> {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let data = frame(&mut input, MAX_INDEX)?.ok_or("Missing portrait index")?;
    let index = supplied_index(root, &data)?;
    drop(data);
    serve_index(&index,&mut input,&mut output)
}

fn serve_index(index:&Index,input:&mut impl Read,output:&mut impl Write)->Result<(),String>{
    reply(output, b"READY portrait-worker-1")?;
    serve_requests(index,input,output)
}
fn serve_requests(index:&Index,input:&mut impl Read,output:&mut impl Write)->Result<(),String>{
    while let Some(request) = frame(input, MAX_REQUEST)? {
        let mut response = Vec::new();
        handle(index, &request, &mut response).map_err(|e| e.to_string())?;
        reply(output, &response)?;
    }
    Ok(())
}

pub(super) fn serve_roster(root:&Path,bundle:&Path,world:&Path)->Result<(),String>{
    let root=std::path::absolute(root).map_err(|e|e.to_string())?;
    let index=super::portrait_index::scan(&root,&super::portrait_index::agents(bundle)?,&super::portrait_index::players(world)?)?;
    if index.images.is_empty(){return Err("No usable portrait images".into());}
    let mut input=std::io::stdin().lock();
    let mut output=std::io::stdout().lock();
    roster_handshake(&mut input,&mut output)?;
    serve_requests(&index,&mut input,&mut output)
}

fn roster_handshake(input:&mut impl Read,output:&mut impl Write)->Result<(),String>{
    if frame_with_start(input,128,true)?.as_deref()!=Some(b"SO-PORTRAIT-2"){
        return Err("Portrait roster handshake refused".into());
    }
    reply(output,b"READY portrait-worker-2")
}

// One-shot, transport-free command for package smoke tests and a future
// exclusive adapter. Never opens an HTTP port or receives a credential.
pub(super) fn fixture(root: &Path, bundle: &Path, world: &Path) -> Result<(), String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    let index = super::portrait_index::scan(&root, &super::portrait_index::agents(bundle)?, &super::portrait_index::players(world)?)?;
    let mut request = Vec::new();
    std::io::stdin().lock().take(MAX_REQUEST as u64 + 1).read_to_end(&mut request).map_err(|e| e.to_string())?;
    handle(&index, &request, &mut std::io::stdout().lock()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_limits_and_truncation() {
        assert_eq!(frame(&mut &b""[..], 8).unwrap(), None);
        assert!(frame(&mut &b"\x09\x00\x00\x00"[..], 8).is_err());
        assert!(frame(&mut &b"\x03\x00\x00\x00ab"[..], 8).is_err());
        assert_eq!(frame(&mut &b"\x03\x00\x00\x00abc"[..], 8).unwrap(), Some(b"abc".to_vec()));
    }
    #[test]
    fn roster_handshake_checks_binary_framing_before_ready() {
        let hello=b"SO-PORTRAIT-2";
        let mut valid=(hello.len() as u32).to_le_bytes().to_vec();
        valid.extend_from_slice(hello);
        for preamble in [&b""[..],&b"\xef\xbb\xbf"[..]] {
            let mut bytes=preamble.to_vec();
            bytes.extend_from_slice(&valid);
            bytes.extend_from_slice(b"\x03\x00\x00\x00abc");
            let mut input=bytes.as_slice();
            let mut out=Vec::new();
            roster_handshake(&mut input,&mut out).unwrap();
            assert_eq!(frame(&mut out.as_slice(),128).unwrap().as_deref(),Some(&b"READY portrait-worker-2"[..]));
            assert_eq!(frame(&mut input,8).unwrap().as_deref(),Some(&b"abc"[..]));
        }
        let mut twice=b"\xef\xbb\xbf\xef\xbb\xbf".to_vec();twice.extend_from_slice(&valid);
        assert!(roster_handshake(&mut twice.as_slice(),&mut Vec::new()).is_err());
        assert!(frame(&mut &b"\xef\xbb\xbf\x01\x00\x00\x00x"[..],8).is_err());
        assert!(roster_handshake(&mut &b"\x01\x00\x00\x00x"[..],&mut Vec::new()).is_err());
    }
    #[test]
    fn routes_are_numeric_and_bounded() {
        assert_eq!(route("/Character/3020089_128.JPEG"), Some(Route { id: 3020089, size: 128, format: Some("jpg") }));
        assert_eq!(route("/characters/3020089/portrait?size=256"), Some(Route { id: 3020089, size: 256, format: None }));
        for target in ["/Character/../128.jpg", "/Character/3020089_77.jpg",
                       "/characters/3020089/portrait?size=128&size=64",
                       "http://127.0.0.1/Character/3020089_128.jpg",
                       "/Character/3020089_128.jpg?x=1", "/Character/%31_128.jpg"] {
            assert!(route(target).is_none(), "{target}");
        }
    }
    #[test]
    fn rejects_bodies_and_oversized_headers() {
        let index = Index::default();
        for (request, status) in [
            (&b"POST / HTTP/1.1\r\n\r\n"[..], "405"),
            (&b"GET / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"[..], "400"),
            (&b"GET / HTTP/1.1\r\n\r\nbody"[..], "400"),
            (&b"HEAD /unknown HTTP/1.1\r\n\r\n"[..], "404"),
        ] {
            let mut reply = Vec::new();
            handle(&index, request, &mut reply).unwrap();
            assert!(reply.starts_with(format!("HTTP/1.1 {status}").as_bytes()));
            if request.starts_with(b"HEAD") { assert!(reply.ends_with(b"\r\n\r\n")); }
        }
        let mut reply = Vec::new();
        handle(&index, &vec![b'x'; MAX_REQUEST + 1], &mut reply).unwrap();
        assert!(reply.starts_with(b"HTTP/1.1 431"));
    }
}
