//! KiriKiri support: read and rewrite `.ks` scenario scripts stored in XP3
//! archives (or loose), extract KAG dialogue/UI strings, and apply
//! translations back into the archives byte-for-byte with backup/undo.
//!
//! Only text scripts are touched. Image entries in an XP3 archive are copied
//! through unchanged; no image translation is attempted here.

use crate::model::{GameString, Origin, StringTable};
use anyhow::{anyhow, bail, Context, Result};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const XP3_MAGIC: &[u8] = b"XP3\r\n \n\x1a\x8b\x67\x01";
const XP3_HEADER_MIN: u64 = 0x28;
const XP3_SEGMENT_SIZE: usize = 28;

#[derive(Debug, Clone)]
struct Xp3Segment {
    compressed: bool,
    offset: u64,
    original_size: u64,
    stored_size: u64,
}

#[derive(Debug, Clone)]
struct Xp3Entry {
    info_flags: u32,
    original_size: u64,
    stored_total: u64,
    name: String,
    segments: Vec<Xp3Segment>,
    adler: Option<u32>,
}

struct Xp3Index {
    header_prefix: Vec<u8>,
    index_offset_field: usize,
    entries: Vec<Xp3Entry>,
}

// ─── XP3 reader / writer ─────────────────────────────────────────────────

fn parse_xp3<R: Read + Seek>(reader: &mut R, len: u64) -> Result<Xp3Index> {
    if len < XP3_HEADER_MIN {
        bail!("XP3 file is too small");
    }
    let mut head = [0u8; 0x28];
    reader.seek(SeekFrom::Start(0))?;
    reader.read_exact(&mut head)?;
    if &head[..XP3_MAGIC.len()] != XP3_MAGIC {
        bail!("not an XP3 archive");
    }
    let mut last_err = None;
    // Normal KiriKiri archives store the index offset at 0x20. Older or
    // unusual writers may put it right after the 11-byte signature; try both.
    for field in [0x20usize, 0x0b, 0x13] {
        if field + 8 > head.len() {
            continue;
        }
        let offset = u64::from_le_bytes(head[field..field + 8].try_into().unwrap());
        if offset < XP3_HEADER_MIN || offset >= len {
            continue;
        }
        match read_xp3_index(reader, len, offset) {
            Ok(entries) => {
                let prefix_len = field.min(32);
                let mut header_prefix = head[..prefix_len].to_vec();
                if field < 32 {
                    header_prefix.resize(32, 0);
                }
                return Ok(Xp3Index {
                    header_prefix,
                    index_offset_field: field,
                    entries,
                });
            }
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow!("could not locate XP3 index")))
}

fn read_xp3_index<R: Read + Seek>(
    reader: &mut R,
    len: u64,
    index_offset: u64,
) -> Result<Vec<Xp3Entry>> {
    reader.seek(SeekFrom::Start(index_offset))?;
    let mut prefix = [0u8; 17];
    reader.read_exact(&mut prefix[..9])?;
    let flag = prefix[0];
    let stored_size = u64::from_le_bytes(prefix[1..9].try_into().unwrap());
    if stored_size > 256 * 1024 * 1024 {
        bail!("XP3 index is unreasonably large");
    }

    // Uncompressed indexes have a 9-byte header (flag + size followed
    // immediately by the index chunks). Compressed indexes store both the
    // compressed and uncompressed sizes in a 17-byte header.
    if flag == 0 {
        let end = index_offset
            .checked_add(9)
            .and_then(|x| x.checked_add(stored_size))
            .ok_or_else(|| anyhow!("XP3 index size is out of range"))?;
        if end > len {
            bail!("XP3 index size is out of range");
        }
        let mut payload = vec![0u8; stored_size as usize];
        reader.read_exact(&mut payload)?;
        return parse_xp3_index_bytes(&payload);
    }

    reader.read_exact(&mut prefix[9..17])?;
    let uncompressed_size = u64::from_le_bytes(prefix[9..17].try_into().unwrap());
    let end = index_offset
        .checked_add(17)
        .and_then(|x| x.checked_add(stored_size))
        .ok_or_else(|| anyhow!("XP3 index size is out of range"))?;
    if end > len {
        bail!("XP3 index size is out of range");
    }
    if flag != 1 {
        bail!("unsupported XP3 index compression flag");
    }
    let mut payload = vec![0u8; stored_size as usize];
    reader.read_exact(&mut payload)?;
    let mut decoder = ZlibDecoder::new(&payload[..]);
    let mut index = Vec::new();
    decoder
        .read_to_end(&mut index)
        .context("decompressing XP3 index")?;
    if uncompressed_size != 0 && index.len() as u64 != uncompressed_size {
        bail!("XP3 index size mismatch");
    }
    parse_xp3_index_bytes(&index)
}

fn parse_xp3_index_bytes(index: &[u8]) -> Result<Vec<Xp3Entry>> {
    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos + 12 <= index.len() {
        let typ = &index[pos..pos + 4];
        let size = u64::from_le_bytes(index[pos + 4..pos + 12].try_into().unwrap()) as usize;
        let start = pos + 12;
        let end = start.checked_add(size).ok_or_else(|| anyhow!("bad chunk size"))?;
        if end > index.len() {
            bail!("truncated XP3 index chunk");
        }
        if typ == b"File" {
            if let Ok(entry) = parse_file_chunk(&index[start..end]) {
                entries.push(entry);
            }
        }
        pos = end;
    }
    if entries.is_empty() {
        bail!("XP3 index has no file entries");
    }
    Ok(entries)
}

