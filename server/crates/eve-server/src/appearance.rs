//! Creator appearance persistence and conservative native renderer replies.
//! The 3720952 capture proves these reads currently receive no data. The
//! typed KeyVal/NEWOBJ row contract is corroborated by older build 3662168
//! research; reject unrecognized shapes rather than replay arbitrary objects.
use crate::service::{Caller, Registry, Request};
use eve_marshal::{PyValue, value::ObjectForm};
use crate::pyutil::{bstr, dict_get, keyval};
use std::collections::BTreeSet;

pub const KIND: &str = "appearance";
const MAX_BYTES: usize = 256 * 1024;
const MAX_ROWS: usize = 512;
const MAX_BATCH: usize = 100;
const ROW_PREFIX: &str = "eve.common.script.paperDoll.paperDollDefinitions.";

fn attrs(v: &PyValue) -> Option<&PyValue> {
    match v {
        PyValue::Instance { class, state } if class == b"utillib.KeyVal" && matches!(state.as_ref(), PyValue::Dict(_)) => Some(state),
        _ => None,
    }
}

fn int_at_least(v: &PyValue, min: i64) -> bool {
    matches!(v, PyValue::Int(n) | PyValue::Long(n) if *n >= min)
}

fn numeric(v: &PyValue) -> bool {
    match v {
        PyValue::Int(_) | PyValue::Long(_) => true,
        PyValue::Real(n) => n.is_finite(),
        _ => false,
    }
}

fn optional_number(v: &PyValue) -> bool {
    *v == PyValue::None || numeric(v)
}

fn row<'a>(v: &'a PyValue, kind: &str, width: usize) -> Option<&'a [PyValue]> {
    let PyValue::ObjectEx { form: ObjectForm::New, header, list, dict } = v else { return None };
    if !list.is_empty() || !dict.is_empty() { return None; }
    let PyValue::Tuple(outer) = header.as_ref() else { return None };
    let [PyValue::Tuple(inner)] = outer.as_slice() else { return None };
    let (PyValue::Global(class), fields) = inner.split_first()? else { return None };
    if class.as_slice() != format!("{ROW_PREFIX}{kind}").as_bytes() || fields.len() != width { return None; }
    Some(fields)
}

fn valid_rows(v: Option<&PyValue>, kind: &str, width: usize, check: impl Fn(&[PyValue]) -> bool) -> bool {
    let Some(PyValue::List(rows)) = v else { return false };
    rows.len() <= MAX_ROWS && rows.iter().all(|v| row(v, kind, width).is_some_and(&check))
}

fn valid_doll(v: &PyValue) -> bool {
    let Some(state) = attrs(v) else { return false };
    let PyValue::Dict(fields) = state else { return false };
    fields.len() == 4
        && dict_get(state, b"appearance").and_then(|v| row(v, "AppearanceRow", 1)).is_some_and(|r| numeric(&r[0]))
        && valid_rows(dict_get(state, b"modifiers"), "ModifierRow", 3, |r| int_at_least(&r[0], 1) && int_at_least(&r[1], 1) && (r[2] == PyValue::None || int_at_least(&r[2], 0)))
        && valid_rows(dict_get(state, b"sculpts"), "SculptingRow", 4, |r| int_at_least(&r[0], 1) && r[1..].iter().all(optional_number))
        && valid_rows(dict_get(state, b"colors"), "ColorSelectionRow", 5, |r| int_at_least(&r[0], 1) && int_at_least(&r[1], 0) && int_at_least(&r[2], 0) && numeric(&r[3]) && numeric(&r[4]))
}

fn text_key(v: &PyValue) -> Option<&str> {
    let s = match v {
        PyValue::Bytes(b) => std::str::from_utf8(b).ok()?,
        PyValue::Unicode(s) => s.as_str(),
        _ => return None,
    };
    (!s.is_empty() && s.len() <= 80 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).then_some(s)
}

