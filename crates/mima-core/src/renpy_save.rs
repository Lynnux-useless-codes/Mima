//! Ren'Py `.save` archive support for the Save Editor.
//!
//! A Ren'Py save is a ZIP archive containing `log` (a protocol-5 pickle of
//! `(store_roots, rollback_log)`), `json` metadata, a screenshot, and a
//! SHA-1/P-256 save signature. We expose editable store variables as a JSON
//! tree, surgically synchronize edits back into the parsed pickle graph, and
//! re-sign the rewritten `log` with Ren'Py's local token key so the game loads
//! the edited save without an unknown-token prompt.

use crate::savefile::{SaveFormat, SaveStyle, LoadedSave};
use base64::Engine as _;
use flate2::bufread::ZlibDecoder;
use flate2::read::DeflateDecoder;
use flate2::write::{DeflateEncoder, ZlibEncoder};
use flate2::Compression;
use num_bigint::{BigInt, BigUint};
use num_traits::{One, ToPrimitive, Zero};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;

/// Metadata retained for rewriting one Ren'Py save. The original archive is
/// kept so each save operation can preserve all unrelated ZIP entries exactly.
#[derive(Clone, PartialEq, Eq)]
pub struct RenPySaveMeta {
    pub original_bytes: Vec<u8>,
}

impl fmt::Debug for RenPySaveMeta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RenPySaveMeta")
            .field("original_bytes", &self.original_bytes.len())
            .finish()
    }
}

// ──────────────────────────────────────────────────────────────────────────
// Public save decode/encode
// ──────────────────────────────────────────────────────────────────────────

/// True when `bytes` is a Ren'Py save archive.
pub fn is_renpy_save(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"PK\x03\x04") {
        return false;
    }
    let Ok(zip) = read_zip(bytes) else {
        return false;
    };
    let has_log = zip.entries.iter().any(|e| e.name == "log");
    let has_marker = zip
        .entries
        .iter()
        .any(|e| matches!(e.name.as_str(), "json" | "renpy_version" | "extra_info"));
    has_log && has_marker
}

/// Decode one Ren'Py save archive into the Save Editor's JSON tree.
pub fn decode(bytes: &[u8]) -> Result<(Value, RenPySaveMeta), String> {
    let zip = read_zip(bytes)?;
    let log = zip_entry(&zip, "log")?;
    let top = parse_pickle(log)?;
    let root = roots_to_json(&top)?;
    Ok((
        root,
        RenPySaveMeta {
            original_bytes: bytes.to_vec(),
        },
    ))
}

/// Serialize a Ren'Py save with the current editable JSON tree.
pub fn serialize(meta: &RenPySaveMeta, new_root: &Value) -> Result<Vec<u8>, String> {
    let mut zip = read_zip(&meta.original_bytes)?;
    let log = zip_entry(&zip, "log")?.to_vec();
    let top = parse_pickle(&log)?;
    let original_root = roots_to_json(&top)?;
    if &original_root == new_root {
        return Ok(meta.original_bytes.clone());
    }

    let mut top = top;
    sync_roots(&mut top, new_root)?;
    let new_log = encode_pickle(&top)?;
    zip_set(&mut zip, "log", &new_log)?;

    match sign_load_data(&new_log)? {
        Some(signatures) => {
            zip_set(&mut zip, "signatures", signatures.as_bytes())?;
        }
        None => {
            // Without the local signing key, stale signatures make Ren'Py
            // reject the save even if the user accepts the unknown token.
            // Empty signatures take Ren'Py's explicit trust-and-load path.
            if zip
                .entries
                .iter()
                .any(|e| e.name == "signatures" && !e.uncompressed.is_empty())
            {
                zip_set(&mut zip, "signatures", b"")?;
            }
        }
    }

    write_zip(&zip)
}

/// Build a `LoadedSave` for a Ren'Py `.save` archive. Called by savefile.rs.
pub fn load_save(bytes: &[u8]) -> Result<LoadedSave, String> {
    let (root, meta) = decode(bytes)?;
    let entries = crate::savefile::flatten_save(&root);
    Ok(LoadedSave {
        root,
        entries,
        style: SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        },
        format: SaveFormat::RenPy(meta),
    })
}

// ──────────────────────────────────────────────────────────────────────────
// Ren'Py persistent data (zlib-compressed pickle + trailing signature)
// ──────────────────────────────────────────────────────────────────────────

fn looks_like_zlib(bytes: &[u8]) -> bool {
    bytes.len() >= 2
        && (bytes[0] & 0x0F) == 8
        && (((bytes[0] as u16) << 8) | bytes[1] as u16) % 31 == 0
}

fn decompress_persistent(bytes: &[u8]) -> Result<(Vec<u8>, usize), String> {
    let mut decoder = ZlibDecoder::new(bytes);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("Ren'Py persistent decompression failed: {e}"))?;
    let used = decoder.total_in() as usize;
    if used == 0 || used > bytes.len() {
        return Err("invalid Ren'Py persistent compressed stream".into());
    }
    Ok((out, used))
}

fn persistent_state_map(top: &RValue) -> Result<Rc<RefCell<Vec<(RValue, RValue)>>>, String> {
    let RValue::Object(obj) = top else {
        return Err("Ren'Py persistent is not an object".into());
    };
    let obj_ref = obj.borrow();
    let is_persistent = matches!(
        &obj_ref.ctor,
        RValue::Global(g) if g.as_ref() == "renpy.persistent.Persistent"
    );
    if !is_persistent {
        return Err("not a Ren'Py persistent pickle".into());
    }
    match &obj_ref.state {
        Some(RValue::Dict(map)) => Ok(map.clone()),
        _ => Err("Ren'Py persistent state is not a dict".into()),
    }
}

fn persistent_to_json(top: &RValue) -> Result<Value, String> {
    let state = persistent_state_map(top)?;
    let mut out = Map::new();
    let mut visiting = HashSet::new();
    for (k, v) in state.borrow().iter() {
        let Some(name) = rvalue_key_string(k) else {
            continue;
        };
        if name.starts_with('_') {
            continue;
        }
        if let Some(json) = rvalue_to_json(v, &mut visiting) {
            if json_has_editable(&json) {
                out.insert(format!("persistent.{name}"), json);
            }
        }
    }
    Ok(Value::Object(out))
}

fn sync_persistent(top: &mut RValue, new_root: &Value) -> Result<(), String> {
    let state = persistent_state_map(top)?;
    let map = new_root
        .as_object()
        .ok_or_else(|| "Ren'Py persistent root must be an object".to_string())?;
    for (key, new_val) in map {
        let name = key.strip_prefix("persistent.").unwrap_or(key.as_str());
        if name.is_empty() || new_val.is_null() {
            continue;
        }
        let mut found = false;
        {
            let mut entries = state.borrow_mut();
            for (k, v) in entries.iter_mut() {
                if rvalue_key_string(k).as_deref() == Some(name) {
                    sync_value(v, new_val)?;
                    found = true;
                    break;
                }
            }
        }
        if !found {
            state.borrow_mut().push((
                RValue::Str(Rc::from(name)),
                json_to_rvalue(new_val)?,
            ));
        }
    }
    Ok(())
}

/// True when `bytes` is a Ren'Py `persistent` data file.
pub fn is_renpy_persistent(bytes: &[u8]) -> bool {
    if !looks_like_zlib(bytes) {
        return false;
    }
    let Ok((data, _)) = decompress_persistent(bytes) else {
        return false;
    };
    let Ok(top) = parse_pickle(&data) else {
        return false;
    };
    persistent_state_map(&top).is_ok()
}

/// Decode Ren'Py persistent data into editable JSON.
pub fn decode_persistent(bytes: &[u8]) -> Result<(Value, RenPySaveMeta), String> {
    let (data, _) = decompress_persistent(bytes)?;
    let top = parse_pickle(&data)?;
    let root = persistent_to_json(&top)?;
    Ok((
        root,
        RenPySaveMeta {
            original_bytes: bytes.to_vec(),
        },
    ))
}

/// Serialize Ren'Py persistent data back to compressed pickle + signature.
pub fn serialize_persistent(meta: &RenPySaveMeta, new_root: &Value) -> Result<Vec<u8>, String> {
    let (data, _used) = decompress_persistent(&meta.original_bytes)?;
    let top = parse_pickle(&data)?;
    let original_root = persistent_to_json(&top)?;
    if &original_root == new_root {
        return Ok(meta.original_bytes.clone());
    }
    let mut top = top;
    sync_persistent(&mut top, new_root)?;
    let new_data = encode_pickle(&top)?;
    let signatures = sign_load_data(&new_data)?
        .ok_or_else(|| "Ren'Py signing key not found; cannot re-sign persistent data".to_string())?;
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(3));
    encoder
        .write_all(&new_data)
        .map_err(|e| format!("Ren'Py persistent compression failed: {e}"))?;
    let mut out = encoder
        .finish()
        .map_err(|e| format!("Ren'Py persistent compression failed: {e}"))?;
    out.extend_from_slice(signatures.as_bytes());
    Ok(out)
}

/// Build a `LoadedSave` for Ren'Py persistent data.
pub fn load_save_persistent(bytes: &[u8]) -> Result<LoadedSave, String> {
    let (root, meta) = decode_persistent(bytes)?;
    let entries = crate::savefile::flatten_save(&root);
    Ok(LoadedSave {
        root,
        entries,
        style: SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        },
        format: SaveFormat::RenPyPersistent(meta),
    })
}

// ──────────────────────────────────────────────────────────────────────────
// ZIP archive reader/writer (enough for Ren'Py's save archives)
// ──────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
struct ZipEntry {
    name: String,
    name_bytes: Vec<u8>,
    version_made: u16,
    version_needed: u16,
    flags: u16,
    method: u16,
    mod_time: u16,
    mod_date: u16,
    crc: u32,
    uncompressed: Vec<u8>,
    compressed: Vec<u8>,
    local_extra: Vec<u8>,
    central_extra: Vec<u8>,
    comment: Vec<u8>,
    internal_attrs: u16,
    external_attrs: u32,
}

#[derive(Clone, Debug)]
struct ZipArchive {
    entries: Vec<ZipEntry>,
    comment: Vec<u8>,
}

fn rd_u16(b: &[u8], off: usize) -> Result<u16, String> {
    let s = b.get(off..off + 2).ok_or_else(|| "truncated ZIP".to_string())?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}
fn rd_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let s = b.get(off..off + 4).ok_or_else(|| "truncated ZIP".to_string())?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn wr_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn wr_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn crc32(bytes: &[u8]) -> u32 {
    crc32fast::hash(bytes)
}

