fn decode_file(bytes: &[u8]) -> Result<DecodedEs3, String> {
    // Plain (possibly BOM-prefixed) JSON.
    let plain_json = std::str::from_utf8(bytes).ok().map(|s| {
        let body = s.strip_prefix('\u{feff}').unwrap_or(s);
        body.trim_start().starts_with('{').then_some(body)
    });
    if let Some(Some(text)) = plain_json {
        let (root, bare_keys) = normalize_and_parse(text)?;
        return Ok(DecodedEs3 {
            root,
            encrypted: false,
            compressed: false,
            password: String::new(),
            bare_keys,
        });
    }

    // Plain GZip-compressed JSON (ES3 compression enabled without encryption).
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let raw = gzip_decompress(bytes)?;
        let text = String::from_utf8(raw)
            .map_err(|_| "Easy Save 3 gzip data is not UTF-8 JSON".to_string())?;
        let body = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let (root, bare_keys) = normalize_and_parse(body)?;
        return Ok(DecodedEs3 {
            root,
            encrypted: false,
            compressed: true,
            password: String::new(),
            bare_keys,
        });
    }

    // Encrypted ES3 (IV + AES-CBC). Try common Easy Save 3 passwords.
    let mut had_padding_match = false;
    for password in COMMON_PASSWORDS {
        let Some(plain) = decrypt_es3(bytes, password) else {
            continue;
        };
        had_padding_match = true;
        let (json_bytes, compressed) = if plain.starts_with(&[0x1f, 0x8b]) {
            match gzip_decompress(&plain) {
                Ok(v) => (v, true),
                Err(_) => continue,
            }
        } else {
            (plain, false)
        };
        let Ok(text) = std::str::from_utf8(&json_bytes) else {
            continue;
        };
        let body = text.strip_prefix('\u{feff}').unwrap_or(text);
        if !body.trim_start().starts_with('{') {
            continue;
        }
        match normalize_and_parse(body) {
            Ok((root, bare_keys)) => {
                return Ok(DecodedEs3 {
                    root,
                    encrypted: true,
                    compressed,
                    password: (*password).to_string(),
                    bare_keys,
                });
            }
            Err(_) => continue,
        }
    }
    if had_padding_match {
        Err("encrypted Easy Save 3 save: password not recognized (let Mima know the game's ES3 password if it is not a common default)".into())
    } else {
        Err("not a recognized Easy Save 3 save".into())
    }
}

/// True when bytes are a plaintext ES3 JSON document (used by content-based
/// detection when the caller has no `.es3` path hint).
pub fn looks_like_es3_bytes(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let body = text.strip_prefix('\u{feff}').unwrap_or(text).trim_start();
    if !body.starts_with('{') {
        return false;
    }
    body.contains("\":{\"__type\":") && body.contains("\"value\":")
}

/// Load and parse an Easy Save 3 file (plain, GZip-only, or AES-encrypted).
pub fn load_save(bytes: &[u8]) -> Result<LoadedSave, String> {
    let decoded = decode_file(bytes)?;
    let meta = Es3SaveMeta {
        original_bytes: bytes.to_vec(),
        encrypted: decoded.encrypted,
        compressed: decoded.compressed,
        password: decoded.password,
        bare_key_objects: decoded.bare_keys,
    };
    let format = SaveFormat::Es3(meta);
    let entries = crate::savefile::flatten_save_for_format(&decoded.root, &format);
    Ok(LoadedSave {
        root: decoded.root,
        entries,
        style: SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        },
        format,
    })
}

/// Serialize edited ES3 data back into its original encryption/compression
/// envelope. Unchanged saves return the original bytes exactly.
pub fn serialize(meta: &Es3SaveMeta, new_root: &Value) -> Result<Vec<u8>, String> {
    let decoded = decode_file(&meta.original_bytes)?;
    if &decoded.root == new_root {
        return Ok(meta.original_bytes.clone());
    }
    let json = serialize_es3_json(new_root, meta)?;
    let payload = if meta.compressed {
        gzip_compress(&json)?
    } else {
        json
    };
    if meta.encrypted {
        // Re-derive the password from the original load when possible; use the
        // password retained in metadata to match the original file.
        encrypt_es3(&payload, &meta.password)
    } else {
        Ok(payload)
    }
}