// Settings are inert scalar/vector/map data, never arbitrary classes or callbacks.
// Charge each occurrence before encoding; no large nested tree can expand unchecked.
fn plain(v: &PyValue, depth: usize, budget: &mut usize) -> bool {
    if depth > 16 || *budget < 32 { return false; }
    *budget -= 32;
    match v {
        PyValue::None | PyValue::Bool(_) | PyValue::Int(_) | PyValue::Long(_) => true,
        PyValue::Real(n) => n.is_finite(),
        PyValue::Bytes(b) => { if b.len() > *budget { false } else { *budget -= b.len(); true } }
        PyValue::Unicode(s) => { if s.len() > *budget { false } else { *budget -= s.len(); true } }
        PyValue::List(v) | PyValue::Tuple(v) => v.iter().all(|x| plain(x, depth + 1, budget)),
        PyValue::Dict(v) => {
            let mut seen = BTreeSet::new();
            v.iter().all(|(value, key)| text_key(key).is_some_and(|s| seen.insert(s))
                && plain(key, depth + 1, budget) && plain(value, depth + 1, budget))
        }
        _ => false,
    }
}

fn vector(v: Option<&PyValue>) -> Option<&[PyValue]> {
    match v {
        Some(PyValue::Tuple(v) | PyValue::List(v)) if v.len() == 3 && v.iter().all(numeric) => Some(v),
        _ => None,
    }
}

fn valid_settings(v: &PyValue) -> bool {
    let Some(state) = attrs(v) else { return false };
    let mut budget = MAX_BYTES;
    plain(state, 0, &mut budget)
        && vector(dict_get(state, b"cameraPosition")).is_some()
        && vector(dict_get(state, b"cameraPoi")).is_some()
        && dict_get(state, b"cameraFieldOfView").is_some_and(numeric)
        && matches!(dict_get(state, b"poseData"), Some(PyValue::Dict(_)))
}

fn encode(v: &PyValue) -> Option<String> {
    use std::fmt::Write;
    let bytes = crate::dumps(v);
    if bytes.len() > MAX_BYTES { return None; }
    let mut hex = String::with_capacity(bytes.len() * 2);
    for b in bytes { write!(&mut hex, "{b:02x}").ok()?; }
    Some(hex)
}

fn decode(s: &str) -> Option<PyValue> {
    if s.is_empty() || s.len() > MAX_BYTES * 2 || s.len() % 2 != 0 { return None; }
    let mut bytes = Vec::with_capacity(s.len() / 2);
    for pair in s.as_bytes().chunks_exact(2) {
        let hi = char::from(pair[0]).to_digit(16)?;
        let lo = char::from(pair[1]).to_digit(16)?;
        bytes.push((hi * 16 + lo) as u8);
    }
    // Only our uncompressed stream. Never interpret arbitrary external substreams.
    if bytes.first() != Some(&0x7e) { return None; }
    crate::loads(&bytes).ok()
}

/// Called only after the server has allocated and owned the new character.
/// Persist exact creator data; normalize only a cloned renderer response.
pub fn save_creation(reg: &mut Registry, id: i64, doll: Option<&PyValue>, portrait: Option<&PyValue>) -> bool {
    if reg.character(id).is_none() { return false; }
    let Some(doll) = doll.filter(|v| valid_doll(v)).and_then(encode) else { return false };
    let portrait = portrait.filter(|v| valid_settings(v)).and_then(encode).unwrap_or_default();
    reg.deltas_mut().put(KIND, vec![id.to_string()], vec!["1".into(), doll, portrait]);
    true
}

fn saved(reg: &Registry, id: i64, slot: usize) -> Option<PyValue> {
    reg.character(id)?;
    let fields = reg.deltas().of(KIND).get(&vec![id.to_string()])?;
    if fields.len() != 3 || fields[0] != "1" { return None; }
    decode(fields.get(slot)?)
}

fn normalize_doll(mut v: PyValue) -> PyValue {
    if let PyValue::Instance { state, .. } = &mut v {
        if let PyValue::Dict(fields) = state.as_mut() {
            for (value, key) in fields {
                let kind = text_key(key);
                let first = match kind { Some("modifiers") => 3, Some("sculpts") => 2, _ => continue };
                let PyValue::List(rows) = value else { continue };
                for row in rows {
                    let PyValue::ObjectEx { header, .. } = row else { continue };
                    let PyValue::Tuple(outer) = header.as_mut() else { continue };
                    let [PyValue::Tuple(inner)] = outer.as_mut_slice() else { continue };
                    for cell in inner.iter_mut().skip(first) {
                        if *cell == PyValue::None {
                            *cell = if first == 3 { PyValue::Int(0) } else { PyValue::Real(0.0) };
                        }
                    }
                }
            }
        }
    }
    v
}

