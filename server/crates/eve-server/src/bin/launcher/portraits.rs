//! Bounded, read-only portrait index for the Windows launcher.
//! The existing HTTP listener still owns Windows exclusive binding and checks
//! full file signatures on each request. No persistent cache or image copying.
use super::{unlinked, under};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MAX_IMAGE: u64 = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 200_000;
const MAX_OUTPUT: usize = 32 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
const MAX_LINE: u64 = 4 * 1024 * 1024;
const SIZES: [u16; 7] = [16, 32, 64, 128, 256, 512, 1024];
pub(super) type Key = (u64, Option<u16>, &'static str);

#[derive(Default)]
pub(super) struct Index {
    pub(super) images: BTreeMap<Key, PathBuf>,
    duplicates: BTreeSet<Key>,
    stats: BTreeMap<&'static str, usize>,
}

impl Index {
    fn count(&mut self, name: &'static str) {
        *self.stats.entry(name).or_default() += 1;
    }
}

fn number(value: &str, max: usize, leading_zero: bool) -> Option<u64> {
    if value.is_empty() || value.len() > max || !value.bytes().all(|b| b.is_ascii_digit())
        || (!leading_zero && value.starts_with('0')) {
        return None;
    }
    value.parse().ok()
}

pub(super) fn parse_name(path: &Path) -> Option<Key> {
    let name = path.file_name()?.to_str()?;
    let (stem, ext) = name.rsplit_once('.')?;
    let fmt = match ext.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "jpg",
        "png" => "png",
        _ => return None,
    };
    let parent = path.parent()?.file_name().and_then(|p| p.to_str())
        .and_then(|p| number(p, 19, true));
    if let Some((id, size)) = stem.split_once('_') {
        return Some((number(id, 19, false)?, Some(number(size, 4, true)? as u16), fmt));
    }
    if let Some(id) = number(stem, 19, false) {
        if let Some(parent) = parent {
            if SIZES.iter().any(|s| u64::from(*s) == id) {
                return Some((parent, Some(id as u16), fmt));
            }
        }
        return Some((id, None, fmt));
    }
    Some((parent?, Some(number(stem, 4, true)? as u16), fmt))
}

pub(super) fn regular(path: &Path) -> Result<(), String> {
    unlinked(path)?;
    if !path.is_file() { return Err("Nonregular file refused".into()); }
    Ok(())
}

// Read only the signature and trailer, not the entire image. The existing
// HTTP service verifies the complete bounded file again before serving it.
fn valid_image(path: &Path, fmt: &str) -> Result<bool, String> {
    regular(path)?;
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let (head, tail): (&[u8], &[u8]) = if fmt == "jpg" {
        (b"\xff\xd8\xff", b"\xff\xd9")
    } else {
        (b"\x89PNG\r\n\x1a\n", b"IEND\xaeB\x60\x82")
    };
    if len > MAX_IMAGE || len < head.len().max(tail.len()) as u64 { return Ok(false); }
    let mut first = [0_u8; 8];
    let mut last = [0_u8; 8];
    file.read_exact(&mut first[..head.len()]).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::End(-(tail.len() as i64))).map_err(|e| e.to_string())?;
    file.read_exact(&mut last[..tail.len()]).map_err(|e| e.to_string())?;
    Ok(&first[..head.len()] == head && &last[..tail.len()] == tail)
}

// Read one bounded text record at a time; a corrupt save cannot make the
// indexer allocate an unbounded line. No interpretation of other world rows.
fn line(reader: &mut impl BufRead, buf: &mut String) -> Result<bool, String> {
    buf.clear();
    let n = reader.take(MAX_LINE + 1).read_line(buf).map_err(|e| e.to_string())?;
    if n as u64 > MAX_LINE { return Err("Portrait roster line exceeds scan limit".into()); }
    Ok(n != 0)
}

pub(super) fn agents(bundle: &Path) -> Result<BTreeSet<u64>, String> {
    let path = under(bundle, "agents/agents.tsv");
    regular(&path)?;
    let mut rd = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    let mut buf = String::new();
    if !line(&mut rd, &mut buf)? { return Err("Empty agent roster".into()); }
    let fields: Vec<_> = buf.trim_start_matches('\u{feff}').trim_start_matches('#')
        .trim_end_matches(['\r', '\n']).split('\t').collect();
    let width = fields.len();
    let col = fields.iter().position(|s| *s == "agent_id").ok_or("Missing agent_id")?;
    let mut ids = BTreeSet::new();
    while line(&mut rd, &mut buf)? {
        let row = buf.trim_end_matches(['\r', '\n']);
        if row.is_empty() || row.starts_with('#') { continue; }
        let cells: Vec<_> = row.split('\t').collect();
        if cells.len() != width { return Err("Malformed agent row".into()); }
        let id = number(cells[col], 19, false).ok_or("Invalid agent ID")?;
        ids.insert(id);
        if ids.len() > MAX_ENTRIES { return Err("Agent roster exceeds limit".into()); }
    }
    if ids.is_empty() { return Err("No installed agent IDs".into()); }
    Ok(ids)
}

