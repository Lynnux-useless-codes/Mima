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