fn add_field(fields: &mut Vec<(PyValue, PyValue)>, name: &str, value: PyValue) {
    if !fields.iter().any(|(_, key)| text_key(key) == Some(name)) {
        fields.push((value, bstr(name)));
    }
}

fn add_vector(fields: &mut Vec<(PyValue, PyValue)>, prefix: &str, value: Option<&PyValue>) {
    if let Some(v) = vector(value) {
        for (axis, cell) in ["X", "Y", "Z"].into_iter().zip(v) {
            add_field(fields, &format!("{prefix}{axis}"), cell.clone());
        }
    }
}

fn normalize_settings(v: PyValue) -> PyValue {
    let Some(state) = attrs(&v) else { return v };
    let PyValue::Dict(raw) = state else { return v };
    let mut fields = raw.clone();
    add_vector(&mut fields, "camera", dict_get(state, b"cameraPosition"));
    add_vector(&mut fields, "cameraPoi", dict_get(state, b"cameraPoi"));
    if let Some(pose @ PyValue::Dict(pairs)) = dict_get(state, b"poseData") {
        add_vector(&mut fields, "headLookTarget", dict_get(pose, b"HeadLookTarget"));
        for (value, key) in pairs {
            if let Some(name) = text_key(key).filter(|s| *s != "HeadLookTarget") {
                if numeric(value) {
                    let name = format!("{}{}", name[..1].to_ascii_lowercase(), &name[1..]);
                    add_field(&mut fields, &name, value.clone());
                }
            }
        }
    }
    PyValue::Instance { class: b"utillib.KeyVal".to_vec(), state: Box::new(PyValue::Dict(fields)) }
}

fn can_read(reg: &Registry, req: &Request<'_>, id: i64, own: bool) -> bool {
    let Some(c) = reg.character(id) else { return false };
    match reg.caller() {
        Caller::Internal => !own || req.actor == Some(id),
        Caller::Session { user_id, .. } => {
            if own || req.actor.is_none() {
                c.owner_user_id == Some(user_id) && (!own || req.actor.is_none() || req.actor == Some(id))
            } else {
                true
            }
        }
    }
}

fn doll(reg: &Registry, id: i64) -> Option<PyValue> {
    saved(reg, id, 1).filter(valid_doll).map(normalize_doll)
}

