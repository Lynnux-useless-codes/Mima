/// Rebuild an XP3 archive, replacing entry payloads named in `replacements`
/// and carrying every other entry through byte-for-byte.
fn rebuild_xp3(
    index: &Xp3Index,
    original: &[u8],
    replacements: &HashMap<String, Vec<u8>>,
    filtered: bool,
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(original.len() + 4096);
    let field = index.index_offset_field;
    if field < 8 || field > 0x20 {
        bail!("unsupported XP3 header layout");
    }
    // Fixed header prefix up to the index-offset field; zero-fill the field
    // for now and patch it after the data and index are written.
    let mut prefix = index.header_prefix.clone();
    if prefix.len() < field + 8 {
        prefix.resize(field + 8, 0);
    }
    prefix[field..field + 8].fill(0);
    out.extend_from_slice(&prefix);

    struct OutEntry {
        flags: u32,
        original_size: u64,
        stored_total: u64,
        name: String,
        segments: Vec<Xp3Segment>,
        adler: Option<u32>,
    }
    let mut out_entries = Vec::with_capacity(index.entries.len());
    let mut pending: Vec<(usize, Vec<u8>)> = Vec::new();

    for entry in &index.entries {
        if let Some(data) = replacements.get(&entry.name) {
            let encrypted = entry_is_encrypted(entry);
            let script_mode = if encrypted {
                let mut cursor = Cursor::new(original);
                read_entry_outer(&mut cursor, entry, filtered)
                    .ok()
                    .and_then(|outer| protected_script_mode(&outer))
            } else {
                None
            };
            let stored_plain = match script_mode {
                Some(mode) => encode_protected_script(data, mode)?,
                None => data.clone(),
            };
            let adler = adler32(&stored_plain);
            let mut stored = stored_plain.clone();
            if encrypted {
                let key = ((adler >> 3) & 0xff) as u8;
                for byte in &mut stored {
                    *byte ^= key;
                }
            }
            if filtered {
                let key = adler as u8;
                for byte in &mut stored {
                    *byte ^= key;
                }
            }
            let compressed = zlib_compress(&stored)?;
            let offset = out.len() as u64;
            let stored_len = compressed.len() as u64;
            out.extend_from_slice(&compressed);
            out_entries.push(OutEntry {
                flags: entry.info_flags,
                original_size: stored_plain.len() as u64,
                stored_total: stored_len,
                name: entry.name.clone(),
                segments: vec![Xp3Segment {
                    compressed: true,
                    offset,
                    original_size: stored_plain.len() as u64,
                    stored_size: stored_len,
                }],
                adler: Some(adler),
            });
        } else {
            let mut segments = Vec::with_capacity(entry.segments.len());
            for seg in &entry.segments {
                let start = seg.offset as usize;
                let end = start
                    .checked_add(seg.stored_size as usize)
                    .ok_or_else(|| anyhow!("bad XP3 segment offset"))?;
                if end > original.len() {
                    bail!("XP3 segment out of bounds while rebuilding");
                }
                let offset = out.len() as u64;
                out.extend_from_slice(&original[start..end]);
                segments.push(Xp3Segment { offset, ..seg.clone() });
            }
            out_entries.push(OutEntry {
                flags: entry.info_flags,
                original_size: entry.original_size,
                stored_total: entry.stored_total,
                name: entry.name.clone(),
                segments,
                adler: entry.adler,
            });
        }
    }
    let _ = &mut pending;

    let index_offset = out.len() as u64;
    // Build the uncompressed index (a sequence of File chunks).
    let mut idx = Vec::new();
    for entry in &out_entries {
        let mut body = Vec::new();
        let mut info = Vec::new();
        info.extend_from_slice(&entry.flags.to_le_bytes());
        info.extend_from_slice(&entry.original_size.to_le_bytes());
        info.extend_from_slice(&entry.stored_total.to_le_bytes());
        let units: Vec<u16> = entry.name.encode_utf16().collect();
        info.extend_from_slice(&(units.len() as u16).to_le_bytes());
        for unit in &units {
            info.extend_from_slice(&unit.to_le_bytes());
        }
        body.extend_from_slice(b"info");
        body.extend_from_slice(&(info.len() as u64).to_le_bytes());
        body.extend_from_slice(&info);

        let mut segm = Vec::new();
        for seg in &entry.segments {
            segm.extend_from_slice(&(if seg.compressed { 1u32 } else { 0u32 }).to_le_bytes());
            segm.extend_from_slice(&seg.offset.to_le_bytes());
            segm.extend_from_slice(&seg.original_size.to_le_bytes());
            segm.extend_from_slice(&seg.stored_size.to_le_bytes());
        }
        body.extend_from_slice(b"segm");
        body.extend_from_slice(&(segm.len() as u64).to_le_bytes());
        body.extend_from_slice(&segm);

        if let Some(adler) = entry.adler {
            body.extend_from_slice(b"adlr");
            body.extend_from_slice(&4u64.to_le_bytes());
            body.extend_from_slice(&adler.to_le_bytes());
        }

        idx.extend_from_slice(b"File");
        idx.extend_from_slice(&(body.len() as u64).to_le_bytes());
        idx.extend_from_slice(&body);
    }
    let compressed_index = zlib_compress(&idx)?;
    out.push(1u8);
    out.extend_from_slice(&(compressed_index.len() as u64).to_le_bytes());
    out.extend_from_slice(&(idx.len() as u64).to_le_bytes());
    out.extend_from_slice(&compressed_index);
    if out.len() < field + 8 {
        bail!("internal error writing XP3 index offset");
    }
    out[field..field + 8].copy_from_slice(&index_offset.to_le_bytes());
    Ok(out)
}

