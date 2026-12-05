//! Version-one preference files shared with the Python launcher.
//! Only folder names and portrait opt-in are accepted. No credentials.
use super::{under, unlinked};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAX: u64 = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
enum Value { Text(String), Bool(bool), Number(u32) }

struct Parser<'a> { data: &'a str, at: usize }
impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while matches!(self.data.as_bytes().get(self.at), Some(b' ' | b'\t' | b'\r' | b'\n')) { self.at += 1; }
    }
    fn eat(&mut self, ch: u8) -> bool {
        self.ws();
        if self.data.as_bytes().get(self.at) == Some(&ch) { self.at += 1; true } else { false }
    }
    fn hex4(&mut self) -> Option<u16> {
        let raw = self.data.get(self.at..self.at.checked_add(4)?)?;
        if !raw.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
        self.at += 4;
        u16::from_str_radix(raw, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        if !self.eat(b'"') { return None; }
        let mut out = String::new();
        loop {
            let c = self.data.get(self.at..)?.chars().next()?;
            self.at += c.len_utf8();
            match c {
                '"' => return Some(out),
                '\\' => {
                    let escape = *self.data.as_bytes().get(self.at)?;
                    self.at += 1;
                    match escape {
                        b'"' => out.push('"'), b'\\' => out.push('\\'), b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'), b'f' => out.push('\u{c}'), b'n' => out.push('\n'),
                        b'r' => out.push('\r'), b't' => out.push('\t'),
                        b'u' => {
                            let high = self.hex4()?;
                            let code = if (0xd800..=0xdbff).contains(&high) {
                                if self.data.get(self.at..self.at.checked_add(2)?)? != "\\u" { return None; }
                                self.at += 2;
                                let low = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&low) { return None; }
                                0x10000 + ((u32::from(high) - 0xd800) << 10) + u32::from(low) - 0xdc00
                            } else { u32::from(high) };
                            out.push(char::from_u32(code)?);
                        }
                        _ => return None,
                    }
                }
                c if c < '\u{20}' => return None,
                c => out.push(c),
            }
        }
    }
    fn value(&mut self) -> Option<Value> {
        self.ws();
        let rest = self.data.get(self.at..)?;
        if rest.starts_with('"') { return self.string().map(Value::Text); }
        if rest.starts_with("true") { self.at += 4; return Some(Value::Bool(true)); }
        if rest.starts_with("false") { self.at += 5; return Some(Value::Bool(false)); }
        let n = rest.bytes().take_while(u8::is_ascii_digit).count();
        let digits = rest.get(..n)?;
        if n == 0 || (n > 1 && digits.starts_with('0')) { return None; }
        self.at += n;
        digits.parse().ok().map(Value::Number)
    }
}

fn decode(data: &str, portrait: bool) -> Option<(String, bool)> {
    let mut p = Parser { data, at: 0 };
    if !p.eat(b'{') { return None; }
    let mut fields = std::collections::BTreeMap::new();
    loop {
        let key = p.string()?;
        if !p.eat(b':') || fields.contains_key(&key) { return None; }
        fields.insert(key, p.value()?);
        if p.eat(b'}') { break; }
        if !p.eat(b',') { return None; }
    }
    p.ws();
    if p.at != data.len() || fields.remove("schema")? != Value::Number(1) { return None; }
    let Value::Text(folder) = fields.remove(if portrait { "folder" } else { "client_folder" })? else { return None; };
    if !valid_folder(&folder) { return None; }
    let enabled = if portrait {
        let Value::Bool(value) = fields.remove("enabled")? else { return None; };
        value && !folder.trim().is_empty()
    } else { false };
    if !fields.is_empty() { return None; }
    Some((folder, enabled))
}

// Exact schema emitted by the legacy patcher. Reject duplicate/unknown
// fields and anything outside the three manifest preference keys.
pub(super) fn legacy_pref_receipt(data:&str)->Option<std::collections::BTreeMap<String,Option<Vec<u8>>>> {
    let mut p=Parser{data,at:0};
    if !p.eat(b'{'){return None;}
    let mut schema=false;let mut created=None;let mut prior=None;
    loop {
        let key=p.string()?;
        if !p.eat(b':'){return None;}
        match key.as_str(){
            "schema" if !schema=>{if p.value()?!=Value::Number(1){return None;}schema=true;},
            "created" if created.is_none()=>{let Value::Bool(v)=p.value()? else{return None;};created=Some(v);},
            "prior" if prior.is_none()=>{
                if !p.eat(b'{'){return None;}
                let mut map=std::collections::BTreeMap::new();
                loop{
                    let key=p.string()?;
                    if !matches!(key.as_str(),"breakpadUpload"|"sentry_io_dsn"|"chatserver_disable_tls")||map.contains_key(&key)||!p.eat(b':'){return None;}
                    p.ws();
                    let value=if p.data.get(p.at..)?.starts_with("null"){p.at+=4;None}else{
                        let s=p.string()?;
                        let bytes=s.chars().map(|c|u8::try_from(c as u32).ok()).collect::<Option<Vec<_>>>()?;
                        if bytes.len()>65536||bytes.iter().any(|&b|matches!(b,0|10|13)){return None;}
                        Some(bytes)
                    };
                    map.insert(key,value);
                    if p.eat(b'}'){break;}
                    if !p.eat(b','){return None;}
                }
                if map.len()!=3{return None;}
                prior=Some(map);
            }
            _=>return None
        }
        if p.eat(b'}'){break;}
        if !p.eat(b','){return None;}
    }
    p.ws();
    if !schema||created.is_none()||p.at!=data.len(){return None;}
    let prior=prior?;
    if created==Some(true)&&prior.values().any(Option::is_some){return None;}
    Some(prior)
}