fn read_zip(bytes: &[u8]) -> Result<ZipArchive, String> {
    if bytes.len() < 22 {
        return Err("not a ZIP archive".into());
    }
    let min = bytes.len().saturating_sub(22 + 65535);
    let mut eocd = None;
    let mut i = bytes.len() - 22;
    loop {
        if bytes.get(i..i + 4) == Some(&[0x50, 0x4b, 0x05, 0x06][..]) {
            eocd = Some(i);
            break;
        }
        if i == min {
            break;
        }
        i -= 1;
    }
    let eocd = eocd.ok_or_else(|| "ZIP end-of-central-directory not found".to_string())?;
    let count = rd_u16(bytes, eocd + 10)? as usize;
    let cd_size = rd_u32(bytes, eocd + 12)? as usize;
    let cd_offset = rd_u32(bytes, eocd + 16)? as usize;
    let comment_len = rd_u16(bytes, eocd + 20)? as usize;
    if rd_u16(bytes, eocd + 4)? != 0 || rd_u16(bytes, eocd + 6)? != 0 {
        return Err("multi-disk ZIP archives are not supported".into());
    }
    if rd_u16(bytes, eocd + 8)? as usize != count {
        return Err("multi-disk ZIP archives are not supported".into());
    }
    if cd_offset + cd_size > bytes.len() || eocd + 22 + comment_len > bytes.len() {
        return Err("truncated ZIP central directory".into());
    }
    let comment = bytes[eocd + 22..eocd + 22 + comment_len].to_vec();
    let mut entries = Vec::with_capacity(count);
    let mut pos = cd_offset;
    for _ in 0..count {
        if bytes.get(pos..pos + 4) != Some(&[0x50, 0x4b, 0x01, 0x02][..]) {
            return Err("bad ZIP central directory entry".into());
        }
        let version_made = rd_u16(bytes, pos + 4)?;
        let version_needed = rd_u16(bytes, pos + 6)?;
        let flags = rd_u16(bytes, pos + 8)?;
        let method = rd_u16(bytes, pos + 10)?;
        let mod_time = rd_u16(bytes, pos + 12)?;
        let mod_date = rd_u16(bytes, pos + 14)?;
        let crc = rd_u32(bytes, pos + 16)?;
        let comp_size = rd_u32(bytes, pos + 20)? as usize;
        let uncomp_size = rd_u32(bytes, pos + 24)? as usize;
        let name_len = rd_u16(bytes, pos + 28)? as usize;
        let extra_len = rd_u16(bytes, pos + 30)? as usize;
        let ent_comment_len = rd_u16(bytes, pos + 32)? as usize;
        let internal_attrs = rd_u16(bytes, pos + 36)?;
        let external_attrs = rd_u32(bytes, pos + 38)?;
        let local_off = rd_u32(bytes, pos + 42)? as usize;
        let name_start = pos + 46;
        let name_end = name_start + name_len;
        let extra_end = name_end + extra_len;
        let comment_end = extra_end + ent_comment_len;
        if comment_end > bytes.len() {
            return Err("truncated ZIP central directory entry".into());
        }
        let name_bytes = bytes[name_start..name_end].to_vec();
        let name = String::from_utf8_lossy(&name_bytes).into_owned();
        let central_extra = bytes[name_end..extra_end].to_vec();
        let ent_comment = bytes[extra_end..comment_end].to_vec();

        if bytes.get(local_off..local_off + 4)
            != Some(&[0x50, 0x4b, 0x03, 0x04][..])
        {
            return Err(format!("bad ZIP local header for {name}"));
        }
        let l_flags = rd_u16(bytes, local_off + 6)?;
        let l_method = rd_u16(bytes, local_off + 8)?;
        let l_name_len = rd_u16(bytes, local_off + 26)? as usize;
        let l_extra_len = rd_u16(bytes, local_off + 28)? as usize;
        let data_start = local_off + 30 + l_name_len + l_extra_len;
        let data_end = data_start + comp_size;
        if data_end > bytes.len() {
            return Err(format!("truncated ZIP file data for {name}"));
        }
        if flags & 0x0001 != 0 || l_flags & 0x0001 != 0 {
            return Err("encrypted ZIP entries are not supported".into());
        }
        let compressed = bytes[data_start..data_end].to_vec();
        let local_extra =
            bytes[local_off + 30 + l_name_len..local_off + 30 + l_name_len + l_extra_len].to_vec();
        let uncompressed = match method {
            0 => compressed.clone(),
            8 => {
                let mut decoder = DeflateDecoder::new(compressed.as_slice());
                let mut out = Vec::with_capacity(uncomp_size);
                decoder
                    .read_to_end(&mut out)
                    .map_err(|e| format!("ZIP inflate failed for {name}: {e}"))?;
                out
            }
            other => {
                return Err(format!(
                    "unsupported ZIP compression method {other} for {name}"
                ))
            }
        };
        if uncompressed.len() != uncomp_size {
            return Err(format!("ZIP size mismatch for {name}"));
        }
        if crc32(&uncompressed) != crc {
            return Err(format!("ZIP CRC mismatch for {name}"));
        }
        let _ = l_method;
        entries.push(ZipEntry {
            name,
            name_bytes,
            version_made,
            version_needed,
            flags: flags & !0x0008,
            method,
            mod_time,
            mod_date,
            crc,
            uncompressed,
            compressed,
            local_extra,
            central_extra,
            comment: ent_comment,
            internal_attrs,
            external_attrs,
        });
        pos = comment_end;
    }
    Ok(ZipArchive { entries, comment })
}

fn zip_entry<'a>(zip: &'a ZipArchive, name: &str) -> Result<&'a [u8], String> {
    zip.entries
        .iter()
        .find(|e| e.name == name)
        .map(|e| e.uncompressed.as_slice())
        .ok_or_else(|| format!("Ren'Py save is missing {name}"))
}

fn deflate_bytes(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
    enc.write_all(bytes)
        .map_err(|e| format!("ZIP deflate failed: {e}"))?;
    enc.finish().map_err(|e| format!("ZIP deflate failed: {e}"))
}

fn zip_set(zip: &mut ZipArchive, name: &str, data: &[u8]) -> Result<(), String> {
    let crc = crc32(data);
    if let Some(e) = zip.entries.iter_mut().find(|e| e.name == name) {
        let method = if e.method == 0 || e.method == 8 {
            e.method
        } else {
            8
        };
        let compressed = if method == 0 {
            data.to_vec()
        } else {
            deflate_bytes(data)?
        };
        e.method = method;
        e.uncompressed = data.to_vec();
        e.compressed = compressed;
        e.crc = crc;
        return Ok(());
    }
    // New entries copy the timestamp/attrs of the original `log` entry so
    // the archive looks like a native Ren'Py save.
    let template = zip.entries.iter().find(|e| e.name == "log");
    let (version_made, version_needed, mod_time, mod_date, flags, local_extra, central_extra, internal_attrs, external_attrs) =
        if let Some(t) = template {
            (
                t.version_made,
                t.version_needed,
                t.mod_time,
                t.mod_date,
                t.flags & !0x0008,
                t.local_extra.clone(),
                t.central_extra.clone(),
                t.internal_attrs,
                t.external_attrs,
            )
        } else {
            (0x031e, 20, 0, 0, 0, Vec::new(), Vec::new(), 0, 0x1800000)
        };
    let compressed = deflate_bytes(data)?;
    zip.entries.push(ZipEntry {
        name: name.to_string(),
        name_bytes: name.as_bytes().to_vec(),
        version_made,
        version_needed,
        flags,
        method: 8,
        mod_time,
        mod_date,
        crc,
        uncompressed: data.to_vec(),
        compressed,
        local_extra,
        central_extra,
        comment: Vec::new(),
        internal_attrs,
        external_attrs,
    });
    Ok(())
}

fn write_zip(zip: &ZipArchive) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for e in &zip.entries {
        if e.uncompressed.len() > u32::MAX as usize || e.compressed.len() > u32::MAX as usize {
            return Err("ZIP64 save files are not supported".into());
        }
        let local_off = out.len() as u32;
        let flags = e.flags & !0x0008;
        out.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
        wr_u16(&mut out, e.version_needed);
        wr_u16(&mut out, flags);
        wr_u16(&mut out, e.method);
        wr_u16(&mut out, e.mod_time);
        wr_u16(&mut out, e.mod_date);
        wr_u32(&mut out, e.crc);
        wr_u32(&mut out, e.compressed.len() as u32);
        wr_u32(&mut out, e.uncompressed.len() as u32);
        wr_u16(&mut out, e.name_bytes.len() as u16);
        wr_u16(&mut out, e.local_extra.len() as u16);
        out.extend_from_slice(&e.name_bytes);
        out.extend_from_slice(&e.local_extra);
        out.extend_from_slice(&e.compressed);

        central.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
        wr_u16(&mut central, e.version_made);
        wr_u16(&mut central, e.version_needed);
        wr_u16(&mut central, flags);
        wr_u16(&mut central, e.method);
        wr_u16(&mut central, e.mod_time);
        wr_u16(&mut central, e.mod_date);
        wr_u32(&mut central, e.crc);
        wr_u32(&mut central, e.compressed.len() as u32);
        wr_u32(&mut central, e.uncompressed.len() as u32);
        wr_u16(&mut central, e.name_bytes.len() as u16);
        wr_u16(&mut central, e.central_extra.len() as u16);
        wr_u16(&mut central, e.comment.len() as u16);
        wr_u16(&mut central, 0); // disk number start
        wr_u16(&mut central, e.internal_attrs);
        wr_u32(&mut central, e.external_attrs);
        wr_u32(&mut central, local_off);
        central.extend_from_slice(&e.name_bytes);
        central.extend_from_slice(&e.central_extra);
        central.extend_from_slice(&e.comment);
    }
    let cd_offset = out.len() as u32;
    if zip.entries.len() > u16::MAX as usize || central.len() > u32::MAX as usize {
        return Err("ZIP64 save files are not supported".into());
    }
    out.extend_from_slice(&central);
    out.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    wr_u16(&mut out, 0);
    wr_u16(&mut out, 0);
    wr_u16(&mut out, zip.entries.len() as u16);
    wr_u16(&mut out, zip.entries.len() as u16);
    wr_u32(&mut out, central.len() as u32);
    wr_u32(&mut out, cd_offset);
    wr_u16(&mut out, zip.comment.len() as u16);
    out.extend_from_slice(&zip.comment);
    Ok(out)
}