// ─── Text encoding helpers ───────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    ShiftJis,
}

pub(crate) fn decode_script(bytes: &[u8]) -> (String, ScriptEncoding, Vec<u8>) {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return (
            String::from_utf8_lossy(&bytes[3..]).into_owned(),
            ScriptEncoding::Utf8Bom,
            bytes[..3].to_vec(),
        );
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        return (
            String::from_utf16_lossy(&units),
            ScriptEncoding::Utf16Le,
            bytes[..2].to_vec(),
        );
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
            .collect();
        return (
            String::from_utf16_lossy(&units),
            ScriptEncoding::Utf16Be,
            bytes[..2].to_vec(),
        );
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return (text.to_string(), ScriptEncoding::Utf8, Vec::new());
    }
    let (text, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    (text.into_owned(), ScriptEncoding::ShiftJis, Vec::new())
}

pub(crate) fn encode_script(text: &str, encoding: ScriptEncoding, bom: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    match encoding {
        ScriptEncoding::Utf8 | ScriptEncoding::Utf8Bom => {
            out.extend_from_slice(bom);
            out.extend_from_slice(text.as_bytes());
        }
        ScriptEncoding::Utf16Le => {
            out.extend_from_slice(bom);
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
        }
        ScriptEncoding::Utf16Be => {
            out.extend_from_slice(bom);
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
        }
        ScriptEncoding::ShiftJis => {
            for ch in text.chars() {
                let mut buf = [0u8; 4];
                let s = ch.encode_utf8(&mut buf);
                let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(s);
                if !had_errors {
                    out.extend_from_slice(&encoded);
                    continue;
                }
                // Common typographic characters produced by translators that
                // CP932 cannot encode: fall back to ASCII equivalents.
                let mapped: &str = match ch {
                    '\u{2018}' | '\u{2019}' => "'",
                    '\u{201C}' | '\u{201D}' => "\"",
                    '\u{2013}' | '\u{2014}' | '\u{2212}' => "-",
                    '\u{2026}' => "...",
                    '\u{00A0}' | '\u{3000}' => " ",
                    _ => {
                        out.push(b'?');
                        continue;
                    }
                };
                let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(mapped);
                if had_errors {
                    out.push(b'?');
                } else {
                    out.extend_from_slice(&encoded);
                }
            }
        }
    }
    out
}

// ─── KAG parsing ─────────────────────────────────────────────────────────

pub(crate) fn has_japanese_letters(text: &str) -> bool {
    text.chars().any(|c| {
        let o = c as u32;
        (0x3041..=0x3096).contains(&o) // hiragana
            || (0x30A1..=0x30FA).contains(&o) // katakana
            || (0x3400..=0x9FFF).contains(&o) // CJK
            || (0xF900..=0xFAFF).contains(&o)
            || (0xFF66..=0xFF9D).contains(&o) // half-width katakana
            || o == 0x3005
            || o == 0x3006
    })
}

/// True when a KAG message string has Japanese outside `[...]` tags; Japanese
/// attribute values inside tags (like character identifiers) do not count.
pub(crate) fn has_visible_japanese(text: &str) -> bool {
    let mut pos = 0usize;
    while pos < text.len() {
        let ch = text[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(text, pos) {
                pos = end;
                continue;
            }
        }
        if has_japanese_letters(&text[pos..pos + ch.len_utf8()]) {
            return true;
        }
        pos += ch.len_utf8();
    }
    false
}

pub(crate) fn is_script_boundary(trimmed: &str, name: &str) -> bool {
    if trimmed.starts_with('@') {
        let rest = &trimmed[1..];
        rest == name || rest.starts_with(&format!("{name} "))
            || rest.starts_with(&format!("{name}\t"))
    } else if trimmed.starts_with('[') {
        trimmed[1..].starts_with(name)
            && trimmed[1 + name.len()..]
                .chars()
                .next()
                .map(|c| c == ']' || c.is_whitespace())
                .unwrap_or(true)
    } else {
        false
    }
}

/// Byte offset just after the `]` that closes the tag starting at `start`.
pub(crate) fn tag_end(line: &str, start: usize) -> Option<usize> {
    if !line[start..].starts_with('[') {
        return None;
    }
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (rel, ch) in line[start + 1..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && quote.is_some() {
            escaped = true;
            continue;
        }
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                }
            }
            None => {
                if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                } else if ch == ']' {
                    return Some(start + 1 + rel + ch.len_utf8());
                }
            }
        }
    }
    None
}

/// Tags that draw text themselves: they belong to the message even when
/// they are the first thing on a line.
pub(crate) fn is_inline_text_tag(tag: &str) -> bool {
    let name = tag
        .strip_prefix('[')
        .unwrap_or(tag)
        .split(|c: char| c.is_whitespace() || c == ']')
        .next()
        .unwrap_or("");
    matches!(name, "ruby_c" | "ruby" | "emb" | "ch")
}