fn valid_folder(s: &str) -> bool {
    s.chars().count() <= 4096 && !s.contains('\0')
}

fn quoted(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < '\u{20}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn document(folder: &str, portrait: bool, enabled: bool) -> Result<String, String> {
    if !valid_folder(folder) || (enabled && (!portrait || folder.trim().is_empty())) {
        return Err("Invalid folder preference".into());
    }
    Ok(if portrait {
        format!("{{\"schema\": 1, \"folder\": {}, \"enabled\": {enabled}}}\n", quoted(folder))
    } else { format!("{{\"schema\": 1, \"client_folder\": {}}}\n", quoted(folder)) })
}

fn location(root: &Path, portrait: bool) -> PathBuf {
    under(root, if portrait { "var/windows/portrait-settings.json" } else { "var/windows/launcher-settings.json" })
}

fn read(path: &Path, portrait: bool) -> Result<(String, bool), String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((String::new(), false)),
        Err(e) => return Err(e.to_string()),
        Ok(_) => unlinked(path)?,
    }
    if !path.is_file() { return Err("Preference file is not regular".into()); }
    let mut data = String::new();
    File::open(path).map_err(|e| e.to_string())?.take(MAX + 1).read_to_string(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX { return Err("Preference file exceeds limit".into()); }
    decode(&data, portrait).ok_or("Invalid or unsupported preference document".into())
}

fn write(root: &Path, portrait: bool, folder: &str, enabled: bool) -> Result<(), String> {
    let data = document(folder, portrait, enabled)?;
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    unlinked(&root)?;
    // Create each missing directory only under the already checked parent.
    let mut parent = root.clone();
    for component in ["var", "windows"] {
        parent.push(component);
        match fs::create_dir(&parent) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
        unlinked(&parent)?;
        if !parent.is_dir() { return Err("Preference directory is not a directory".into()); }
    }
    let path = location(&root, portrait);
    match fs::symlink_metadata(&path) {
        Ok(_) => { unlinked(&path)?; if !path.is_file() { return Err("Preference destination is not regular".into()); } }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    // Avoid writes if nothing changed, retaining compatibility with the legacy document.
    if read(&path, portrait).ok().as_ref() == Some(&(folder.to_owned(), enabled)) && path.is_file() {
        return Ok(());
    }
    let basename = path.file_name().and_then(|n| n.to_str()).ok_or("Missing preference filename")?;
    for i in 0..32 {
        let temp = parent.join(format!("{basename}.{}.{}.tmp", std::process::id(), i));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        };
        let result = file.write_all(data.as_bytes()).and_then(|_| file.sync_all());
        drop(file);
        let result = result.and_then(|_| fs::rename(&temp, &path));
        if result.is_err() { let _ = fs::remove_file(&temp); }
        return result.map_err(|e| e.to_string());
    }
    Err("No fresh preference temporary file available".into())
}

pub(super) fn run(args: &[std::ffi::OsString]) -> Option<Result<(), String>> {
    let result = || -> Result<(), String> {
        let kind = |value: &std::ffi::OsStr| match value.to_str() {
            Some("client") => Ok(false), Some("portrait") => Ok(true),
            _ => Err("Unknown preference category".to_owned()),
        };
        match args {
            [cmd, root, category] if cmd == "prefs-read" => {
                let portrait = kind(category)?;
                let (folder, enabled) = read(&location(Path::new(root), portrait), portrait)?;
                let output = document(&folder, portrait, enabled)?;
                std::io::stdout().lock().write_all(output.as_bytes()).map_err(|e| e.to_string())
            }
            [cmd, root, category, folder, enabled] if cmd == "prefs-write" => {
                write(Path::new(root), kind(category)?, folder.to_str().ok_or("Invalid Unicode preference")?, super::flag(enabled)?)
            }
            _ => Err("Invalid preference command".into()),
        }
    };
    match args.first().and_then(|v| v.to_str()) {
        Some("prefs-read" | "prefs-write") => Some(result()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_schema_and_unicode() {
        let path = "F:\\Portraits 雪\\😀";
        let data = document(path, true, true).unwrap();
        assert_eq!(decode(&data, true), Some((path.into(), true)));
        assert_eq!(decode(r#"{"schema":1,"folder":"\u96ea\ud83d\ude00","enabled":true}"#, true), Some(("雪😀".into(), true)));
        assert!(decode(r#"{"schema":1,"folder":"x","enabled":true,"password":"secret"}"#, true).is_none());
        assert!(decode(r#"{"schema":1,"schema":1,"client_folder":"x"}"#, false).is_none());
        assert!(document("", true, true).is_err());
    }
}