// ──────────────────────────────────────────────────────────────────────────
// Ren'Py save pickle graph
// ──────────────────────────────────────────────────────────────────────────

#[derive(Clone)]
enum RValue {
    None,
    Bool(bool),
    Int(BigInt),
    Float(f64),
    Str(Rc<str>),
    Bytes(Rc<Vec<u8>>),
    Global(Rc<str>),
    Tuple(Rc<Vec<RValue>>),
    List(Rc<RefCell<Vec<RValue>>>),
    Dict(Rc<RefCell<Vec<(RValue, RValue)>>>),
    Set(Rc<RefCell<Vec<RValue>>>),
    Object(Rc<RefCell<RObject>>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ObjectKind {
    NewObj,
    NewObjEx,
    Reduce,
}

#[derive(Clone)]
struct RObject {
    kind: ObjectKind,
    ctor: RValue,
    args: Vec<RValue>,
    kwargs: Option<RValue>,
    state: Option<RValue>,
    list_items: Vec<RValue>,
    dict_items: Vec<(RValue, RValue)>,
    set_items: Vec<RValue>,
}

fn rvalue_key_string(v: &RValue) -> Option<String> {
    match v {
        RValue::Str(s) => Some(s.to_string()),
        RValue::Int(i) => Some(i.to_string()),
        RValue::Bool(b) => Some(if *b { "true" } else { "false" }.to_string()),
        _ => None,
    }
}

fn key_eq(a: &RValue, b: &RValue) -> bool {
    match (a, b) {
        (RValue::Str(x), RValue::Str(y)) => x == y,
        (RValue::Int(x), RValue::Int(y)) => x == y,
        (RValue::Bool(x), RValue::Bool(y)) => x == y,
        (RValue::None, RValue::None) => true,
        (RValue::Float(x), RValue::Float(y)) => x == y,
        (RValue::Tuple(x), RValue::Tuple(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(a, b)| key_eq(a, b))
        }
        (RValue::Global(x), RValue::Global(y)) => x == y,
        _ => false,
    }
}

fn dict_set(entries: &mut Vec<(RValue, RValue)>, k: RValue, v: RValue) {
    if let Some(slot) = entries.iter_mut().find(|(ek, _)| key_eq(ek, &k)) {
        slot.1 = v;
    } else {
        entries.push((k, v));
    }
}

// ── Pickle parser ──────────────────────────────────────────────────────────

enum StackItem {
    Val(RValue),
    Mark,
}

struct PickleParser<'a> {
    data: &'a [u8],
    pos: usize,
    stack: Vec<StackItem>,
    memo: Vec<RValue>,
}

impl<'a> PickleParser<'a> {
    fn byte(&mut self) -> Result<u8, String> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| "truncated Ren'Py pickle".to_string())?;
        self.pos += 1;
        Ok(b)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.data.len() {
            return Err("truncated Ren'Py pickle".into());
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64(&mut self) -> Result<u64, String> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn pop(&mut self) -> Result<RValue, String> {
        match self.stack.pop() {
            Some(StackItem::Val(v)) => Ok(v),
            _ => Err("Ren'Py pickle stack underflow".into()),
        }
    }
    fn pop_mark(&mut self) -> Result<Vec<RValue>, String> {
        let mut vals = Vec::new();
        loop {
            match self.stack.pop() {
                Some(StackItem::Val(v)) => vals.push(v),
                Some(StackItem::Mark) => break,
                None => return Err("Ren'Py pickle missing MARK".into()),
            }
        }
        vals.reverse();
        Ok(vals)
    }
    fn push(&mut self, v: RValue) {
        self.stack.push(StackItem::Val(v));
    }
    fn memo_get(&self, id: usize) -> Result<RValue, String> {
        self.memo
            .get(id)
            .cloned()
            .ok_or_else(|| format!("Ren'Py pickle bad memo id {id}"))
    }
    fn read_unicode(&mut self, n: usize) -> Result<RValue, String> {
        let b = self.take(n)?;
        let s = std::str::from_utf8(b).map_err(|_| "invalid UTF-8 in Ren'Py pickle".to_string())?;
        Ok(RValue::Str(Rc::from(s)))
    }
    fn read_bytes(&mut self, n: usize) -> Result<RValue, String> {
        let b = self.take(n)?.to_vec();
        Ok(RValue::Bytes(Rc::new(b)))
    }
    fn read_long(&mut self, n: usize) -> Result<RValue, String> {
        let b = self.take(n)?;
        let v = if b.is_empty() {
            BigInt::zero()
        } else {
            BigInt::from_signed_bytes_le(b)
        };
        Ok(RValue::Int(v))
    }
    fn seq_args(v: RValue) -> Result<Vec<RValue>, String> {
        match v {
            RValue::Tuple(t) => Ok(t.as_ref().clone()),
            RValue::List(l) => Ok(l.borrow().clone()),
            _ => Err("Ren'Py pickle NEWOBJ/REDUCE args are not a sequence".into()),
        }
    }
    fn append_item(target: RValue, item: RValue) -> Result<RValue, String> {
        match &target {
            RValue::List(l) => {
                l.borrow_mut().push(item);
                Ok(target)
            }
            RValue::Object(o) => {
                o.borrow_mut().list_items.push(item);
                Ok(target)
            }
            _ => Err("Ren'Py pickle APPEND on non-list".into()),
        }
    }
    fn append_items(target: RValue, items: Vec<RValue>) -> Result<RValue, String> {
        match &target {
            RValue::List(l) => {
                l.borrow_mut().extend(items);
                Ok(target)
            }
            RValue::Object(o) => {
                o.borrow_mut().list_items.extend(items);
                Ok(target)
            }
            _ => Err("Ren'Py pickle APPENDS on non-list".into()),
        }
    }
    fn set_item(target: RValue, k: RValue, v: RValue) -> Result<RValue, String> {
        match &target {
            RValue::Dict(d) => {
                dict_set(&mut d.borrow_mut(), k, v);
                Ok(target)
            }
            RValue::Object(o) => {
                dict_set(&mut o.borrow_mut().dict_items, k, v);
                Ok(target)
            }
            _ => Err("Ren'Py pickle SETITEM on non-dict".into()),
        }
    }
    fn add_items(target: RValue, items: Vec<RValue>) -> Result<RValue, String> {
        match &target {
            RValue::Set(s) => {
                s.borrow_mut().extend(items);
                Ok(target)
            }
            RValue::Object(o) => {
                o.borrow_mut().set_items.extend(items);
                Ok(target)
            }
            _ => Err("Ren'Py pickle ADDITEMS on non-set".into()),
        }
    }

    fn run(mut self) -> Result<RValue, String> {
        loop {
            let op = self
                .data
                .get(self.pos)
                .copied()
                .ok_or_else(|| "Ren'Py pickle missing STOP".to_string())?;
            self.pos += 1;
            match op {
                0x80 => {
                    let ver = self.byte()?;
                    if ver > 5 {
                        return Err(format!("unsupported Ren'Py pickle protocol {ver}"));
                    }
                }
                0x95 => {
                    let _ = self.u64()?;
                }
                b'.' => return self.pop(),
                b'(' => self.stack.push(StackItem::Mark),
                b'N' => self.push(RValue::None),
                0x88 => self.push(RValue::Bool(true)),
                0x89 => self.push(RValue::Bool(false)),
                b'J' => {
                    let v = self.u32()? as i32;
                    self.push(RValue::Int(BigInt::from(v)));
                }
                b'K' => {
                    let v = self.byte()?;
                    self.push(RValue::Int(BigInt::from(v)));
                }
                b'M' => {
                    let v = self.u16()?;
                    self.push(RValue::Int(BigInt::from(v)));
                }
                0x8a => {
                    let n = self.byte()? as usize;
                    let v = self.read_long(n)?;
                    self.push(v);
                }
                0x8b => {
                    let n = self.u32()? as usize;
                    let v = self.read_long(n)?;
                    self.push(v);
                }
                b'G' => {
                    let b = self.take(8)?;
                    let v = f64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
                    self.push(RValue::Float(v));
                }
                0x8c => {
                    let n = self.byte()? as usize;
                    let v = self.read_unicode(n)?;
                    self.push(v);
                }
                b'X' => {
                    let n = self.u32()? as usize;
                    let v = self.read_unicode(n)?;
                    self.push(v);
                }
                0x8d => {
                    let n = self.u64()? as usize;
                    let v = self.read_unicode(n)?;
                    self.push(v);
                }
                b'C' => {
                    let n = self.byte()? as usize;
                    let v = self.read_bytes(n)?;
                    self.push(v);
                }
                b'B' => {
                    let n = self.u32()? as usize;
                    let v = self.read_bytes(n)?;
                    self.push(v);
                }
                0x8e => {
                    let n = self.u64()? as usize;
                    let v = self.read_bytes(n)?;
                    self.push(v);
                }
                b')' => self.push(RValue::Tuple(Rc::new(Vec::new()))),
                b']' => self.push(RValue::List(Rc::new(RefCell::new(Vec::new())))),
                b'}' => self.push(RValue::Dict(Rc::new(RefCell::new(Vec::new())))),
                0x8f => self.push(RValue::Set(Rc::new(RefCell::new(Vec::new())))),
                0x85 => {
                    let a = self.pop()?;
                    self.push(RValue::Tuple(Rc::new(vec![a])));
                }
                0x86 => {
                    let a = self.pop()?;
                    let b = self.pop()?;
                    self.push(RValue::Tuple(Rc::new(vec![b, a])));
                }
                0x87 => {
                    let a = self.pop()?;
                    let b = self.pop()?;
                    let c = self.pop()?;
                    self.push(RValue::Tuple(Rc::new(vec![c, b, a])));
                }
                b't' => {
                    let vals = self.pop_mark()?;
                    self.push(RValue::Tuple(Rc::new(vals)));
                }
                b'l' => {
                    let vals = self.pop_mark()?;
                    self.push(RValue::List(Rc::new(RefCell::new(vals))));
                }
                b'd' => {
                    let vals = self.pop_mark()?;
                    if vals.len() % 2 != 0 {
                        return Err("Ren'Py pickle DICT with odd items".into());
                    }
                    let mut entries = Vec::new();
                    let mut it = vals.into_iter();
                    while let (Some(k), Some(v)) = (it.next(), it.next()) {
                        dict_set(&mut entries, k, v);
                    }
                    self.push(RValue::Dict(Rc::new(RefCell::new(entries))));
                }
                0x91 => {
                    let vals = self.pop_mark()?;
                    self.push(RValue::Set(Rc::new(RefCell::new(vals))));
                }
                b'a' => {
                    let item = self.pop()?;
                    let target = self.pop()?;
                    let target = Self::append_item(target, item)?;
                    self.push(target);
                }
                b'e' => {
                    let items = self.pop_mark()?;
                    let target = self.pop()?;
                    let target = Self::append_items(target, items)?;
                    self.push(target);
                }
                b's' => {
                    let v = self.pop()?;
                    let k = self.pop()?;
                    let target = self.pop()?;
                    let target = Self::set_item(target, k, v)?;
                    self.push(target);
                }
                b'u' => {
                    let vals = self.pop_mark()?;
                    if vals.len() % 2 != 0 {
                        return Err("Ren'Py pickle SETITEMS with odd items".into());
                    }
                    let target = self.pop()?;
                    let mut it = vals.into_iter();
                    let mut target = target;
                    while let (Some(k), Some(v)) = (it.next(), it.next()) {
                        target = Self::set_item(target, k, v)?;
                    }
                    self.push(target);
                }
                0x90 => {
                    let items = self.pop_mark()?;
                    let target = self.pop()?;
                    let target = Self::add_items(target, items)?;
                    self.push(target);
                }
                0x94 => {
                    let v = match self.stack.last() {
                        Some(StackItem::Val(v)) => v.clone(),
                        _ => return Err("Ren'Py pickle MEMOIZE without value".into()),
                    };
                    self.memo.push(v);
                }
                b'h' => {
                    let id = self.byte()? as usize;
                    let v = self.memo_get(id)?;
                    self.push(v);
                }
                b'j' => {
                    let id = self.u32()? as usize;
                    let v = self.memo_get(id)?;
                    self.push(v);
                }
                b'c' => {
                    let mut module = Vec::new();
                    loop {
                        let b = self.byte()?;
                        if b == b'\n' {
                            break;
                        }
                        module.push(b);
                    }
                    let mut name = Vec::new();
                    loop {
                        let b = self.byte()?;
                        if b == b'\n' {
                            break;
                        }
                        name.push(b);
                    }
                    let full = format!(
                        "{}.{}",
                        String::from_utf8_lossy(&module),
                        String::from_utf8_lossy(&name)
                    );
                    self.push(RValue::Global(Rc::from(full.as_str())));
                }
                0x93 => {
                    let name = self.pop()?;
                    let module = self.pop()?;
                    let (RValue::Str(m), RValue::Str(n)) = (module, name) else {
                        return Err("Ren'Py pickle STACK_GLOBAL with non-string".into());
                    };
                    let full = format!("{m}.{n}");
                    self.push(RValue::Global(Rc::from(full.as_str())));
                }
                0x81 | 0x92 => {
                    let kwargs = if op == 0x92 {
                        Some(self.pop()?)
                    } else {
                        None
                    };
                    let args = self.pop()?;
                    let args = Self::seq_args(args)?;
                    let ctor = self.pop()?;
                    self.push(RValue::Object(Rc::new(RefCell::new(RObject {
                        kind: if op == 0x92 {
                            ObjectKind::NewObjEx
                        } else {
                            ObjectKind::NewObj
                        },
                        ctor,
                        args,
                        kwargs,
                        state: None,
                        list_items: Vec::new(),
                        dict_items: Vec::new(),
                        set_items: Vec::new(),
                    }))));
                }
                b'R' => {
                    let args = self.pop()?;
                    let args = Self::seq_args(args)?;
                    let ctor = self.pop()?;
                    self.push(RValue::Object(Rc::new(RefCell::new(RObject {
                        kind: ObjectKind::Reduce,
                        ctor,
                        args,
                        kwargs: None,
                        state: None,
                        list_items: Vec::new(),
                        dict_items: Vec::new(),
                        set_items: Vec::new(),
                    }))));
                }
                b'b' => {
                    let state = self.pop()?;
                    let obj = self.pop()?;
                    match &obj {
                        RValue::Object(o) => {
                            o.borrow_mut().state = Some(state);
                            self.push(obj);
                        }
                        _ => return Err("Ren'Py pickle BUILD on non-object".into()),
                    }
                }
                b'0' => {
                    let _ = self.pop()?;
                }
                b'1' => {
                    let _ = self.pop_mark()?;
                }
                b'2' => {
                    let v = match self.stack.last() {
                        Some(StackItem::Val(v)) => v.clone(),
                        _ => return Err("Ren'Py pickle DUP without value".into()),
                    };
                    self.push(v);
                }
                other => {
                    return Err(format!(
                        "unsupported Ren'Py pickle opcode 0x{other:02x} at {}",
                        self.pos - 1
                    ));
                }
            }
        }
    }
}

fn parse_pickle(data: &[u8]) -> Result<RValue, String> {
    PickleParser {
        data,
        pos: 0,
        stack: Vec::new(),
        memo: Vec::new(),
    }
    .run()
}

// ── Pickle writer ──────────────────────────────────────────────────────────

const TAG_TUPLE: u8 = 1;
const TAG_LIST: u8 = 2;
const TAG_DICT: u8 = 3;
const TAG_SET: u8 = 4;
const TAG_OBJECT: u8 = 5;

struct PickleWriter {
    out: Vec<u8>,
    next_memo: usize,
    memo_ptrs: HashMap<(u8, usize), usize>,
    memo_strs: HashMap<String, usize>,
    memo_bytes: HashMap<Vec<u8>, usize>,
    memo_globals: HashMap<String, usize>,
}

impl PickleWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            next_memo: 0,
            memo_ptrs: HashMap::new(),
            memo_strs: HashMap::new(),
            memo_bytes: HashMap::new(),
            memo_globals: HashMap::new(),
        }
    }
    fn write_binget(&mut self, id: usize) {
        if id <= 0xFF {
            self.out.push(b'h');
            self.out.push(id as u8);
        } else {
            self.out.push(b'j');
            self.out.extend_from_slice(&(id as u32).to_le_bytes());
        }
    }
    fn assign_memo(&mut self) -> usize {
        let id = self.next_memo;
        self.next_memo += 1;
        self.out.push(0x94);
        id
    }
    fn unicode_raw(&mut self, s: &str) {
        let b = s.as_bytes();
        if b.len() <= 0xFF {
            self.out.push(0x8c);
            self.out.push(b.len() as u8);
        } else if b.len() <= u32::MAX as usize {
            self.out.push(b'X');
            self.out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        } else {
            self.out.push(0x8d);
            self.out.extend_from_slice(&(b.len() as u64).to_le_bytes());
        }
        self.out.extend_from_slice(b);
    }
    fn bytes_raw(&mut self, b: &[u8]) {
        if b.len() <= 0xFF {
            self.out.push(b'C');
            self.out.push(b.len() as u8);
        } else if b.len() <= u32::MAX as usize {
            self.out.push(b'B');
            self.out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        } else {
            self.out.push(0x8e);
            self.out.extend_from_slice(&(b.len() as u64).to_le_bytes());
        }
        self.out.extend_from_slice(b);
    }
    fn write_long(&mut self, n: &BigInt) {
        let b = n.to_signed_bytes_le();
        let b = if b.is_empty() { vec![0] } else { b };
        if b.len() <= 0xFF {
            self.out.push(0x8a);
            self.out.push(b.len() as u8);
        } else {
            self.out.push(0x8b);
            self.out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        }
        self.out.extend_from_slice(&b);
    }
    fn write_int(&mut self, n: &BigInt) {
        if let Some(i) = n.to_i64() {
            if (0..=255).contains(&i) {
                self.out.push(b'K');
                self.out.push(i as u8);
                return;
            }
            if (0..=65535).contains(&i) {
                self.out.push(b'M');
                self.out.extend_from_slice(&(i as u16).to_le_bytes());
                return;
            }
            if i >= i32::MIN as i64 && i <= i32::MAX as i64 {
                self.out.push(b'J');
                self.out.extend_from_slice(&(i as i32).to_le_bytes());
                return;
            }
        }
        self.write_long(n);
    }
    fn tuple_raw(&mut self, items: &[RValue]) -> Result<(), String> {
        match items.len() {
            0 => self.out.push(b')'),
            1 => {
                self.write_value(&items[0])?;
                self.out.push(0x85);
            }
            2 => {
                self.write_value(&items[0])?;
                self.write_value(&items[1])?;
                self.out.push(0x86);
            }
            3 => {
                self.write_value(&items[0])?;
                self.write_value(&items[1])?;
                self.write_value(&items[2])?;
                self.out.push(0x87);
            }
            _ => {
                self.out.push(b'(');
                for item in items {
                    self.write_value(item)?;
                }
                self.out.push(b't');
            }
        }
        Ok(())
    }
    fn write_global(&mut self, g: &str) -> Result<(), String> {
        if let Some(&id) = self.memo_globals.get(g) {
            self.write_binget(id);
            return Ok(());
        }
        let (module, name) = g
            .rsplit_once('.')
            .ok_or_else(|| format!("invalid pickle global {g:?}"))?;
        self.unicode_raw(module);
        self.unicode_raw(name);
        self.out.push(0x93);
        let id = self.assign_memo();
        self.memo_globals.insert(g.to_string(), id);
        Ok(())
    }
    fn write_value(&mut self, v: &RValue) -> Result<(), String> {
        match v {
            RValue::None => self.out.push(b'N'),
            RValue::Bool(true) => self.out.push(0x88),
            RValue::Bool(false) => self.out.push(0x89),
            RValue::Int(n) => self.write_int(n),
            RValue::Float(f) => {
                self.out.push(b'G');
                self.out.extend_from_slice(&f.to_be_bytes());
            }
            RValue::Str(s) => {
                if let Some(&id) = self.memo_strs.get(s.as_ref()) {
                    self.write_binget(id);
                } else {
                    self.unicode_raw(s);
                    let id = self.assign_memo();
                    self.memo_strs.insert(s.to_string(), id);
                }
            }
            RValue::Bytes(b) => {
                if let Some(&id) = self.memo_bytes.get(b.as_ref()) {
                    self.write_binget(id);
                } else {
                    self.bytes_raw(b);
                    let id = self.assign_memo();
                    self.memo_bytes.insert(b.as_ref().clone(), id);
                }
            }
            RValue::Global(g) => self.write_global(g)?,
            RValue::Tuple(t) => {
                let ptr = Rc::as_ptr(t) as usize;
                if let Some(&id) = self.memo_ptrs.get(&(TAG_TUPLE, ptr)) {
                    self.write_binget(id);
                    return Ok(());
                }
                self.tuple_raw(t)?;
                let id = self.assign_memo();
                self.memo_ptrs.insert((TAG_TUPLE, ptr), id);
            }
            RValue::List(l) => {
                let ptr = Rc::as_ptr(l) as usize;
                if let Some(&id) = self.memo_ptrs.get(&(TAG_LIST, ptr)) {
                    self.write_binget(id);
                    return Ok(());
                }
                self.out.push(b']');
                let id = self.assign_memo();
                self.memo_ptrs.insert((TAG_LIST, ptr), id);
                let items = l.borrow();
                if !items.is_empty() {
                    self.out.push(b'(');
                    for item in items.iter() {
                        self.write_value(item)?;
                    }
                    self.out.push(b'e');
                }
            }
            RValue::Dict(d) => {
                let ptr = Rc::as_ptr(d) as usize;
                if let Some(&id) = self.memo_ptrs.get(&(TAG_DICT, ptr)) {
                    self.write_binget(id);
                    return Ok(());
                }
                self.out.push(b'}');
                let id = self.assign_memo();
                self.memo_ptrs.insert((TAG_DICT, ptr), id);
                let entries = d.borrow();
                if !entries.is_empty() {
                    self.out.push(b'(');
                    for (k, val) in entries.iter() {
                        self.write_value(k)?;
                        self.write_value(val)?;
                    }
                    self.out.push(b'u');
                }
            }
            RValue::Set(s) => {
                let ptr = Rc::as_ptr(s) as usize;
                if let Some(&id) = self.memo_ptrs.get(&(TAG_SET, ptr)) {
                    self.write_binget(id);
                    return Ok(());
                }
                self.out.push(0x8f);
                let id = self.assign_memo();
                self.memo_ptrs.insert((TAG_SET, ptr), id);
                let items = s.borrow();
                if !items.is_empty() {
                    self.out.push(b'(');
                    for item in items.iter() {
                        self.write_value(item)?;
                    }
                    self.out.push(0x90);
                }
            }
            RValue::Object(o) => self.write_object(o)?,
        }
        Ok(())
    }
    fn write_object(&mut self, o: &Rc<RefCell<RObject>>) -> Result<(), String> {
        let ptr = Rc::as_ptr(o) as usize;
        if let Some(&id) = self.memo_ptrs.get(&(TAG_OBJECT, ptr)) {
            self.write_binget(id);
            return Ok(());
        }
        let obj = o.borrow();
        self.write_value(&obj.ctor)?;
        self.tuple_raw(&obj.args)?;
        if let Some(kwargs) = &obj.kwargs {
            self.write_value(kwargs)?;
        }
        match obj.kind {
            ObjectKind::NewObj => self.out.push(0x81),
            ObjectKind::NewObjEx => self.out.push(0x92),
            ObjectKind::Reduce => self.out.push(b'R'),
        }
        let id = self.assign_memo();
        self.memo_ptrs.insert((TAG_OBJECT, ptr), id);
        if !obj.list_items.is_empty() {
            self.out.push(b'(');
            for item in &obj.list_items {
                self.write_value(item)?;
            }
            self.out.push(b'e');
        }
        if !obj.dict_items.is_empty() {
            self.out.push(b'(');
            for (k, v) in &obj.dict_items {
                self.write_value(k)?;
                self.write_value(v)?;
            }
            self.out.push(b'u');
        }
        if !obj.set_items.is_empty() {
            self.out.push(b'(');
            for item in &obj.set_items {
                self.write_value(item)?;
            }
            self.out.push(0x90);
        }
        if let Some(state) = &obj.state {
            self.write_value(state)?;
            self.out.push(b'b');
        }
        Ok(())
    }
}