/// Public portrait reads after selection, own roster before selection, and
/// strict own-pilot GetMyPaperDollData. Unknowns remain native empty values.
pub fn read_request(reg: &Registry, req: &Request<'_>) -> PyValue {
    if req.method == "GetPaperDollDataBatch" {
        let [PyValue::List(ids) | PyValue::Tuple(ids)] = req.args else { return PyValue::Dict(vec![]) };
        if ids.len() > MAX_BATCH || !ids.iter().all(|id| matches!(id, PyValue::Int(n) if *n > 0)) {
            return PyValue::Dict(vec![]);
        }
        let mut seen = BTreeSet::new();
        return PyValue::Dict(ids.iter().filter_map(|id| {
            let PyValue::Int(id) = id else { return None };
            if !seen.insert(*id) || !can_read(reg, req, *id, false) { return None; }
            Some((doll(reg, *id)?, PyValue::Int(*id)))
        }).collect());
    }
    let id = match req.args {
        [PyValue::Int(id)] if *id > 0 && can_read(reg, req, *id, req.method == "GetMyPaperDollData") => Some(*id),
        _ => None,
    };
    if req.method == "GetPaperDollPortraitDataFor" {
        let settings = id.and_then(|id| saved(reg, id, 2)).filter(valid_settings).map(normalize_settings);
        PyValue::Tuple(vec![PyValue::List(settings.into_iter().collect()), PyValue::None])
    } else {
        id.and_then(|id| doll(reg, id)).unwrap_or(PyValue::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SandboxConfig;

    fn named(kind: &str, cells: Vec<PyValue>) -> PyValue {
        let mut inner = vec![PyValue::Global(format!("{ROW_PREFIX}{kind}").into_bytes())];
        inner.extend(cells);
        PyValue::ObjectEx { form: ObjectForm::New, header: Box::new(PyValue::Tuple(vec![PyValue::Tuple(inner)])), list: vec![], dict: vec![] }
    }

    fn example() -> PyValue {
        keyval(vec![
            ("appearance", named("AppearanceRow", vec![PyValue::Real(0.5)])),
            ("modifiers", PyValue::List(vec![named("ModifierRow", vec![PyValue::Int(1), PyValue::Int(2), PyValue::None])])),
            ("sculpts", PyValue::List(vec![named("SculptingRow", vec![PyValue::Int(1), PyValue::None, PyValue::Real(0.2), PyValue::None])])),
            ("colors", PyValue::List(vec![])),
        ])
    }

    fn settings() -> PyValue {
        let v = PyValue::Tuple(vec![PyValue::Real(1.0), PyValue::Real(2.0), PyValue::Real(3.0)]);
        keyval(vec![("cameraPosition", v.clone()), ("cameraPoi", v), ("cameraFieldOfView", PyValue::Real(0.3)), ("poseData", PyValue::Dict(vec![(PyValue::Real(0.5), bstr("HeadTilt"))]))])
    }

    fn call(reg: &Registry, actor: i64, method: &str, args: &[PyValue]) -> PyValue {
        read_request(reg, &Request { service: "paperDollServer", method, args, kwargs: &[], bind_params: None, actor: Some(actor) })
    }

    #[test]
    fn creator_data_survives_save_and_normalizes_renderer_fields() {
        let mut reg = Registry::new(SandboxConfig::default());
        let id = reg.config().characters[0].character_id;
        let original = example();
        let portrait = settings();
        assert!(save_creation(&mut reg, id, Some(&original), Some(&portrait)));
        let dir = std::env::temp_dir().join(format!("eve-appearance-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = crate::store::FileStore::new(dir.join("world.dat"));
        crate::store::Store::save(&store, &reg.to_snapshot()).unwrap();
        let snap = crate::store::Store::load(&store).unwrap().unwrap();
        let mut fresh = Registry::new(SandboxConfig::default());
        fresh.apply_snapshot(snap);
        assert_eq!(saved(&fresh, id, 1), Some(original));
        let reply = call(&fresh, id, "GetPaperDollData", &[PyValue::Int(id)]);
        let PyValue::List(rows) = dict_get(attrs(&reply).unwrap(), b"modifiers").unwrap() else { panic!("rows") };
        assert_eq!(row(&rows[0], "ModifierRow", 3).unwrap()[2], PyValue::Int(0));
        let reply = call(&fresh, id, "GetPaperDollPortraitDataFor", &[PyValue::Int(id)]);
        let PyValue::Tuple(parts) = reply else { panic!("tuple") };
        let PyValue::List(rows) = &parts[0] else { panic!("list") };
        assert_eq!(dict_get(attrs(&rows[0]).unwrap(), b"cameraX"), Some(&PyValue::Real(1.0)));
        assert_eq!(dict_get(attrs(&rows[0]).unwrap(), b"headTilt"), Some(&PyValue::Real(0.5)));
        assert_eq!(saved(&fresh, id, 2), Some(portrait));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_non_row_constructor_and_bounds_batches() {
        let mut reg = Registry::new(SandboxConfig::default());
        let id = reg.config().characters[0].character_id;
        let bad = keyval(vec![("appearance", PyValue::Global(b"untrusted.Class".to_vec()))]);
        assert!(!save_creation(&mut reg, id, Some(&bad), None));
        assert!(save_creation(&mut reg, id, Some(&example()), None));
        let batch = PyValue::List(vec![PyValue::Int(id); MAX_BATCH + 1]);
        assert_eq!(call(&reg, id, "GetPaperDollDataBatch", &[batch]), PyValue::Dict(vec![]));
        let batch = PyValue::List(vec![PyValue::Int(id), PyValue::Int(id), PyValue::Int(i64::MAX)]);
        let PyValue::Dict(rows) = call(&reg, id, "GetPaperDollDataBatch", &[batch]) else { panic!("dict") };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].1, PyValue::Int(id));
        assert_eq!(call(&reg, i64::MAX, "GetMyPaperDollData", &[PyValue::Int(id)]), PyValue::None);
    }
}