pub(super) fn players(world: &Path) -> Result<BTreeSet<u64>, String> {
    match fs::symlink_metadata(world) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(e) => return Err(e.to_string()),
        Ok(_) => regular(world)?,
    }
    let mut rd = BufReader::new(File::open(world).map_err(|e| e.to_string())?);
    let mut buf = String::new();
    if !line(&mut rd, &mut buf)? { return Err("Empty world roster".into()); }
    let mut header = buf.split_whitespace();
    if header.next() != Some("eve-offline-world") || header.next() != Some("2") {
        return Err("Unrecognized world roster format".into());
    }
    let mut ids = BTreeSet::new();
    while line(&mut rd, &mut buf)? {
        if !buf.starts_with("character\t") { continue; }
        let fields: Vec<_> = buf.trim_end_matches(['\r', '\n']).split('\t').collect();
        if fields.len() < 5 { return Err("Malformed character record".into()); }
        if fields[3] == "-" { continue; }
        let id = number(fields[1], 19, false).ok_or("Invalid owned character ID")?;
        number(fields[3], 19, false).ok_or("Invalid character owner")?;
        ids.insert(id);
        if ids.len() > MAX_ENTRIES { return Err("Player roster exceeds limit".into()); }
    }
    Ok(ids)
}

pub(super) fn scan(root: &Path, npc: &BTreeSet<u64>, pilot: &BTreeSet<u64>) -> Result<Index, String> {
    unlinked(root)?;
    if !root.is_dir() { return Err("Portrait root must be a directory".into()); }
    let mut result = Index::default();
    for name in ["images", "agents", "players", "missing_agents", "missing_players",
                 "duplicate", "invalid", "unknown_id", "unsupported_size"] {
        result.stats.insert(name, 0);
    }
    let mut pending = vec![(root.to_path_buf(), 0)];
    let mut seen = 0;
    while let Some((dir, depth)) = pending.pop() {
        if depth > MAX_DEPTH { return Err("Portrait directory depth exceeds limit".into()); }
        unlinked(&dir)?;
        for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            seen += 1;
            if seen > MAX_ENTRIES { return Err("Portrait scan entry limit exceeded".into()); }
            let path = entry.path();
            let ty = entry.file_type().map_err(|e| e.to_string())?;
            if ty.is_dir() {
                if unlinked(&path).is_ok() { pending.push((path, depth + 1)); }
                continue;
            }
            let Some(key @ (id, size, fmt)) = parse_name(&path) else { continue };
            if !npc.contains(&id) && !pilot.contains(&id) {
                result.count("unknown_id");
                continue;
            }
            if size.is_some_and(|s| !SIZES.contains(&s)) {
                result.count("unsupported_size");
                continue;
            }
            if !valid_image(&path, fmt).unwrap_or(false) {
                result.count("invalid");
                continue;
            }
            if result.duplicates.contains(&key) || result.images.contains_key(&key) {
                result.images.remove(&key);
                result.duplicates.insert(key);
                result.count("duplicate");
            } else {
                result.images.insert(key, path);
            }
        }
    }
    let matched: BTreeSet<_> = result.images.keys().map(|k| k.0).collect();
    let players: BTreeSet<_> = pilot.difference(npc).copied().collect();
    result.stats.insert("images", result.images.len());
    result.stats.insert("agents", matched.intersection(npc).count());
    result.stats.insert("players", matched.intersection(&players).count());
    result.stats.insert("missing_agents", npc.difference(&matched).count());
    result.stats.insert("missing_players", players.difference(&matched).count());
    Ok(result)
}

fn field(out: &mut Vec<u8>, text: &str) -> Result<(), String> {
    if text.as_bytes().contains(&0) || out.len().saturating_add(text.len()).saturating_add(1) > MAX_OUTPUT {
        return Err("Portrait index output exceeds limit or contains invalid path".into());
    }
    out.extend_from_slice(text.as_bytes());
    out.push(0);
    Ok(())
}

pub(super) fn summary(root: &Path, bundle: &Path, world: &Path) -> Result<(), String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    let index = scan(&root,&agents(bundle)?,&players(world)?)?;
    for (name,count) in index.stats { println!("{name}: {count}"); }
    println!("Portrait coverage checked; HTTP listener not started.");
    Ok(())
}

pub(super) fn run(root: &Path, bundle: &Path, world: &Path) -> Result<(), String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    let result = scan(&root, &agents(bundle)?, &players(world)?)?;
    let mut out = Vec::new();
    field(&mut out, "portrait-index-1")?;
    for (name, count) in result.stats {
        field(&mut out, "stat")?;
        field(&mut out, name)?;
        field(&mut out, &count.to_string())?;
    }
    for ((id, size, fmt), path) in result.images {
        field(&mut out, "image")?;
        field(&mut out, &id.to_string())?;
        field(&mut out, &size.unwrap_or(0).to_string())?;
        field(&mut out, fmt)?;
        field(&mut out, path.strip_prefix(&root).map_err(|_| "Image escaped root")?
            .to_str().ok_or("Non-Unicode portrait path")?)?;
    }
    std::io::stdout().lock().write_all(&out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filename_rules() {
        assert_eq!(parse_name(Path::new("root/3020089_128.JPEG")), Some((3020089, Some(128), "jpg")));
        assert_eq!(parse_name(Path::new("root/3020089/64.jpg")), Some((3020089, Some(64), "jpg")));
        assert_eq!(parse_name(Path::new("root/3020089/0000.png")), Some((3020089, Some(0), "png")));
        assert_eq!(parse_name(Path::new("root/3020089.png")), Some((3020089, None, "png")));
        assert!(parse_name(Path::new("root/not_an_id.png")).is_none());
    }
}