fn encode_pickle(top: &RValue) -> Result<Vec<u8>, String> {
    let mut writer = PickleWriter::new();
    writer.write_value(top)?;
    writer.out.push(b'.');
    let body = writer.out;
    let mut out = Vec::with_capacity(body.len() + 11);
    out.push(0x80);
    out.push(5);
    out.push(0x95);
    out.extend_from_slice(&(body.len() as u64).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

// ── JSON conversion and edit synchronization ───────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    List,
    Dict,
}

fn object_container_kind(obj: &RObject) -> Option<ContainerKind> {
    if !obj.dict_items.is_empty() && !obj.list_items.is_empty() {
        return None;
    }
    if !obj.dict_items.is_empty() {
        return Some(ContainerKind::Dict);
    }
    if !obj.list_items.is_empty() {
        return Some(ContainerKind::List);
    }
    if let RValue::Global(cls) = &obj.ctor {
        let c: &str = cls;
        if c.ends_with("RevertableDict")
            || c.ends_with("RevertableDefaultDict")
            || c.ends_with("OrderedDict")
        {
            return Some(ContainerKind::Dict);
        }
        if c.ends_with("RevertableList") {
            return Some(ContainerKind::List);
        }
    }
    None
}

fn rvalue_to_json(v: &RValue, visiting: &mut HashSet<(u8, usize)>) -> Option<Value> {
    match v {
        RValue::None | RValue::Global(_) | RValue::Bytes(_) | RValue::Set(_) => None,
        RValue::Bool(b) => Some(Value::Bool(*b)),
        RValue::Int(n) => {
            if let Some(i) = n.to_i64() {
                Some(Value::Number(i.into()))
            } else {
                n.to_u64().map(|u| Value::Number(u.into()))
            }
        }
        RValue::Float(f) => serde_json::Number::from_f64(*f).map(Value::Number),
        RValue::Str(s) => Some(Value::String(s.to_string())),
        RValue::Tuple(t) => {
            let key = (6u8, Rc::as_ptr(t) as usize);
            if !visiting.insert(key) {
                return None;
            }
            let arr = t
                .iter()
                .map(|x| rvalue_to_json(x, visiting).unwrap_or(Value::Null))
                .collect();
            visiting.remove(&key);
            Some(Value::Array(arr))
        }
        RValue::List(l) => {
            let key = (TAG_LIST, Rc::as_ptr(l) as usize);
            if !visiting.insert(key) {
                return None;
            }
            let arr = l
                .borrow()
                .iter()
                .map(|x| rvalue_to_json(x, visiting).unwrap_or(Value::Null))
                .collect();
            visiting.remove(&key);
            Some(Value::Array(arr))
        }
        RValue::Dict(d) => {
            let key = (TAG_DICT, Rc::as_ptr(d) as usize);
            if !visiting.insert(key) {
                return None;
            }
            let mut map = Map::new();
            for (k, val) in d.borrow().iter() {
                let Some(ks) = rvalue_key_string(k) else {
                    continue;
                };
                let jv = rvalue_to_json(val, visiting).unwrap_or(Value::Null);
                map.insert(ks, jv);
            }
            visiting.remove(&key);
            Some(Value::Object(map))
        }
        RValue::Object(o) => {
            let kind = object_container_kind(&o.borrow());
            let key = (TAG_OBJECT, Rc::as_ptr(o) as usize);
            match kind {
                Some(ContainerKind::List) => {
                    if !visiting.insert(key) {
                        return None;
                    }
                    let arr = o
                        .borrow()
                        .list_items
                        .iter()
                        .map(|x| rvalue_to_json(x, visiting).unwrap_or(Value::Null))
                        .collect();
                    visiting.remove(&key);
                    Some(Value::Array(arr))
                }
                Some(ContainerKind::Dict) => {
                    if !visiting.insert(key) {
                        return None;
                    }
                    let mut map = Map::new();
                    for (k, val) in o.borrow().dict_items.iter() {
                        let Some(ks) = rvalue_key_string(k) else {
                            continue;
                        };
                        let jv = rvalue_to_json(val, visiting).unwrap_or(Value::Null);
                        map.insert(ks, jv);
                    }
                    visiting.remove(&key);
                    Some(Value::Object(map))
                }
                None => None,
            }
        }
    }
}

fn json_has_editable(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Array(a) => a.is_empty() || a.iter().any(json_has_editable),
        Value::Object(o) => o.is_empty() || o.values().any(json_has_editable),
        _ => true,
    }
}