fn parse_file_chunk(data: &[u8]) -> Result<Xp3Entry> {
    let mut pos = 0usize;
    let mut info: Option<(u32, u64, u64, String)> = None;
    let mut segments = Vec::new();
    let mut adler = None;
    while pos + 12 <= data.len() {
        let typ = &data[pos..pos + 4];
        let size = u64::from_le_bytes(data[pos + 4..pos + 12].try_into().unwrap()) as usize;
        let start = pos + 12;
        let end = start.checked_add(size).ok_or_else(|| anyhow!("bad subchunk size"))?;
        if end > data.len() {
            bail!("truncated XP3 file entry");
        }
        let chunk = &data[start..end];
        match typ {
            b"info" => {
                if chunk.len() < 22 {
                    bail!("short XP3 info chunk");
                }
                let flags = u32::from_le_bytes(chunk[0..4].try_into().unwrap());
                let original_size = u64::from_le_bytes(chunk[4..12].try_into().unwrap());
                let stored_total = u64::from_le_bytes(chunk[12..20].try_into().unwrap());
                let name_len = u16::from_le_bytes(chunk[20..22].try_into().unwrap()) as usize;
                let name_end = 22 + name_len * 2;
                if name_end > chunk.len() {
                    bail!("truncated XP3 file name");
                }
                let units: Vec<u16> = chunk[22..name_end]
                    .chunks_exact(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .collect();
                let name = String::from_utf16_lossy(&units);
                info = Some((flags, original_size, stored_total, name));
            }
            b"segm" => {
                if chunk.len() % XP3_SEGMENT_SIZE != 0 {
                    bail!("malformed XP3 segment table");
                }
                segments.clear();
                for record in chunk.chunks_exact(XP3_SEGMENT_SIZE) {
                    let compressed_flag = u32::from_le_bytes(record[0..4].try_into().unwrap());
                    let offset = u64::from_le_bytes(record[4..12].try_into().unwrap());
                    let original_size = u64::from_le_bytes(record[12..20].try_into().unwrap());
                    let stored_size = u64::from_le_bytes(record[20..28].try_into().unwrap());
                    segments.push(Xp3Segment {
                        compressed: compressed_flag != 0,
                        offset,
                        original_size,
                        stored_size,
                    });
                }
            }
            b"adlr" => {
                if chunk.len() >= 4 {
                    adler = Some(u32::from_le_bytes(chunk[0..4].try_into().unwrap()));
                }
            }
            _ => {}
        }
        pos = end;
    }
    let (info_flags, original_size, stored_total, name) =
        info.ok_or_else(|| anyhow!("XP3 file entry has no info chunk"))?;
    Ok(Xp3Entry {
        info_flags,
        original_size,
        stored_total,
        name,
        segments,
        adler,
    })
}

fn read_entry_data<R: Read + Seek>(
    reader: &mut R,
    entry: &Xp3Entry,
    filtered: bool,
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(entry.original_size.min(64 * 1024 * 1024) as usize);
    for seg in &entry.segments {
        reader.seek(SeekFrom::Start(seg.offset))?;
        let mut raw = vec![0u8; seg.stored_size as usize];
        reader.read_exact(&mut raw)?;
        if seg.compressed {
            let mut decoder = ZlibDecoder::new(&raw[..]);
            let mut part = Vec::new();
            decoder.read_to_end(&mut part)?;
            out.extend_from_slice(&part);
        } else {
            out.extend_from_slice(&raw);
        }
    }
    if filtered {
        // Games shipping xp3dec.tpm register an extraction filter that XORs
        // every decompressed byte with the low byte of the entry's Adler-32.
        let key = entry
            .adler
            .ok_or_else(|| anyhow!("XP3 entry has no adler32: {}", entry.name))?
            as u8;
        for byte in &mut out {
            *byte ^= key;
        }
    }
    Ok(out)
}

fn adler32(data: &[u8]) -> u32 {
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn zlib_compress(data: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}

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
            let adler = adler32(data);
            let compressed = if filtered {
                let key = adler as u8;
                let encrypted: Vec<u8> = data.iter().map(|b| b ^ key).collect();
                zlib_compress(&encrypted)?
            } else {
                zlib_compress(data)?
            };
            let offset = out.len() as u64;
            let stored = compressed.len() as u64;
            out.extend_from_slice(&compressed);
            out_entries.push(OutEntry {
                flags: entry.info_flags,
                original_size: data.len() as u64,
                stored_total: stored,
                name: entry.name.clone(),
                segments: vec![Xp3Segment {
                    compressed: true,
                    offset,
                    original_size: data.len() as u64,
                    stored_size: stored,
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
enum ScriptEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    ShiftJis,
}

fn decode_script(bytes: &[u8]) -> (String, ScriptEncoding, Vec<u8>) {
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

fn encode_script(text: &str, encoding: ScriptEncoding, bom: &[u8]) -> Vec<u8> {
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

fn has_japanese_letters(text: &str) -> bool {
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
fn has_visible_japanese(text: &str) -> bool {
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

fn is_script_boundary(trimmed: &str, name: &str) -> bool {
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
fn tag_end(line: &str, start: usize) -> Option<usize> {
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
fn is_inline_text_tag(tag: &str) -> bool {
    let name = tag
        .strip_prefix('[')
        .unwrap_or(tag)
        .split(|c: char| c.is_whitespace() || c == ']')
        .next()
        .unwrap_or("");
    matches!(name, "ruby_c" | "ruby" | "emb" | "ch")
}

/// Byte offset of the first visible message character on a KAG line, after
/// leading tags and indentation.
fn message_start(line: &str) -> Option<usize> {
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next()?;
        if ch.is_whitespace() {
            pos += ch.len_utf8();
            continue;
        }
        if ch == '[' {
            if let Some(end) = tag_end(line, pos) {
                if is_inline_text_tag(&line[pos..end]) {
                    return Some(pos);
                }
                pos = end;
                continue;
            }
            return Some(pos);
        }
        return Some(pos);
    }
    None
}

fn parse_attr_string(tag: &str, key: &str) -> Option<String> {
    let attr = parse_tag_attrs(tag).into_iter().find(|a| a.name == key)?;
    Some(attr.value)
}

#[derive(Debug, Clone)]
struct TagAttr {
    name: String,
    value: String,
    value_start: usize,
    value_end: usize,
    quote: char,
    literal: bool,
}

/// Lightweight KAG tag attribute parser. `tag` includes the outer brackets.
fn parse_tag_attrs(tag: &str) -> Vec<TagAttr> {
    let mut out = Vec::new();
    if tag.len() < 2 || !tag.starts_with('[') || !tag.ends_with(']') {
        return out;
    }
    let inner = &tag[1..tag.len() - 1];
    let base = 1usize;
    let mut pos = 0usize;
    // Skip tag name.
    while pos < inner.len() {
        let ch = inner[pos..].chars().next().unwrap();
        if ch.is_whitespace() {
            break;
        }
        pos += ch.len_utf8();
    }
    while pos < inner.len() {
        // Skip whitespace
        while pos < inner.len() {
            let ch = inner[pos..].chars().next().unwrap();
            if ch.is_whitespace() {
                pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if pos >= inner.len() {
            break;
        }
        let name_start = pos;
        while pos < inner.len() {
            let ch = inner[pos..].chars().next().unwrap();
            if ch.is_whitespace() || ch == '=' {
                break;
            }
            pos += ch.len_utf8();
        }
        let name = inner[name_start..pos].to_string();
        if name.is_empty() {
            pos += inner[pos..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            continue;
        }
        // Skip whitespace before '='
        while pos < inner.len() {
            let ch = inner[pos..].chars().next().unwrap();
            if ch.is_whitespace() {
                pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if pos >= inner.len() || !inner[pos..].starts_with('=') {
            // Flag attribute without value.
            continue;
        }
        pos += 1;
        while pos < inner.len() {
            let ch = inner[pos..].chars().next().unwrap();
            if ch.is_whitespace() {
                pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if pos >= inner.len() {
            break;
        }
        let first = inner[pos..].chars().next().unwrap();
        if first == '"' || first == '\'' {
            let quote = first;
            let value_start = pos + 1;
            let mut scan = value_start;
            let mut escaped = false;
            let mut end = inner.len();
            while scan < inner.len() {
                let ch = inner[scan..].chars().next().unwrap();
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == quote {
                    end = scan;
                    scan += ch.len_utf8();
                    break;
                }
                scan += ch.len_utf8();
            }
            let raw = &inner[value_start..end.min(inner.len())];
            let value = unescape_kag(raw, quote);
            out.push(TagAttr {
                name,
                value,
                value_start: base + value_start,
                value_end: base + end.min(inner.len()),
                quote,
                literal: true,
            });
            pos = scan;
        } else {
            let value_start = pos;
            while pos < inner.len() {
                let ch = inner[pos..].chars().next().unwrap();
                if ch.is_whitespace() {
                    break;
                }
                pos += ch.len_utf8();
            }
            let raw = &inner[value_start..pos];
            out.push(TagAttr {
                name,
                value: raw.to_string(),
                value_start: base + value_start,
                value_end: base + pos,
                quote: '\0',
                literal: false,
            });
        }
    }
    out
}

fn unescape_kag(raw: &str, quote: char) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(next) => out.push(next),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    let _ = quote;
    out
}

/// Replace `[ruby_c t="..." r="..."]` inline ruby tags with their base text.
/// Japanese phonetic readings are meaningless in a translated script; the
/// base text is still translated normally.
fn expand_ruby_c(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    while pos < text.len() {
        let ch = text[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(text, pos) {
                let tag = &text[pos..end];
                let is_ruby = tag
                    .strip_prefix('[')
                    .map(|s| s.starts_with("ruby_c") && s[6..].chars().next().map(|c| c.is_whitespace() || c == ']').unwrap_or(true))
                    .unwrap_or(false);
                if is_ruby {
                    if let Some(base) = parse_attr_string(tag, "t") {
                        out.push_str(&base);
                    } else {
                        out.push_str(tag);
                    }
                } else {
                    out.push_str(tag);
                }
                pos = end;
                continue;
            }
        }
        out.push(ch);
        pos += ch.len_utf8();
    }
    out
}

/// Repair KAG `[...]` tags in a translation so they match the source exactly.
/// Models sometimes translate tag-like tokens (`[ハート]` -> `[Heart]`), drop
/// them, or wrap prose in brackets; KiriKiri treats any `[...]` as a tag and
/// aborts if a macro is missing. Exact matched tags keep their place; unmatched
/// translated tags are rewritten to the missing source tags (or removed), and
/// remaining source tags are inserted before the next matched tag.
pub fn repair_kag_tags(source: &str, translation: &str) -> (String, bool) {
    let src_tags: Vec<String> = scan_tags_with_spans(source)
        .into_iter()
        .map(|(_, _, text)| text)
        .collect();
    if src_tags.is_empty() {
        return (translation.to_string(), false);
    }
    let tr_tags = scan_tags_with_spans(translation);
    if src_tags.len() == tr_tags.len()
        && src_tags
            .iter()
            .zip(tr_tags.iter())
            .all(|(a, b)| a == &b.2)
    {
        return (translation.to_string(), false);
    }
    let n = src_tags.len();
    let m = tr_tags.len();
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if src_tags[i] == tr_tags[j].2 {
                1 + dp[i + 1][j + 1]
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut matches = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if src_tags[i] == tr_tags[j].2 {
            matches.push((i, j));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }

    let mut out = String::with_capacity(translation.len() + src_tags.len() * 8);
    let mut t_cursor = 0usize;
    let mut t_idx = 0usize;
    let mut s_idx = 0usize;
    for (si, tj) in matches.iter().copied().chain(std::iter::once((n, m))) {
        let region_end = if tj < m {
            tr_tags[tj].0
        } else {
            translation.len()
        };
        let missing: Vec<&str> = src_tags[s_idx..si].iter().map(|s| s.as_str()).collect();
        let mut mi = 0usize;
        for (ek, (estart, eend, _)) in tr_tags.iter().enumerate().take(tj).skip(t_idx) {
            let _ = ek;
            out.push_str(&translation[t_cursor..*estart]);
            if mi < missing.len() {
                out.push_str(missing[mi]);
                mi += 1;
            }
            t_cursor = *eend;
        }
        out.push_str(&translation[t_cursor..region_end]);
        t_cursor = region_end;
        while mi < missing.len() {
            out.push_str(missing[mi]);
            mi += 1;
        }
        if tj < m {
            out.push_str(&src_tags[si]);
            t_cursor = tr_tags[tj].1;
            t_idx = tj + 1;
            s_idx = si + 1;
        }
    }
    let changed = out != translation;
    (out, changed)
}

fn scan_tags_with_spans(s: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < s.len() {
        let ch = s[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(s, pos) {
                out.push((pos, end, s[pos..end].to_string()));
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    out
}

/// Exact `[...]` control tags in a KAG message string, used as guard keep
/// tokens so translation cannot drop tags like `[pcms]`, `[r]`, `[emb ...]`.
pub fn keep_tokens(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < source.len() {
        let ch = source[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(source, pos) {
                out.push(source[pos..end].to_string());
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    out
}

fn make_keep(source: &str) -> Vec<String> {
    keep_tokens(source)
}

fn push_string(strings: &mut Vec<GameString>, key: String, source: String) {
    if source.trim().is_empty() || source.len() < 2 {
        return;
    }
    let keep = make_keep(&source);
    strings.push(GameString {
        key,
        source,
        translation: None,
        origin: Origin::None,
        keep,
        problems: Vec::new(),
    });
}

/// Extract message lines and literal `text=` UI attributes from one `.ks`.
fn extract_ks_text(label: &str, text: &str, out: &mut Vec<GameString>) {
    let mut in_script = false;
    for (line_idx, piece) in text.split('\n').enumerate() {
        let line = piece.strip_suffix('\r').unwrap_or(piece);
        let trimmed = line.trim_start();
        if !in_script {
            if is_script_boundary(trimmed, "iscript") {
                in_script = true;
                continue;
            }
        } else {
            if is_script_boundary(trimmed, "endscript") {
                in_script = false;
            }
            continue;
        }
        if trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with('*')
            || trimmed.starts_with("//")
        {
            continue;
        }
        if trimmed.starts_with('@') {
            // Single-line KAG command; no display text on these in the game,
            // but still harvest text attributes if any.
            extract_text_attrs(label, line_idx, line, out);
            continue;
        }

        // Harvest literal `text=` attributes from all tags on the line.
        extract_text_attrs(label, line_idx, line, out);

        let Some(start) = message_start(line) else {
            continue;
        };
        let suffix = &line[start..];
        let source = expand_ruby_c(suffix);
        if !has_visible_japanese(&source) {
            continue;
        }
        push_string(out, format!("{label}#L{line_idx}"), source);
    }
}

/// One quoted string literal inside a TJS expression.
#[derive(Debug, Clone)]
struct TjsLiteral {
    start: usize,
    content_start: usize,
    content_end: usize,
    quote: char,
    value: String,
}

fn scan_tjs_literals(s: &str) -> Vec<TjsLiteral> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < s.len() {
        let ch = s[pos..].chars().next().unwrap();
        if ch == '\'' || ch == '"' {
            let quote = ch;
            let start = pos;
            let content_start = pos + 1;
            let mut scan = content_start;
            let mut value = String::new();
            let mut closed = false;
            while scan < s.len() {
                let c = s[scan..].chars().next().unwrap();
                if c == '\\' {
                    scan += 1;
                    if scan < s.len() {
                        let next = s[scan..].chars().next().unwrap();
                        match next {
                            'n' => value.push('\n'),
                            'r' => value.push('\r'),
                            't' => value.push('\t'),
                            other => value.push(other),
                        }
                        scan += next.len_utf8();
                    }
                    continue;
                }
                if c == quote {
                    let content_end = scan;
                    scan += c.len_utf8();
                    out.push(TjsLiteral {
                        start,
                        content_start,
                        content_end,
                        quote,
                        value,
                    });
                    pos = scan;
                    closed = true;
                    break;
                }
                value.push(c);
                scan += c.len_utf8();
            }
            if closed {
                continue;
            }
            break;
        }
        pos += ch.len_utf8();
    }
    out
}

fn eval_lhs(exp: &str, lit_start: usize) -> Option<String> {
    let before = exp[..lit_start].trim_end();
    let without_eq = before.strip_suffix('=')?;
    if without_eq.ends_with(['=', '!', '<', '>']) {
        return None;
    }
    let lhs = without_eq
        .rsplit(|c: char| matches!(c, ',' | ';' | '(' | '\n'))
        .next()
        .unwrap_or("")
        .trim();
    if lhs.is_empty() || lhs.contains(char::is_whitespace) {
        return None;
    }
    if !lhs
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '.' || !c.is_ascii())
    {
        return None;
    }
    Some(lhs.to_string())
}

fn is_visible_eval_lhs(lhs: &str) -> bool {
    let var = lhs.rsplit('.').next().unwrap_or(lhs).to_ascii_lowercase();
    for bad in [
        "image", "font", "storage", "file", "path", "ogg", "bgm", "voice", "movie", "graph",
        "sound", "bgv", "se_", "bgs",
    ] {
        if var.contains(bad) {
            return false;
        }
    }
    ["name", "text", "message", "caption", "label", "title", "dialog"]
        .iter()
        .any(|key| var.contains(key))
}

/// Harvest KAG `[tag text="..."]` attributes and `[eval exp="var = '...'"]`
/// string assignments that hold user-visible text (character names, confirm
/// dialogs, etc.). Slot keys identify the tag/attribute/literal ordinal so
/// the applier can rewrite them without touching surrounding code.
fn extract_text_attrs(label: &str, line_idx: usize, line: &str, out: &mut Vec<GameString>) {
    let mut ordinal = 0usize;
    let mut tag_ordinal = 0usize;
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(line, pos) {
                let tag = &line[pos..end];
                let attrs = parse_tag_attrs(tag);
                if let Some(tag_name) = tag
                    .strip_prefix('[')
                    .and_then(|s| s.split(|c: char| c.is_whitespace() || c == ']').next())
                {
                    if tag_name == "eval" {
                        if let Some(exp) = attrs
                            .iter()
                            .find(|a| a.name == "exp" && a.literal)
                            .map(|a| a.value.clone())
                        {
                            for (lit_idx, lit) in
                                scan_tjs_literals(&exp).into_iter().enumerate()
                            {
                                if !has_japanese_letters(&lit.value)
                                    || lit.value.trim().is_empty()
                                {
                                    continue;
                                }
                                let Some(lhs) = eval_lhs(&exp, lit.start) else {
                                    continue;
                                };
                                if !is_visible_eval_lhs(&lhs) {
                                    continue;
                                }
                                let value = lit
                                    .value
                                    .replace("\r\n", " ")
                                    .replace('\n', " ")
                                    .replace('\r', " ");
                                push_string(
                                    out,
                                    format!(
                                        "{label}#L{line_idx}:expr:{tag_ordinal}:{lit_idx}"
                                    ),
                                    value,
                                );
                            }
                        }
                    }
                }
                for attr in attrs {
                    if attr.name == "text" && attr.literal {
                        let this_ordinal = ordinal;
                        ordinal += 1;
                        let value = attr.value;
                        if has_japanese_letters(&value) && !value.trim().is_empty() {
                            let value = value
                                .replace("\r\n", " ")
                                .replace('\n', " ")
                                .replace('\r', " ");
                            push_string(
                                out,
                                format!("{label}#L{line_idx}:text:{this_ordinal}"),
                                value,
                            );
                        }
                    }
                }
                tag_ordinal += 1;
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
}

// ─── Public extraction ───────────────────────────────────────────────────

fn xp3_filter_enabled(root: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    entries.flatten().any(|e| {
        e.file_type().map(|t| t.is_file()).unwrap_or(false)
            && e.file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("xp3dec.tpm")
    })
}

fn collect_archives(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .map(|x| x.eq_ignore_ascii_case("xp3"))
                    .unwrap_or(false)
        })
        .collect();
    out.sort();
    out
}

fn collect_loose_ks(root: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                walk(root, &path, out);
            } else if path
                .extension()
                .map(|x| x.eq_ignore_ascii_case("ks"))
                .unwrap_or(false)
            {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

/// Extract translatable KAG strings from all `.ks` scripts in XP3 archives
/// and loose `.ks` files under `root`.
pub fn extract_kirikiri(root: &Path) -> Result<StringTable> {
    let mut strings = Vec::new();
    let filtered = xp3_filter_enabled(root);

    for archive_path in collect_archives(root) {
        let Ok(mut file) = File::open(&archive_path) else {
            continue;
        };
        let Ok(len) = file.metadata().map(|m| m.len()) else {
            continue;
        };
        let Ok(index) = parse_xp3(&mut file, len) else {
            // Non-KiriKiri or encrypted archive: ignore rather than failing
            // extraction of the whole game.
            continue;
        };
        let archive_name = archive_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let has_scripts = index.entries.iter().any(|e| {
            e.name
                .to_ascii_lowercase()
                .ends_with(".ks")
        });
        if !has_scripts {
            continue;
        }
        for entry in &index.entries {
            if !entry.name.to_ascii_lowercase().ends_with(".ks") {
                continue;
            }
            let Ok(bytes) = read_entry_data(&mut file, entry, filtered) else {
                continue;
            };
            let (text, _, _) = decode_script(&bytes);
            let label = format!("{archive_name}/{}", entry.name);
            extract_ks_text(&label, &text, &mut strings);
        }
    }

    for path in collect_loose_ks(root) {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let (text, _, _) = decode_script(&bytes);
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        extract_ks_text(&rel, &text, &mut strings);
    }

    Ok(StringTable {
        game_name: root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        engine: "KiriKiri".into(),
        language: "ja".into(),
        strings,
    })
}

// ─── Apply / rewrite ─────────────────────────────────────────────────────

#[derive(Default, Clone, Debug)]
struct LineUpdate {
    whole: Option<String>,
    attrs: BTreeMap<usize, String>,
    exprs: BTreeMap<(usize, usize), String>,
}

#[derive(Clone, Copy, Debug)]
enum Slot {
    Whole,
    TextAttr(usize),
    EvalStr(usize, usize),
}

fn split_label(label: &str) -> Option<(&str, &str)> {
    let lower = label.to_ascii_lowercase();
    let idx = lower.find(".xp3/")?;
    let cut = idx + 4;
    Some((&label[..cut], &label[cut + 1..]))
}

fn parse_slot(rest: &str) -> Option<(usize, Slot)> {
    let tail = rest.strip_prefix('L')?;
    if let Some((line, attr)) = tail.split_once(":text:") {
        let line: usize = line.parse().ok()?;
        let attr: usize = attr.parse().ok()?;
        return Some((line, Slot::TextAttr(attr)));
    }
    if let Some((line, expr)) = tail.split_once(":expr:") {
        let (tag, lit) = expr.split_once(':')?;
        return Some((
            line.parse().ok()?,
            Slot::EvalStr(tag.parse().ok()?, lit.parse().ok()?),
        ));
    }
    let line: usize = tail.parse().ok()?;
    Some((line, Slot::Whole))
}

fn sanitize_line_translation(text: &str) -> String {
    text.replace("\r\n", "[r]")
        .replace('\n', "[r]")
        .replace('\r', "[r]")
}

fn sanitize_attr_translation(text: &str, quote: char) -> String {
    let mut out = text
        .replace("\r\n", " ")
        .replace('\n', " ")
        .replace('\r', " ");
    if quote == '"' {
        out = out.replace('"', "'");
    } else if quote == '\'' {
        out = out.replace('\'', "\"");
    }
    out
}

fn sanitize_expr_translation(text: &str, quote: char) -> String {
    let out = text
        .replace("\r\n", " ")
        .replace('\n', " ")
        .replace('\r', " ");
    if quote == '\'' {
        out.replace('\'', "\u{2019}")
    } else {
        out.replace('"', "\u{201D}")
    }
}

/// Replace the `lit_ordinal`-th quoted string literal inside the
/// `tag_ordinal`-th `[eval ...]` tag on a line.
fn replace_eval_string(
    line: &str,
    tag_ordinal: usize,
    lit_ordinal: usize,
    replacement: &str,
) -> Option<String> {
    let mut ordinal = 0usize;
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(line, pos) {
                let tag = &line[pos..end];
                if ordinal == tag_ordinal {
                    let attrs = parse_tag_attrs(tag);
                    let exp_attr = attrs
                        .iter()
                        .find(|a| a.name == "exp" && a.literal)?;
                    let raw_inner = tag.get(exp_attr.value_start..exp_attr.value_end)?;
                    let literals = scan_tjs_literals(raw_inner);
                    let lit = literals.get(lit_ordinal)?;
                    let safe = sanitize_expr_translation(replacement, lit.quote);
                    let mut new_inner = String::with_capacity(raw_inner.len() + safe.len());
                    new_inner.push_str(&raw_inner[..lit.content_start]);
                    new_inner.push_str(&safe);
                    new_inner.push_str(&raw_inner[lit.content_end..]);
                    let mut new_tag = String::with_capacity(tag.len() + safe.len());
                    new_tag.push_str(&tag[..exp_attr.value_start]);
                    new_tag.push_str(&new_inner);
                    new_tag.push_str(&tag[exp_attr.value_end..]);
                    let mut out = String::with_capacity(line.len() + safe.len());
                    out.push_str(&line[..pos]);
                    out.push_str(&new_tag);
                    out.push_str(&line[end..]);
                    return Some(out);
                }
                ordinal += 1;
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    None
}

fn replace_attr(line: &str, ordinal: usize, replacement: &str) -> Option<String> {
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = tag_end(line, pos) {
                let tag = &line[pos..end];
                for attr in parse_tag_attrs(tag) {
                    if attr.name == "text" && attr.literal {
                        if count == ordinal {
                            let safe = sanitize_attr_translation(replacement, attr.quote);
                            let mut out = String::with_capacity(line.len() + safe.len());
                            out.push_str(&line[..pos + attr.value_start]);
                            out.push_str(&safe);
                            out.push_str(&line[pos + attr.value_end..]);
                            return Some(out);
                        }
                        count += 1;
                    }
                }
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    None
}

fn split_line_piece(piece: &str) -> (&str, &str) {
    if let Some(s) = piece.strip_suffix("\r\n") {
        (s, "\r\n")
    } else if let Some(s) = piece.strip_suffix('\n') {
        (s, "\n")
    } else if let Some(s) = piece.strip_suffix('\r') {
        (s, "\r")
    } else {
        (piece, "")
    }
}

fn apply_line_updates(bytes: &[u8], updates: &BTreeMap<usize, LineUpdate>) -> Result<Vec<u8>> {
    let (text, encoding, bom) = decode_script(bytes);
    let pieces: Vec<&str> = text.split_inclusive('\n').collect();
    if pieces.is_empty() {
        return Ok(bytes.to_vec());
    }
    let mut out_text = String::with_capacity(text.len() + 1024);
    let mut changed = false;
    for (idx, piece) in pieces.iter().enumerate() {
        let (content, ending) = split_line_piece(piece);
        if let Some(update) = updates.get(&idx) {
            let mut new_content = content.to_string();
            if let Some(whole) = &update.whole {
                let start = message_start(content).unwrap_or(0);
                let safe = sanitize_line_translation(whole);
                new_content = format!("{}{}", &content[..start], safe);
                changed = true;
            } else {
                for (ordinal, attr_text) in &update.attrs {
                    if let Some(next) = replace_attr(&new_content, *ordinal, attr_text) {
                        new_content = next;
                        changed = true;
                    }
                }
                for ((tag_ordinal, lit_ordinal), expr_text) in &update.exprs {
                    if let Some(next) = replace_eval_string(
                        &new_content,
                        *tag_ordinal,
                        *lit_ordinal,
                        expr_text,
                    ) {
                        new_content = next;
                        changed = true;
                    }
                }
            }
            out_text.push_str(&new_content);
        } else {
            out_text.push_str(content);
        }
        out_text.push_str(ending);
    }
    if !changed {
        return Ok(bytes.to_vec());
    }
    Ok(encode_script(&out_text, encoding, &bom))
}

/// Split a virtual archive path like `g_image.xp3/03_conf/foo.png` into
/// `("g_image.xp3", "03_conf/foo.png")`.
pub fn split_xp3_path(rel_path: &str) -> Option<(&str, &str)> {
    split_label(rel_path)
}

/// List image entries (`virtual path`, original size) across root-level XP3
/// archives, for the Images browser.
pub fn scan_xp3_image_entries(root: &Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for archive_path in collect_archives(root) {
        let Ok(mut file) = File::open(&archive_path) else {
            continue;
        };
        let Ok(len) = file.metadata().map(|m| m.len()) else {
            continue;
        };
        let Ok(index) = parse_xp3(&mut file, len) else {
            continue;
        };
        let archive_name = archive_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        for entry in &index.entries {
            let lower = entry.name.to_ascii_lowercase();
            let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
            if matches!(
                ext,
                "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tga" | "dds" | "ico" | "svg" | "tlg"
            ) {
                out.push((
                    format!("{archive_name}/{}", entry.name),
                    entry.original_size,
                ));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Read one file entry from an XP3 archive addressed by its virtual path
/// (`archive.xp3/internal/path`).
pub fn read_archive_entry_bytes(root: &Path, rel_path: &str) -> Result<Vec<u8>> {
    let (archive_rel, internal) = split_label(rel_path)
        .ok_or_else(|| anyhow!("not an archive path: {rel_path}"))?;
    let archive_path = root.join(archive_rel);
    let mut file = File::open(&archive_path)
        .with_context(|| format!("missing archive {}", archive_path.display()))?;
    let len = file.metadata()?.len();
    let index = parse_xp3(&mut file, len)?;
    let entry = index
        .entries
        .iter()
        .find(|e| e.name == internal)
        .ok_or_else(|| anyhow!("archive entry not found: {rel_path}"))?;
    read_entry_data(&mut file, entry, xp3_filter_enabled(root))
}

/// Rewrite one file entry inside an XP3 archive, leaving other entries
/// untouched. Used by the Images tab when applying a translated image.
pub fn replace_archive_entry_bytes(root: &Path, rel_path: &str, data: &[u8]) -> Result<()> {
    let (archive_rel, internal) = split_label(rel_path)
        .ok_or_else(|| anyhow!("not an archive path: {rel_path}"))?;
    let archive_path = root.join(archive_rel);
    let original = std::fs::read(&archive_path)
        .with_context(|| format!("missing archive {}", archive_path.display()))?;
    let len = original.len() as u64;
    let mut cursor = Cursor::new(original.as_slice());
    let index = parse_xp3(&mut cursor, len)?;
    if !index.entries.iter().any(|e| e.name == internal) {
        bail!("archive entry not found: {rel_path}");
    }
    let mut replacements = HashMap::new();
    replacements.insert(internal.to_string(), data.to_vec());
    let rebuilt = rebuild_xp3(&index, &original, &replacements, xp3_filter_enabled(root))?;
    write_atomic(&archive_path, &rebuilt)
}

/// Write translations into KiriKiri `.ks` scripts (inside XP3 archives or
/// loose files), backing up each touched archive/script first.
pub fn apply_kirikiri(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
) -> Result<crate::apply::ApplyReport> {
    let filtered = xp3_filter_enabled(root);
    let mut by_file: BTreeMap<String, BTreeMap<usize, LineUpdate>> = BTreeMap::new();
    for (key, text) in translations {
        let Some((file, rest)) = key.split_once('#') else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let Some((line, slot)) = parse_slot(rest) else {
            continue;
        };
        let entry = by_file
            .entry(file.to_string())
            .or_default()
            .entry(line)
            .or_default();
        match slot {
            Slot::Whole => entry.whole = Some(text.clone()),
            Slot::TextAttr(ordinal) => {
                entry.attrs.insert(ordinal, text.clone());
            }
            Slot::EvalStr(tag, lit) => {
                entry.exprs.insert((tag, lit), text.clone());
            }
        }
    }

    let mut applied = 0usize;
    let mut touched: Vec<String> = Vec::new();

    // Group archive-internal files by archive label.
    let mut archives: BTreeMap<String, BTreeMap<String, BTreeMap<usize, LineUpdate>>> =
        BTreeMap::new();
    let mut loose: BTreeMap<String, BTreeMap<usize, LineUpdate>> = BTreeMap::new();
    for (label, updates) in by_file {
        if let Some((archive, internal)) = split_label(&label) {
            archives
                .entry(archive.to_string())
                .or_default()
                .insert(internal.to_string(), updates);
        } else {
            loose.insert(label, updates);
        }
    }

    for (archive_rel, files) in archives {
        let path = root.join(&archive_rel);
        let Ok(original) = std::fs::read(&path) else {
            continue;
        };
        let len = original.len() as u64;
        let mut cursor = Cursor::new(original.as_slice());
        let Ok(index) = parse_xp3(&mut cursor, len) else {
            eprintln!("[mima] apply: skip unreadable archive {archive_rel}");
            continue;
        };
        let mut replacements: HashMap<String, Vec<u8>> = HashMap::new();
        for (internal, updates) in files {
            let Some(entry) = index.entries.iter().find(|e| e.name == internal) else {
                continue;
            };
            let Ok(bytes) = read_entry_data(&mut cursor, entry, filtered) else {
                continue;
            };
            match apply_line_updates(&bytes, &updates) {
                Ok(new_bytes) => {
                    if new_bytes != bytes {
                        // Count translated slots that were actually found.
                        applied += updates
                            .values()
                            .map(|u| {
                                if u.whole.is_some() {
                                    1
                                } else {
                                    u.attrs.len() + u.exprs.len()
                                }
                            })
                            .sum::<usize>();
                        replacements.insert(internal, new_bytes);
                    }
                }
                Err(e) => eprintln!("[mima] apply: skip {archive_rel}/{internal}: {e}"),
            }
        }
        if replacements.is_empty() {
            continue;
        }
        match rebuild_xp3(&index, &original, &replacements, filtered) {
            Ok(new_archive) => {
                crate::apply::backup_root_file(root, &path, backup_dir)?;
                write_atomic(&path, &new_archive)?;
                touched.push(format!("root:{archive_rel}"));
            }
            Err(e) => eprintln!("[mima] apply: failed to rebuild {archive_rel}: {e}"),
        }
    }

    for (file_rel, updates) in loose {
        let path = root.join(&file_rel);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        match apply_line_updates(&bytes, &updates) {
            Ok(new_bytes) if new_bytes != bytes => {
                crate::apply::backup_root_file(root, &path, backup_dir)?;
                write_atomic(&path, &new_bytes)?;
                applied += updates
                    .values()
                    .map(|u| {
                        if u.whole.is_some() {
                            1
                        } else {
                            u.attrs.len() + u.exprs.len()
                        }
                    })
                    .sum::<usize>();
                touched.push(format!("root:{file_rel}"));
            }
            Ok(_) => {}
            Err(e) => eprintln!("[mima] apply: skip {file_rel}: {e}"),
        }
    }

    if !touched.is_empty() {
        crate::apply::save_manifest(backup_dir, &touched)?;
    }
    let files = touched.len();
    Ok(crate::apply::ApplyReport { applied, files })
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "archive".into())
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kag_tags_and_ruby() {
        let line = r#"[vo_mik s="a"][【美樹】]「名前は[ruby_c t="天城" r="あましろ"]です」[pcms]"#;
        let start = message_start(line).unwrap();
        assert!(line[start..].starts_with("「名前は"));
        let expanded = expand_ruby_c(&line[start..]);
        assert!(expanded.contains("天城"));
        assert!(!expanded.contains("ruby_c"));
        assert_eq!(
            keep_tokens(&expanded),
            vec!["[pcms]".to_string()]
        );
    }

    #[test]
    fn extracts_text_attributes() {
        let ks = "[sel02 target=*A text='ファイル構造チェック用インフォ　ON']\r\n";
        let mut out = Vec::new();
        extract_ks_text("k.xp3/a.ks", ks, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].key, "k.xp3/a.ks#L0:text:0");
        assert_eq!(out[0].source, "ファイル構造チェック用インフォ　ON");
    }

    #[test]
    fn replace_nth_text_attr_preserves_quotes() {
        let line = "[ptext text=\"テスト\"]";
        let out = replace_attr(line, 0, "Test \"ok\"").unwrap();
        assert_eq!(out, "[ptext text=\"Test 'ok'\"]");
    }

    #[test]
    fn extracts_eval_name_and_visible_strings_only() {
        let ks = concat!(
            "[eval  exp=\"sf.name_def_chara01 = '美樹'\"]\r\n",
            "[eval exp=\"tf.dialog_text01 = 'タイトルに戻りますか？'\"]\r\n",
            "[eval exp=\"sf.userfont = 'ＭＳ Ｐゴシック'\"]\r\n",
            "[eval exp=\"tf.imagename_ch01_cost01 = '私服1'\"]\r\n",
        );
        let mut out = Vec::new();
        extract_ks_text("k_others.xp3/a.ks", ks, &mut out);
        let keys: Vec<_> = out.iter().map(|s| (s.key.as_str(), s.source.as_str())).collect();
        assert_eq!(
            keys,
            vec![
                ("k_others.xp3/a.ks#L0:expr:0:0", "美樹"),
                ("k_others.xp3/a.ks#L1:expr:0:0", "タイトルに戻りますか？"),
            ]
        );
    }

    #[test]
    fn replaces_eval_string_literal() {
        let line = "[eval  exp=\"sf.name_def_chara01 = '美樹'\"]";
        let out = replace_eval_string(line, 0, 0, "Miki").unwrap();
        assert_eq!(out, "[eval  exp=\"sf.name_def_chara01 = 'Miki'\"]");
    }

    #[test]
    fn reads_uncompressed_xp3_index() {
        let name = "scenario/test.ks";
        let mut info = Vec::new();
        info.extend_from_slice(&0u32.to_le_bytes());
        info.extend_from_slice(&5u64.to_le_bytes());
        info.extend_from_slice(&0u64.to_le_bytes());
        let units: Vec<u16> = name.encode_utf16().collect();
        info.extend_from_slice(&(units.len() as u16).to_le_bytes());
        for unit in units {
            info.extend_from_slice(&unit.to_le_bytes());
        }
        let mut body = Vec::new();
        body.extend_from_slice(b"info");
        body.extend_from_slice(&(info.len() as u64).to_le_bytes());
        body.extend_from_slice(&info);
        body.extend_from_slice(b"segm");
        body.extend_from_slice(&0u64.to_le_bytes());
        let mut idx = Vec::new();
        idx.extend_from_slice(b"File");
        idx.extend_from_slice(&(body.len() as u64).to_le_bytes());
        idx.extend_from_slice(&body);

        let mut archive = vec![0u8; 0x28];
        archive[..XP3_MAGIC.len()].copy_from_slice(XP3_MAGIC);
        archive[0x20..0x28].copy_from_slice(&(0x28u64).to_le_bytes());
        archive.push(0); // uncompressed index flag
        archive.extend_from_slice(&(idx.len() as u64).to_le_bytes());
        archive.extend_from_slice(&idx);

        let len = archive.len() as u64;
        let mut cursor = Cursor::new(archive.as_slice());
        let parsed = parse_xp3(&mut cursor, len).unwrap();
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].name, "scenario/test.ks");
    }
}
