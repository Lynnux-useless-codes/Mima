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