fn roots_to_json(top: &RValue) -> Result<Value, String> {
    let RValue::Tuple(t) = top else {
        return Err("Ren'Py save log is not a (roots, log) tuple".into());
    };
    let Some(RValue::Dict(roots)) = t.first() else {
        return Err("Ren'Py save roots are not a dict".into());
    };
    let mut out = Map::new();
    let mut visiting = HashSet::new();
    for (k, v) in roots.borrow().iter() {
        let Some(key) = rvalue_key_string(k) else {
            continue;
        };
        if let Some(json) = rvalue_to_json(v, &mut visiting) {
            if json_has_editable(&json) {
                out.insert(key, json);
            }
        }
    }
    Ok(Value::Object(out))
}

fn json_to_rvalue(v: &Value) -> Result<RValue, String> {
    Ok(match v {
        Value::Null => RValue::None,
        Value::Bool(b) => RValue::Bool(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                RValue::Int(BigInt::from(i))
            } else if let Some(u) = n.as_u64() {
                RValue::Int(BigInt::from(u))
            } else {
                RValue::Float(n.as_f64().ok_or_else(|| "invalid JSON number".to_string())?)
            }
        }
        Value::String(s) => RValue::Str(Rc::from(s.as_str())),
        Value::Array(items) => {
            let mut list_items = Vec::with_capacity(items.len());
            for item in items {
                list_items.push(json_to_rvalue(item)?);
            }
            RValue::Object(Rc::new(RefCell::new(RObject {
                kind: ObjectKind::NewObj,
                ctor: RValue::Global(Rc::from("renpy.revertable.RevertableList")),
                args: Vec::new(),
                kwargs: None,
                state: None,
                list_items,
                dict_items: Vec::new(),
                set_items: Vec::new(),
            })))
        }
        Value::Object(map) => {
            let mut dict_items = Vec::with_capacity(map.len());
            for (k, item) in map {
                dict_items.push((
                    RValue::Str(Rc::from(k.as_str())),
                    json_to_rvalue(item)?,
                ));
            }
            RValue::Object(Rc::new(RefCell::new(RObject {
                kind: ObjectKind::NewObj,
                ctor: RValue::Global(Rc::from("renpy.revertable.RevertableDict")),
                args: Vec::new(),
                kwargs: None,
                state: None,
                list_items: Vec::new(),
                dict_items,
                set_items: Vec::new(),
            })))
        }
    })
}

