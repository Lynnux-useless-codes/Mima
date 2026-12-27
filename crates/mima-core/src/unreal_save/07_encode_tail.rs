fn encode_scalar(
    type_name: &str,
    value: &Value,
    out: &mut Vec<u8>,
) -> Result<(), String> {
    match type_name {
        "NameProperty" | "StrProperty" | "EnumProperty" => {
            write_fstring(out, as_str(value, type_name)?);
        }
        "IntProperty" => {
            out.extend_from_slice(&(as_i64(value, type_name)? as i32).to_le_bytes());
        }
        "UInt32Property" => {
            let n = u32::try_from(as_u64(value, type_name)?)
                .map_err(|_| "UInt32 map value out of range".to_string())?;
            out.extend_from_slice(&n.to_le_bytes());
        }
        "Int64Property" => out.extend_from_slice(&as_i64(value, type_name)?.to_le_bytes()),
        "UInt64Property" => out.extend_from_slice(&as_u64(value, type_name)?.to_le_bytes()),
        "FloatProperty" => out.extend_from_slice(&(as_f64(value, type_name)? as f32).to_le_bytes()),
        "DoubleProperty" => out.extend_from_slice(&as_f64(value, type_name)?.to_le_bytes()),
        "BoolProperty" => {
            let b = value
                .as_bool()
                .ok_or_else(|| "expected bool".to_string())?;
            out.push(if b { 1 } else { 0 });
        }
        "ByteProperty" => {
            let n = value
                .as_u64()
                .ok_or_else(|| "expected byte".to_string())?;
            out.push(u8::try_from(n).map_err(|_| "byte out of range".to_string())?);
        }
        other => return Err(format!("unsupported Unreal scalar type {other}")),
    }
    Ok(())
}

fn decompress_container_like(
    data: &[u8],
    meta: &UnrealSaveMeta,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let chunk_size = if meta.block_size == 0 {
        131_072usize
    } else {
        usize::try_from(meta.block_size).unwrap_or(131_072)
    };
    for chunk in data.chunks(chunk_size) {
        let mut encoder = flate2::write::ZlibEncoder::new(
            Vec::new(),
            flate2::Compression::default(),
        );
        encoder
            .write_all(chunk)
            .map_err(|e| format!("Unreal save compression failed: {e}"))?;
        let compressed = encoder
            .finish()
            .map_err(|e| format!("Unreal save compression failed: {e}"))?;
        out.extend_from_slice(&BLOCK_MAGIC.to_le_bytes());
        out.extend_from_slice(&meta.block_marker.to_le_bytes());
        out.extend_from_slice(&meta.block_size.to_le_bytes());
        out.push(meta.compression_flag);
        let comp_len = compressed.len() as u64;
        let uncomp_len = chunk.len() as u64;
        out.extend_from_slice(&comp_len.to_le_bytes());
        out.extend_from_slice(&uncomp_len.to_le_bytes());
        out.extend_from_slice(&comp_len.to_le_bytes());
        out.extend_from_slice(&uncomp_len.to_le_bytes());
        out.extend_from_slice(&compressed);
    }
    Ok(out)
}

pub fn serialize(root: &Value, meta: &UnrealSaveMeta) -> Result<Vec<u8>, String> {
    let mut payload = Vec::new();
    encode_property_list(&meta.root, root, &mut payload)?;
    payload.extend_from_slice(&[0u8; 4]);
    let mut data = Vec::with_capacity(payload.len() + 8);
    data.extend_from_slice(&((payload.len() + 4) as u32).to_le_bytes());
    data.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    data.extend_from_slice(&payload);
    decompress_container_like(&data, meta)
}

pub fn hash_bytes(bytes: &[u8]) -> [u8; 32] {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, HASH_KEY);
    let tag = ring::hmac::sign(&key, bytes);
    let mut out = [0u8; 32];
    out.copy_from_slice(tag.as_ref());
    out
}

/// Update the sibling `.hash` file after Mima writes an edited slot.
pub fn write_hash_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let hash_path = path.with_extension("hash");
    if !hash_path.is_file() {
        return Ok(());
    }
    let hash = hash_bytes(bytes);
    let tmp = hash_path.with_file_name(format!(
        ".{}.mima-tmp",
        hash_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "hash".into())
    ));
    std::fs::write(&tmp, hash).map_err(|e| format!("hash write failed: {e}"))?;
    if let Err(e) = std::fs::rename(&tmp, &hash_path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("hash write failed: {e}"));
    }
    Ok(())
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}