fn sync_list_items(items: &mut Vec<RValue>, arr: &[Value]) -> Result<(), String> {
    for (i, new_val) in arr.iter().enumerate() {
        if new_val.is_null() {
            continue;
        }
        if i < items.len() {
            sync_value(&mut items[i], new_val)?;
        } else {
            items.push(json_to_rvalue(new_val)?);
        }
    }
    Ok(())
}

fn sync_dict_entries(
    entries: &mut Vec<(RValue, RValue)>,
    map: &Map<String, Value>,
) -> Result<(), String> {
    for (key, new_val) in map {
        if let Some(pos) = entries
            .iter()
            .position(|(k, _)| rvalue_key_string(k).as_deref() == Some(key.as_str()))
        {
            if !new_val.is_null() {
                sync_value(&mut entries[pos].1, new_val)?;
            }
        } else if !new_val.is_null() {
            entries.push((
                RValue::Str(Rc::from(key.as_str())),
                json_to_rvalue(new_val)?,
            ));
        }
    }
    Ok(())
}

fn sync_value(slot: &mut RValue, new_val: &Value) -> Result<(), String> {
    if new_val.is_null() {
        return Ok(());
    }
    match slot {
        RValue::None => {
            *slot = json_to_rvalue(new_val)?;
            Ok(())
        }
        RValue::Bool(b) => match new_val {
            Value::Bool(nb) => {
                *b = *nb;
                Ok(())
            }
            _ => Err("expected bool value for Ren'Py save field".into()),
        },
        RValue::Int(i) => match new_val {
            Value::Number(n) => {
                if let Some(v) = n.as_i64() {
                    *i = BigInt::from(v);
                } else if let Some(v) = n.as_u64() {
                    *i = BigInt::from(v);
                } else {
                    return Err("expected integer value for Ren'Py save field".into());
                }
                Ok(())
            }
            _ => Err("expected integer value for Ren'Py save field".into()),
        },
        RValue::Float(f) => match new_val {
            Value::Number(n) => {
                *f = n
                    .as_f64()
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| "expected finite number for Ren'Py save field".to_string())?;
                Ok(())
            }
            _ => Err("expected number for Ren'Py save field".into()),
        },
        RValue::Str(s) => match new_val {
            Value::String(ns) => {
                *s = Rc::from(ns.as_str());
                Ok(())
            }
            _ => Err("expected string value for Ren'Py save field".into()),
        },
        RValue::Tuple(t) => {
            let Value::Array(arr) = new_val else {
                return Err("expected array for Ren'Py save tuple".into());
            };
            let old = t.clone();
            let mut out = Vec::with_capacity(old.len().max(arr.len()));
            for (i, nv) in arr.iter().enumerate() {
                if i < old.len() {
                    if nv.is_null() {
                        out.push(old[i].clone());
                    } else {
                        let mut item = old[i].clone();
                        sync_value(&mut item, nv)?;
                        out.push(item);
                    }
                } else if !nv.is_null() {
                    out.push(json_to_rvalue(nv)?);
                }
            }
            for item in old.iter().skip(arr.len()) {
                out.push(item.clone());
            }
            *slot = RValue::Tuple(Rc::new(out));
            Ok(())
        }
        RValue::List(l) => {
            let Value::Array(arr) = new_val else {
                return Err("expected array for Ren'Py save list".into());
            };
            let mut items = l.borrow_mut();
            sync_list_items(&mut items, arr)
        }
        RValue::Dict(d) => {
            let Value::Object(map) = new_val else {
                return Err("expected object for Ren'Py save dict".into());
            };
            let mut entries = d.borrow_mut();
            sync_dict_entries(&mut entries, map)
        }
        RValue::Object(o) => {
            let kind = object_container_kind(&o.borrow());
            match kind {
                Some(ContainerKind::List) => {
                    let Value::Array(arr) = new_val else {
                        return Err("expected array for Ren'Py save list".into());
                    };
                    let mut obj = o.borrow_mut();
                    sync_list_items(&mut obj.list_items, arr)
                }
                Some(ContainerKind::Dict) => {
                    let Value::Object(map) = new_val else {
                        return Err("expected object for Ren'Py save dict".into());
                    };
                    let mut obj = o.borrow_mut();
                    sync_dict_entries(&mut obj.dict_items, map)
                }
                None => {
                    // Opaque custom classes were hidden from the JSON tree.
                    Ok(())
                }
            }
        }
        RValue::Global(_) | RValue::Bytes(_) | RValue::Set(_) => Ok(()),
    }
}

fn sync_roots(top: &mut RValue, new_root: &Value) -> Result<(), String> {
    let RValue::Tuple(t) = top else {
        return Err("Ren'Py save log is not a (roots, log) tuple".into());
    };
    let Some(RValue::Dict(roots_rc)) = t.first() else {
        return Err("Ren'Py save roots are not a dict".into());
    };
    let roots_rc = roots_rc.clone();
    let map = new_root
        .as_object()
        .ok_or_else(|| "Ren'Py save root must be an object".to_string())?;
    for (key, new_val) in map {
        let mut found = false;
        {
            let mut entries = roots_rc.borrow_mut();
            for (k, v) in entries.iter_mut() {
                if rvalue_key_string(k).as_deref() == Some(key.as_str()) {
                    if !new_val.is_null() {
                        sync_value(v, new_val)?;
                    }
                    found = true;
                    break;
                }
            }
        }
        if !found && !new_val.is_null() {
            roots_rc.borrow_mut().push((
                RValue::Str(Rc::from(key.as_str())),
                json_to_rvalue(new_val)?,
            ));
        }
    }
    Ok(())
}

// ──────────────────────────────────────────────────────────────────────────
// Ren'Py save signatures (ECDSA P-256 / SHA-1, raw r||s)
// ──────────────────────────────────────────────────────────────────────────

fn signing_keys_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(root) = std::env::var_os("RENPY_PATH_TO_SAVES") {
        out.push(PathBuf::from(root).join("tokens").join("security_keys.txt"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        out.push(home.join(".renpy/tokens/security_keys.txt"));
        out.push(home.join("Library/RenPy/tokens/security_keys.txt"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        out.push(
            PathBuf::from(appdata)
                .join("RenPy")
                .join("tokens")
                .join("security_keys.txt"),
        );
    }
    out
}

struct SigningKey {
    scalar: BigUint,
    verifying_b64: String,
}

fn load_signing_keys() -> Result<Vec<SigningKey>, String> {
    let Some(path) = signing_keys_candidates()
        .into_iter()
        .find(|p| p.is_file())
    else {
        return Ok(Vec::new());
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let mut keys = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.first().copied() != Some("signing-key") || parts.len() < 2 {
            continue;
        }
        let priv_der = base64::engine::general_purpose::STANDARD
            .decode(parts[1])
            .map_err(|_| "invalid Ren'Py signing key base64".to_string())?;
        let scalar = parse_sec1_private_scalar(&priv_der)?;
        let verifying_der = if parts.len() >= 3 {
            base64::engine::general_purpose::STANDARD
                .decode(parts[2])
                .map_err(|_| "invalid Ren'Py verifying key base64".to_string())?
        } else {
            let point = public_point_from_sec1(&priv_der, &scalar, true);
            spki_from_point(&point)
        };
        keys.push(SigningKey {
            scalar,
            verifying_b64: base64::engine::general_purpose::STANDARD
                .encode(&verifying_der),
        });
    }
    Ok(keys)
}

fn sign_load_data(log: &[u8]) -> Result<Option<String>, String> {
    let keys = load_signing_keys()?;
    if keys.is_empty() {
        return Ok(None);
    }
    let rng = ring::rand::SystemRandom::new();
    let mut out = String::new();
    for key in &keys {
        let sig = ecdsa_sign_sha1(log, &key.scalar, &rng)?;
        out.push_str("signature ");
        out.push_str(&key.verifying_b64);
        out.push(' ');
        out.push_str(&base64::engine::general_purpose::STANDARD.encode(sig));
        out.push('\n');
    }
    Ok(Some(out))
}

fn der_tlv<'a>(data: &'a [u8], pos: &mut usize) -> Result<(u8, &'a [u8]), String> {
    if *pos >= data.len() {
        return Err("truncated DER".into());
    }
    let tag = data[*pos];
    *pos += 1;
    if *pos >= data.len() {
        return Err("truncated DER length".into());
    }
    let lb = data[*pos];
    *pos += 1;
    let len = if lb & 0x80 == 0 {
        lb as usize
    } else {
        let n = (lb & 0x7f) as usize;
        if n == 0 || n > 8 || *pos + n > data.len() {
            return Err("bad DER length".into());
        }
        let mut len = 0usize;
        for _ in 0..n {
            len = (len << 8) | data[*pos] as usize;
            *pos += 1;
        }
        len
    };
    if *pos + len > data.len() {
        return Err("truncated DER value".into());
    }
    let value = &data[*pos..*pos + len];
    *pos += len;
    Ok((tag, value))
}

fn parse_sec1_private_scalar(der: &[u8]) -> Result<BigUint, String> {
    let mut pos = 0;
    let (tag, seq) = der_tlv(der, &mut pos)?;
    if tag != 0x30 {
        return Err("Ren'Py signing key is not a DER sequence".into());
    }
    let mut i = 0;
    let (t_ver, _ver) = der_tlv(seq, &mut i)?;
    if t_ver != 0x02 {
        return Err("Ren'Py signing key missing version".into());
    }
    let (t_key, key_bytes) = der_tlv(seq, &mut i)?;
    if t_key != 0x04 || key_bytes.is_empty() || key_bytes.len() > 33 {
        return Err("Ren'Py signing key missing private scalar".into());
    }
    let key_bytes = if key_bytes.len() == 33 && key_bytes[0] == 0 {
        &key_bytes[1..]
    } else {
        key_bytes
    };
    let scalar = BigUint::from_bytes_be(key_bytes);
    let n = p256_n();
    if scalar.is_zero() || scalar >= n {
        return Err("invalid P-256 private scalar".into());
    }
    Ok(scalar)
}

fn public_point_from_sec1(der: &[u8], scalar: &BigUint, allow_derive: bool) -> Vec<u8> {
    let mut pos = 0;
    if let Ok((0x30, seq)) = der_tlv(der, &mut pos) {
        let mut i = 0;
        let mut _version = None;
        let mut _private = None;
        while i < seq.len() {
            let Ok((tag, value)) = der_tlv(seq, &mut i) else {
                break;
            };
            match tag {
                0x02 => _version = Some(value),
                0x04 => _private = Some(value),
                0xa1 => {
                    let mut j = 0;
                    if let Ok((0x03, bits)) = der_tlv(value, &mut j) {
                        if bits.len() == 66 && bits[0] == 0 {
                            return bits[1..].to_vec();
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if allow_derive {
        if let Ok((x, y)) = p256_scalar_mul_g(scalar) {
            let mut point = Vec::with_capacity(65);
            point.push(4);
            point.extend_from_slice(&scalar_padded(&x)[..]);
            point.extend_from_slice(&scalar_padded(&y)[..]);
            return point;
        }
    }
    Vec::new()
}

fn spki_from_point(point: &[u8]) -> Vec<u8> {
    let mut out = vec![
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06,
        0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
    ];
    if point.len() == 65 {
        out.extend_from_slice(point);
    }
    out
}

fn p256_p() -> BigUint {
    BigUint::parse_bytes(
        b"ffffffff00000001000000000000000000000000ffffffffffffffffffffffff",
        16,
    )
    .unwrap()
}
fn p256_n() -> BigUint {
    BigUint::parse_bytes(
        b"ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
        16,
    )
    .unwrap()
}
fn p256_gx() -> BigUint {
    BigUint::parse_bytes(
        b"6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
        16,
    )
    .unwrap()
}
fn p256_gy() -> BigUint {
    BigUint::parse_bytes(
        b"4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
        16,
    )
    .unwrap()
}

fn mod_add(a: &BigUint, b: &BigUint, p: &BigUint) -> BigUint {
    let s = a + b;
    if &s >= p {
        s - p
    } else {
        s
    }
}
fn mod_sub(a: &BigUint, b: &BigUint, p: &BigUint) -> BigUint {
    if a >= b {
        a - b
    } else {
        p - (b - a)
    }
}
fn mod_mul(a: &BigUint, b: &BigUint, p: &BigUint) -> BigUint {
    (a * b) % p
}
fn mod_sq(a: &BigUint, p: &BigUint) -> BigUint {
    (a * a) % p
}

#[derive(Clone)]
struct JacPoint {
    x: BigUint,
    y: BigUint,
    z: BigUint,
}
impl JacPoint {
    fn inf() -> Self {
        Self {
            x: BigUint::zero(),
            y: BigUint::zero(),
            z: BigUint::zero(),
        }
    }
}

fn jac_double(pt: &JacPoint, p: &BigUint, a: &BigUint) -> JacPoint {
    if pt.z.is_zero() || pt.y.is_zero() {
        return JacPoint::inf();
    }
    let two = BigUint::from(2u32);
    let three = BigUint::from(3u32);
    let four = BigUint::from(4u32);
    let eight = BigUint::from(8u32);
    let y2 = mod_sq(&pt.y, p);
    let s = mod_mul(&four, &mod_mul(&pt.x, &y2, p), p);
    let x2 = mod_sq(&pt.x, p);
    let z2 = mod_sq(&pt.z, p);
    let z4 = mod_sq(&z2, p);
    let m = mod_add(&mod_mul(&three, &x2, p), &mod_mul(a, &z4, p), p);
    let two_s = mod_mul(&two, &s, p);
    let x3 = mod_sub(&mod_sq(&m, p), &two_s, p);
    let y4 = mod_sq(&y2, p);
    let eight_y4 = mod_mul(&eight, &y4, p);
    let y3 = mod_sub(
        &mod_mul(&m, &mod_sub(&s, &x3, p), p),
        &eight_y4,
        p,
    );
    let z3 = mod_mul(&mod_mul(&two, &pt.y, p), &pt.z, p);
    JacPoint {
        x: x3,
        y: y3,
        z: z3,
    }
}

fn jac_add_mixed(
    pt: &JacPoint,
    qx: &BigUint,
    qy: &BigUint,
    p: &BigUint,
    a: &BigUint,
) -> JacPoint {
    if pt.z.is_zero() {
        return JacPoint {
            x: qx.clone(),
            y: qy.clone(),
            z: BigUint::one(),
        };
    }
    let z2 = mod_sq(&pt.z, p);
    let z3 = mod_mul(&z2, &pt.z, p);
    let u2 = mod_mul(qx, &z2, p);
    let s2 = mod_mul(qy, &z3, p);
    let h = mod_sub(&u2, &pt.x, p);
    let r = mod_sub(&s2, &pt.y, p);
    if h.is_zero() {
        if r.is_zero() {
            return jac_double(pt, p, a);
        }
        return JacPoint::inf();
    }
    let two = BigUint::from(2u32);
    let h2 = mod_sq(&h, p);
    let h3 = mod_mul(&h2, &h, p);
    let xh2 = mod_mul(&pt.x, &h2, p);
    let two_xh2 = mod_mul(&two, &xh2, p);
    let x3 = mod_sub(&mod_sub(&mod_sq(&r, p), &h3, p), &two_xh2, p);
    let y3 = mod_sub(
        &mod_mul(&r, &mod_sub(&xh2, &x3, p), p),
        &mod_mul(&pt.y, &h3, p),
        p,
    );
    let z3 = mod_mul(&pt.z, &h, p);
    JacPoint {
        x: x3,
        y: y3,
        z: z3,
    }
}

fn p256_scalar_mul_g(k: &BigUint) -> Result<(BigUint, BigUint), String> {
    let p = p256_p();
    let n = p256_n();
    let _ = n;
    let a = &p - BigUint::from(3u32);
    let gx = p256_gx();
    let gy = p256_gy();
    let mut r = JacPoint::inf();
    for byte in k.to_bytes_be() {
        for bit in (0..8).rev() {
            r = jac_double(&r, &p, &a);
            if (byte >> bit) & 1 == 1 {
                r = jac_add_mixed(&r, &gx, &gy, &p, &a);
            }
        }
    }
    if r.z.is_zero() {
        return Err("P-256 point at infinity".into());
    }
    let z_inv = r.z.modpow(&(&p - BigUint::from(2u32)), &p);
    let z_inv2 = mod_sq(&z_inv, &p);
    let x = mod_mul(&r.x, &z_inv2, &p);
    let z_inv3 = mod_mul(&z_inv2, &z_inv, &p);
    let y = mod_mul(&r.y, &z_inv3, &p);
    Ok((x, y))
}

fn scalar_padded(v: &BigUint) -> [u8; 32] {
    let b = v.to_bytes_be();
    let mut out = [0u8; 32];
    let start = 32usize.saturating_sub(b.len());
    let take = b.len().min(32);
    out[start..start + take].copy_from_slice(&b[b.len() - take..]);
    out
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x67452301,
        0xEFCDAB89,
        0x98BADCFE,
        0x10325476,
        0xC3D2E1F0,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn ecdsa_sign_sha1(
    data: &[u8],
    d: &BigUint,
    rng: &dyn ring::rand::SecureRandom,
) -> Result<[u8; 64], String> {
    let n = p256_n();
    let z = BigUint::from_bytes_be(&sha1(data));
    let z = if z >= n { z % &n } else { z };
    loop {
        let mut kb = [0u8; 32];
        rng.fill(&mut kb)
            .map_err(|_| "could not generate ECDSA nonce".to_string())?;
        let k = BigUint::from_bytes_be(&kb);
        if k.is_zero() || k >= n {
            continue;
        }
        let (rx, _) = p256_scalar_mul_g(&k)?;
        let r = &rx % &n;
        if r.is_zero() {
            continue;
        }
        let k_inv = k.modpow(&(&n - BigUint::from(2u32)), &n);
        let rd = (&r * d) % &n;
        let sum = (&z + rd) % &n;
        let s = (k_inv * sum) % &n;
        if s.is_zero() {
            continue;
        }
        let r32 = scalar_padded(&r);
        let s32 = scalar_padded(&s);
        let mut sig = [0u8; 64];
        sig[..32].copy_from_slice(&r32);
        sig[32..].copy_from_slice(&s32);
        return Ok(sig);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::savefile::{
        apply_save_edits, insert_save_value, load_save_path, save_entry_text, serialize_loaded_save,
        LoadedSave, SaveEdit, SaveKey,
    };

    fn obj_new(class: &str, args: Vec<RValue>, state: Option<RValue>) -> RValue {
        RValue::Object(Rc::new(RefCell::new(RObject {
            kind: ObjectKind::NewObj,
            ctor: RValue::Global(Rc::from(class)),
            args,
            kwargs: None,
            state,
            list_items: Vec::new(),
            dict_items: Vec::new(),
            set_items: Vec::new(),
        })))
    }

    fn dict_value(items: Vec<(&str, RValue)>) -> RValue {
        RValue::Dict(Rc::new(RefCell::new(
            items
                .into_iter()
                .map(|(k, v)| (RValue::Str(Rc::from(k)), v))
                .collect(),
        )))
    }

    fn s(v: &str) -> RValue {
        RValue::Str(Rc::from(v))
    }
    fn i(v: i64) -> RValue {
        RValue::Int(BigInt::from(v))
    }

    fn synthetic_save() -> Vec<u8> {
        let items = RValue::Object(Rc::new(RefCell::new(RObject {
            kind: ObjectKind::NewObj,
            ctor: RValue::Global(Rc::from("renpy.revertable.RevertableList")),
            args: Vec::new(),
            kwargs: None,
            state: None,
            list_items: vec![s("Sword"), i(3)],
            dict_items: Vec::new(),
            set_items: Vec::new(),
        })));
        let player = RValue::Object(Rc::new(RefCell::new(RObject {
            kind: ObjectKind::NewObj,
            ctor: RValue::Global(Rc::from("renpy.revertable.RevertableDict")),
            args: Vec::new(),
            kwargs: None,
            state: None,
            list_items: Vec::new(),
            dict_items: vec![
                (s("name"), s("Alex")),
                (s("hp"), i(5)),
                (s("items"), items),
            ],
            set_items: Vec::new(),
        })));
        let opaque = obj_new(
            "renpy.display.layout.Null",
            Vec::new(),
            Some(dict_value(vec![("hidden", i(99))])),
        );
        let roots = RValue::Dict(Rc::new(RefCell::new(vec![
            (s("store.gold"), i(10)),
            (s("store.player"), player),
            (s("store.deleted"), RValue::Global(Rc::from("renpy.rollback.deleted"))),
            (s("store.opaque"), opaque),
        ])));
        let log = obj_new(
            "renpy.rollback.RollbackLog",
            Vec::new(),
            Some(dict_value(vec![("rollback_limit", i(0))])),
        );
        let top = RValue::Tuple(Rc::new(vec![roots, log]));
        let log_bytes = encode_pickle(&top).unwrap();

        let archive = ZipArchive {
            entries: vec![
                ZipEntry {
                    name: "json".into(),
                    name_bytes: b"json".to_vec(),
                    version_made: 0x031e,
                    version_needed: 20,
                    flags: 0,
                    method: 8,
                    mod_time: 0,
                    mod_date: 0,
                    crc: crc32(b"{}"),
                    uncompressed: b"{}".to_vec(),
                    compressed: deflate_bytes(b"{}").unwrap(),
                    local_extra: Vec::new(),
                    central_extra: Vec::new(),
                    comment: Vec::new(),
                    internal_attrs: 0,
                    external_attrs: 0x1800000,
                },
                ZipEntry {
                    name: "renpy_version".into(),
                    name_bytes: b"renpy_version".to_vec(),
                    version_made: 0x031e,
                    version_needed: 20,
                    flags: 0,
                    method: 8,
                    mod_time: 0,
                    mod_date: 0,
                    crc: crc32(b"Ren'Py 8.5.3"),
                    uncompressed: b"Ren'Py 8.5.3".to_vec(),
                    compressed: deflate_bytes(b"Ren'Py 8.5.3").unwrap(),
                    local_extra: Vec::new(),
                    central_extra: Vec::new(),
                    comment: Vec::new(),
                    internal_attrs: 0,
                    external_attrs: 0x1800000,
                },
                ZipEntry {
                    name: "log".into(),
                    name_bytes: b"log".to_vec(),
                    version_made: 0x031e,
                    version_needed: 20,
                    flags: 0,
                    method: 8,
                    mod_time: 0,
                    mod_date: 0,
                    crc: crc32(&log_bytes),
                    uncompressed: log_bytes.clone(),
                    compressed: deflate_bytes(&log_bytes).unwrap(),
                    local_extra: Vec::new(),
                    central_extra: Vec::new(),
                    comment: Vec::new(),
                    internal_attrs: 0,
                    external_attrs: 0x1800000,
                },
            ],
            comment: Vec::new(),
        };
        write_zip(&archive).unwrap()
    }

    #[test]
    fn sha1_known_vectors() {
        let abc = sha1(b"abc");
        assert_eq!(
            abc,
            [
                0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e,
                0x25, 0x71, 0x78, 0x50, 0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d
            ]
        );
        assert_eq!(
            sha1(b""),
            [
                0xda, 0x39, 0xa3, 0xee, 0x5e, 0x6b, 0x4b, 0x0d, 0x32, 0x55,
                0xbf, 0xef, 0x95, 0x60, 0x18, 0x90, 0xaf, 0xd8, 0x07, 0x09
            ]
        );
    }

    #[test]
    fn zip_roundtrip_and_update() {
        let save = synthetic_save();
        assert!(is_renpy_save(&save));
        let mut zip = read_zip(&save).unwrap();
        assert_eq!(zip.entries.len(), 3);
        assert_eq!(zip_entry(&zip, "log").unwrap().first().copied(), Some(0x80));
        zip_set(&mut zip, "signatures", b"abc").unwrap();
        let out = write_zip(&zip).unwrap();
        let back = read_zip(&out).unwrap();
        assert_eq!(back.entries.len(), 4);
        assert_eq!(zip_entry(&back, "signatures").unwrap(), b"abc");
        assert_eq!(zip_entry(&back, "json").unwrap(), b"{}");
    }

    #[test]
    fn pickle_roundtrip_preserves_cycles_aliases_and_objects() {
        let shared = RValue::List(Rc::new(RefCell::new(vec![i(1), s("x")])));
        let cyc = RValue::List(Rc::new(RefCell::new(Vec::new())));
        if let RValue::List(l) = &cyc {
            l.borrow_mut().push(i(7));
            l.borrow_mut().push(cyc.clone());
        }
        let roots = RValue::Dict(Rc::new(RefCell::new(vec![
            (s("store.a"), shared.clone()),
            (s("store.b"), shared),
            (s("store.cycle"), cyc),
            (
                s("store.obj"),
                obj_new(
                    "renpy.curry.Partial",
                    vec![RValue::Global(Rc::from("renpy.display.transition.Fade"))],
                    Some(RValue::Tuple(Rc::new(vec![s("state"), i(2)]))),
                ),
            ),
        ])));
        let top = RValue::Tuple(Rc::new(vec![
            roots,
            obj_new(
                "renpy.rollback.RollbackLog",
                Vec::new(),
                Some(dict_value(vec![("x", i(1))])),
            ),
        ]));
        let bytes = encode_pickle(&top).unwrap();
        let parsed = parse_pickle(&bytes).unwrap();
        let json = roots_to_json(&parsed).unwrap();
        assert_eq!(json["store.a"], serde_json::json!([1, "x"]));
        assert_eq!(json["store.b"], serde_json::json!([1, "x"]));
        // Cycle is represented as a hidden null placeholder without hanging.
        assert_eq!(json["store.cycle"], serde_json::json!([7, null]));
        // Opaque object state is not exposed, but survives parse/write.
        let encoded_again = encode_pickle(&parsed).unwrap();
        let reparsed = parse_pickle(&encoded_again).unwrap();
        let mut visiting = HashSet::new();
        let rv = match &reparsed {
            RValue::Tuple(t) => &t[0],
            _ => panic!("not tuple"),
        };
        assert!(rvalue_to_json(rv, &mut visiting).is_some());
    }

    #[test]
    fn persistent_decode_sync_and_hidden_fields() {
        let state = dict_value(vec![
            ("_version", s("V1.0")),
            ("_preferences", i(5)),
            ("name", s("Ray")),
            ("lory", RValue::Bool(true)),
            ("urm", dict_value(vec![("seen", i(2))])),
        ]);
        let top = obj_new(
            "renpy.persistent.Persistent",
            Vec::new(),
            Some(state),
        );
        let data = encode_pickle(&top).unwrap();
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(3));
        encoder.write_all(&data).unwrap();
        let compressed = encoder.finish().unwrap();
        assert!(is_renpy_persistent(&compressed));
        assert!(!is_renpy_save(&compressed));

        let (root, _) = decode_persistent(&compressed).unwrap();
        assert_eq!(root["persistent.name"], "Ray");
        assert_eq!(root["persistent.lory"], true);
        assert_eq!(root["persistent.urm"]["seen"], 2);
        assert!(root.get("persistent._version").is_none());
        assert!(root.get("persistent._preferences").is_none());

        let mut edited = root;
        edited["persistent.name"] = Value::String("Mima".into());
        edited["persistent.lory"] = Value::Bool(false);
        edited["persistent.urm"]["seen"] = Value::from(9);
        edited["persistent.new_field"] = Value::String("hello".into());
        edited["plain_new_field"] = Value::from(3);
        let mut top = top;
        sync_persistent(&mut top, &edited).unwrap();
        let data2 = encode_pickle(&top).unwrap();
        let parsed = parse_pickle(&data2).unwrap();
        let root2 = persistent_to_json(&parsed).unwrap();
        assert_eq!(root2["persistent.name"], "Mima");
        assert_eq!(root2["persistent.lory"], false);
        assert_eq!(root2["persistent.urm"]["seen"], 9);
        assert_eq!(root2["persistent.new_field"], "hello");
        assert_eq!(root2["persistent.plain_new_field"], 3);
        // Hidden internal fields stay in the graph untouched.
        let state = persistent_state_map(&parsed).unwrap();
        assert!(state
            .borrow()
            .iter()
            .any(|(k, _)| rvalue_key_string(k).as_deref() == Some("_preferences")));
    }

    #[test]
    fn synthetic_renpy_save_loads_edits_and_reserializes() {
        let dir = std::env::temp_dir().join(format!(
            "mima-renpy-save-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("slot.save");
        let original = synthetic_save();
        std::fs::write(&path, &original).unwrap();

        let loaded = load_save_path(&path).unwrap();
        assert!(matches!(loaded.format, crate::savefile::SaveFormat::RenPy(_)));
        let displays: Vec<&str> = loaded.entries.iter().map(|e| e.display.as_str()).collect();
        assert_eq!(
            displays,
            vec![
                "store.gold",
                "store.player.name",
                "store.player.hp",
                "store.player.items[0]",
                "store.player.items[1]"
            ]
        );
        let unedited = serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format).unwrap();
        assert_eq!(unedited, original);

        let mut edited: LoadedSave = loaded;
        let gold = edited.entries[0].clone();
        let hp = edited
            .entries
            .iter()
            .find(|e| e.display == "store.player.hp")
            .unwrap()
            .clone();
        apply_save_edits(
            &mut edited.root,
            &[
                (gold.path, SaveEdit::Int(999)),
                (hp.path, SaveEdit::Int(42)),
            ],
        )
        .unwrap();
        insert_save_value(
            &mut edited.root,
            &[
                SaveKey::Key("store.player".into()),
                SaveKey::Key("mana".into()),
            ],
            Value::from(12),
        )
        .unwrap();
        insert_save_value(
            &mut edited.root,
            &[
                SaveKey::Key("store.player".into()),
                SaveKey::Key("items".into()),
                SaveKey::Index(2),
            ],
            Value::String("Shield".into()),
        )
        .unwrap();
        insert_save_value(
            &mut edited.root,
            &[SaveKey::Key("store.new_var".into())],
            Value::from(true),
        )
        .unwrap();

        let bytes = serialize_loaded_save(&edited.root, &edited.style, &edited.format).unwrap();
        assert!(is_renpy_save(&bytes));
        std::fs::write(&path, &bytes).unwrap();
        let reloaded = load_save_path(&path).unwrap();
        let get = |d: &str| {
            reloaded
                .entries
                .iter()
                .find(|e| e.display == d)
                .map(|e| save_entry_text(&reloaded.root, e))
                .unwrap_or_default()
        };
        assert_eq!(get("store.gold"), "999");
        assert_eq!(get("store.player.hp"), "42");
        assert_eq!(get("store.player.mana"), "12");
        assert_eq!(get("store.player.items[2]"), "Shield");
        assert_eq!(get("store.new_var"), "true");
        // The opaque custom object remains present in the rewritten pickle.
        let zip = read_zip(&bytes).unwrap();
        let top = parse_pickle(zip_entry(&zip, "log").unwrap()).unwrap();
        let roots = match &top {
            RValue::Tuple(t) => match &t[0] {
                RValue::Dict(d) => d.clone(),
                _ => panic!("roots not dict"),
            },
            _ => panic!("top not tuple"),
        };
        assert!(roots
            .borrow()
            .iter()
            .any(|(k, _)| rvalue_key_string(k).as_deref() == Some("store.opaque")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
