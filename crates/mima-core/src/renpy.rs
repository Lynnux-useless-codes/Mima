//! Ren'Py engine support: detect RPA archives / compiled `.rpyc` scripts,
//! extract dialogue and string-translation entries, and apply translations by
//! generating a loose `game/tl/mima/` translation pack.
//!
//! Ren'Py `.rpyc` files are zlib-compressed pickle streams containing an AST.
//! We include a small pickle reader here so Mima does not need a Python
//! runtime just to parse a game's scripts.

use crate::model::{GameString, Origin, StringTable};
use anyhow::{anyhow, bail, Context, Result};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::Write;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub const TRANSLATION_LANGUAGE: &str = "mima";
const LANGUAGE_FILE: &str = "mima_language.rpy";

/// Ren'Py text tags `{b}`, `{color=#fff}` and interpolations `[name]` must
/// survive translation so the engine can still parse the text.
pub fn keep_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (open, close) in [('{', '}'), ('[', ']')] {
        let mut from = 0usize;
        while let Some(rel) = text[from..].find(open) {
            let start = from + rel;
            let Some(end_rel) = text[start + 1..].find(close) else {
                break;
            };
            let end = start + 1 + end_rel;
            if end > start + 1 {
                out.push(text[start..=end].to_string());
            }
            from = end + 1;
            if from >= text.len() {
                break;
            }
        }
    }
    out
}

// ─── RPA archives ────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
struct RpaChunk {
    offset: u64,
    length: u64,
    prefix: Vec<u8>,
}

struct RpaIndex {
    version: String,
    key: u64,
    entries: HashMap<String, Vec<RpaChunk>>,
}

fn parse_rpa(path: &Path) -> Result<RpaIndex> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut header = Vec::new();
    reader.read_until(b'\n', &mut header)?;
    let line = String::from_utf8_lossy(&header).trim().to_string();
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.is_empty() {
        bail!("empty RPA header in {}", path.display());
    }
    let version = parts[0].to_string();
    let (offset, key) = match version.as_str() {
        "RPA-3.0" | "RPA-3.2" => {
            if parts.len() < 3 {
                bail!("malformed RPA header in {}", path.display());
            }
            let off = u64::from_str_radix(parts[1], 16)
                .with_context(|| format!("bad RPA offset in {}", path.display()))?;
            let key = u64::from_str_radix(parts[2], 16)
                .with_context(|| format!("bad RPA key in {}", path.display()))?;
            (off, key)
        }
        "RPA-2.0" => {
            if parts.len() < 2 {
                bail!("malformed RPA header in {}", path.display());
            }
            let off = u64::from_str_radix(parts[1], 16)
                .with_context(|| format!("bad RPA offset in {}", path.display()))?;
            (off, 0)
        }
        _ => bail!("unsupported RPA version {version} in {}", path.display()),
    };
    reader.seek(SeekFrom::Start(offset))?;
    let mut compressed = Vec::new();
    reader.read_to_end(&mut compressed)?;
    let index_bytes = zlib_decompress(&compressed)?;
    let value = parse_pickle(&index_bytes)
        .with_context(|| format!("failed to parse RPA index in {}", path.display()))?;
    let PVal::Dict(dict) = value else {
        bail!("RPA index is not a dict in {}", path.display());
    };
    let mut entries = HashMap::new();
    for (k, v) in dict.borrow().iter() {
        let Some(name) = k.as_str() else { continue };
        let Some(list) = v.as_list() else { continue };
        let mut chunks = Vec::new();
        for entry in list {
            let Some(vals) = entry.as_list() else { continue };
            if vals.len() < 2 {
                continue;
            }
            let Some(mut off) = vals[0].as_int() else { continue };
            let Some(mut len) = vals[1].as_int() else {
                continue;
            };
            let prefix = match vals.get(2) {
                Some(PVal::Bytes(b)) => b.as_ref().clone(),
                Some(PVal::Str(s)) => s.as_bytes().iter().map(|&b| b).collect(),
                _ => Vec::new(),
            };
            if key != 0 {
                off ^= key as i64;
                len ^= key as i64;
            }
            if off < 0 || len < 0 {
                continue;
            }
            chunks.push(RpaChunk {
                offset: off as u64,
                length: len as u64,
                prefix,
            });
        }
        if !chunks.is_empty() {
            entries.insert(name.to_string(), chunks);
        }
    }
    Ok(RpaIndex {
        version,
        key,
        entries,
    })
}

fn read_rpa_entry(path: &Path, chunks: &[RpaChunk]) -> Result<Vec<u8>> {
    let mut file = File::open(path)?;
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend_from_slice(&chunk.prefix);
        file.seek(SeekFrom::Start(chunk.offset))?;
        let mut body = vec![0u8; chunk.length as usize];
        file.read_exact(&mut body)?;
        out.extend_from_slice(&body);
    }
    Ok(out)
}

/// Split a virtual archive path like `game/archive.rpa/images/bg.png` into
/// `(archive path relative to root, internal entry name)`.
pub fn split_archive_path(rel_path: &str) -> Option<(&str, &str)> {
    let lower = rel_path.to_ascii_lowercase();
    let pos = lower.find(".rpa/")?;
    let archive = &rel_path[..pos + 4];
    let internal = &rel_path[pos + 5..];
    if archive.is_empty() || internal.is_empty() {
        return None;
    }
    Some((archive, internal))
}

fn collect_rpa_paths(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let game = root.join("game");
    let dirs = if game.is_dir() {
        vec![game]
    } else {
        vec![root.to_path_buf()]
    };
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file()
                    && path
                        .extension()
                        .map(|x| x.eq_ignore_ascii_case("rpa"))
                        .unwrap_or(false)
                {
                    out.push(path);
                }
            }
        }
    }
    out.sort();
    out
}

fn is_image_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn is_font_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".ttf", ".otf", ".woff"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn archive_rel_path(root: &Path, archive_path: &Path) -> String {
    archive_path
        .strip_prefix(root)
        .unwrap_or(archive_path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// List image entries stored in Ren'Py `.rpa` archives, using virtual paths
/// (`game/archive.rpa/images/foo.png`) compatible with the image tools.
pub fn list_rpa_images(root: &Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for archive_path in collect_rpa_paths(root) {
        let Ok(index) = parse_rpa(&archive_path) else {
            continue;
        };
        let archive_rel = archive_rel_path(root, &archive_path);
        for (name, chunks) in &index.entries {
            if !is_image_entry(name) {
                continue;
            }
            let size = chunks
                .iter()
                .map(|c| c.length + c.prefix.len() as u64)
                .sum();
            out.push((format!("{archive_rel}/{name}"), size));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// List font files stored in Ren'Py archives as virtual paths.
pub fn list_rpa_fonts(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for archive_path in collect_rpa_paths(root) {
        let Ok(index) = parse_rpa(&archive_path) else {
            continue;
        };
        let archive_rel = archive_rel_path(root, &archive_path);
        for name in index.entries.keys() {
            if is_font_entry(name) {
                out.push(format!("{archive_rel}/{name}"));
            }
        }
    }
    out.sort();
    out
}

/// Read one file from an RPA archive using its virtual path.
pub fn read_archive_entry_bytes(root: &Path, rel_path: &str) -> Result<Vec<u8>> {
    let (archive_rel, internal) =
        split_archive_path(rel_path).ok_or_else(|| anyhow!("not an RPA archive path: {rel_path}"))?;
    let archive_path = root.join(archive_rel);
    let index = parse_rpa(&archive_path)?;
    let chunks = index
        .entries
        .get(internal)
        .ok_or_else(|| anyhow!("archive entry not found: {rel_path}"))?;
    read_rpa_entry(&archive_path, chunks)
}

fn write_pickle_value(v: &PVal, out: &mut Vec<u8>) -> Result<()> {
    match v {
        PVal::Null => out.push(b'N'),
        PVal::Bool(true) => out.push(0x88),
        PVal::Bool(false) => out.push(0x89),
        PVal::Int(n) => {
            if *n >= 0 && *n <= u8::MAX as i64 {
                out.push(b'K');
                out.push(*n as u8);
            } else if *n >= 0 && *n <= u16::MAX as i64 {
                out.push(b'M');
                out.extend_from_slice(&(*n as u16).to_le_bytes());
            } else if *n >= i32::MIN as i64 && *n <= i32::MAX as i64 {
                out.push(b'J');
                out.extend_from_slice(&(*n as i32).to_le_bytes());
            } else {
                let bytes = n.to_le_bytes();
                let mut len = 8usize;
                while len > 1 {
                    let top = bytes[len - 1];
                    let prev_sign = if len >= 2 { bytes[len - 2] & 0x80 != 0 } else { false };
                    if (top == 0 && !prev_sign) || (top == 0xff && prev_sign) {
                        len -= 1;
                    } else {
                        break;
                    }
                }
                out.push(0x8a);
                out.push(len as u8);
                out.extend_from_slice(&bytes[..len]);
            }
        }
        PVal::Str(s) => {
            out.push(b'X');
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        PVal::Bytes(b) => {
            if b.len() <= u8::MAX as usize {
                out.push(b'C');
                out.push(b.len() as u8);
            } else {
                out.push(b'B');
                out.extend_from_slice(&(b.len() as u32).to_le_bytes());
            }
            out.extend_from_slice(b);
        }
        PVal::Tuple(items) => {
            match items.len() {
                0 => out.push(b')'),
                1 => {
                    write_pickle_value(&items[0], out)?;
                    out.push(0x85);
                }
                2 => {
                    write_pickle_value(&items[0], out)?;
                    write_pickle_value(&items[1], out)?;
                    out.push(0x86);
                }
                3 => {
                    for item in items.iter() {
                        write_pickle_value(item, out)?;
                    }
                    out.push(0x87);
                }
                _ => {
                    out.push(b'(');
                    for item in items.iter() {
                        write_pickle_value(item, out)?;
                    }
                    out.push(b't');
                }
            }
        }
        PVal::List(items) => {
            out.push(b']');
            for item in items.borrow().iter() {
                write_pickle_value(item, out)?;
                out.push(b'a');
            }
        }
        PVal::Dict(pairs) => {
            out.push(b'}');
            for (k, v) in pairs.borrow().iter() {
                write_pickle_value(k, out)?;
                write_pickle_value(v, out)?;
                out.push(b's');
            }
        }
        _ => bail!("cannot serialize pickle value for RPA index"),
    }
    Ok(())
}

fn encode_rpa_index(pairs: &[(PVal, PVal)]) -> Result<Vec<u8>> {
    let mut pickle = Vec::new();
    pickle.push(0x80);
    pickle.push(4);
    pickle.push(b'}');
    for (k, v) in pairs {
        write_pickle_value(k, &mut pickle)?;
        write_pickle_value(v, &mut pickle)?;
        pickle.push(b's');
    }
    pickle.push(b'.');
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&pickle)?;
    Ok(enc.finish()?)
}

/// Replace one entry inside a Ren'Py RPA-3.x archive without copying the
/// whole archive: append the new payload and index at the end and point the
/// header at the new index. Old payload data stays as unreferenced space.
pub fn replace_archive_entry_bytes(root: &Path, rel_path: &str, data: &[u8]) -> Result<()> {
    let (archive_rel, internal) =
        split_archive_path(rel_path).ok_or_else(|| anyhow!("not an RPA archive path: {rel_path}"))?;
    let archive_path = root.join(archive_rel);
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&archive_path)
        .with_context(|| format!("missing archive {}", archive_path.display()))?;
    let original_len = file.metadata()?.len();
    let mut header = Vec::new();
    {
        let mut reader = BufReader::new(&mut file);
        reader.read_until(b'\n', &mut header)?;
    }
    let header_line = String::from_utf8_lossy(&header).trim().to_string();
    let parts: Vec<&str> = header_line.split_whitespace().collect();
    if parts.len() < 3 || !(parts[0] == "RPA-3.0" || parts[0] == "RPA-3.2") {
        bail!("unsupported RPA version for editing: {header_line}");
    }
    let index_offset = u64::from_str_radix(parts[1], 16)?;
    let key = u64::from_str_radix(parts[2], 16)?;
    file.seek(SeekFrom::Start(index_offset))?;
    let mut compressed = Vec::new();
    file.read_to_end(&mut compressed)?;
    let index_bytes = zlib_decompress(&compressed)?;
    let value = parse_pickle(&index_bytes)?;
    let PVal::Dict(dict) = value else {
        bail!("unexpected RPA index type");
    };
    let mut pairs = dict.borrow().clone();
    let mut found = false;
    for (k, v) in pairs.iter_mut() {
        if k.as_str() == Some(internal) {
            let stored_off = (original_len as i64) ^ (key as i64);
            let stored_len = (data.len() as i64) ^ (key as i64);
            *v = PVal::List(Rc::new(RefCell::new(vec![PVal::Tuple(Rc::new(vec![
                PVal::Int(stored_off),
                PVal::Int(stored_len),
                PVal::Bytes(Rc::new(Vec::new())),
            ]))])));
            found = true;
            break;
        }
    }
    if !found {
        bail!("archive entry not found: {rel_path}");
    }
    let new_index = encode_rpa_index(&pairs)?;
    file.seek(SeekFrom::End(0))?;
    let data_offset = file.stream_position()?;
    file.write_all(data)?;
    let new_index_offset = data_offset + data.len() as u64;
    file.write_all(&new_index)?;
    let version_token = parts[0];
    let new_header = format!("{version_token} {new_index_offset:016x} {key:08x}\n");
    if new_header.len() != header.len() {
        bail!("RPA header length would change");
    }
    file.seek(SeekFrom::Start(0))?;
    file.write_all(new_header.as_bytes())?;
    file.flush()?;
    Ok(())
}

fn zlib_decompress(data: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = ZlibDecoder::new(data);
    let mut out = Vec::new();
    decoder.read_to_end(&mut out)?;
    Ok(out)
}

// ─── Minimal pickle reader ───────────────────────────────────────────────

#[derive(Clone)]
enum PVal {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(Rc<str>),
    Bytes(Rc<Vec<u8>>),
    Tuple(Rc<Vec<PVal>>),
    List(Rc<RefCell<Vec<PVal>>>),
    Dict(Rc<RefCell<Vec<(PVal, PVal)>>>),
    Set(Rc<RefCell<Vec<PVal>>>),
    Global(String),
    Object(Rc<RefCell<PyObj>>),
}

#[derive(Clone)]
struct PyObj {
    class: String,
    args: Vec<PVal>,
    fields: Vec<(String, PVal)>,
    /// Original BUILD state (which for some Ren'Py classes, e.g. PyCode,
    /// is a tuple rather than a field dict).
    state_raw: Option<PVal>,
}

impl PVal {
    fn as_str(&self) -> Option<&str> {
        match self {
            PVal::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            PVal::Int(i) => Some(*i),
            _ => None,
        }
    }
    fn as_int(&self) -> Option<i64> {
        self.as_i64()
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            PVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_list(&self) -> Option<Vec<PVal>> {
        match self {
            PVal::List(l) => Some(l.borrow().clone()),
            PVal::Tuple(t) => Some(t.as_ref().clone()),
            _ => None,
        }
    }
    fn as_dict(&self) -> Option<Vec<(PVal, PVal)>> {
        match self {
            PVal::Dict(d) => Some(d.borrow().clone()),
            _ => None,
        }
    }
}

impl PyObj {
    fn field(&self, key: &str) -> Option<PVal> {
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }
    fn field_str(&self, key: &str) -> Option<String> {
        self.field(key).and_then(|v| v.as_str().map(str::to_string))
    }
}

enum SItem {
    Val(PVal),
    Mark,
}

struct PickleParser<'a> {
    data: &'a [u8],
    pos: usize,
    stack: Vec<SItem>,
    memo: Vec<Option<PVal>>,
}

impl<'a> PickleParser<'a> {
    fn peek(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }
    fn byte(&mut self) -> Result<u8> {
        let b = *self
            .data
            .get(self.pos)
            .ok_or_else(|| anyhow!("pickle: unexpected EOF"))?;
        self.pos += 1;
        Ok(b)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.pos + n > self.data.len() {
            bail!("pickle: unexpected EOF");
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u16_le(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32_le(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn u64_le(&mut self) -> Result<u64> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    fn pop(&mut self) -> Result<PVal> {
        match self.stack.pop() {
            Some(SItem::Val(v)) => Ok(v),
            _ => bail!("pickle: stack underflow"),
        }
    }
    fn pop_mark(&mut self) -> Result<Vec<PVal>> {
        let mut vals = Vec::new();
        loop {
            match self.stack.pop() {
                Some(SItem::Val(v)) => vals.push(v),
                Some(SItem::Mark) => break,
                None => bail!("pickle: missing MARK"),
            }
        }
        vals.reverse();
        Ok(vals)
    }
    fn push(&mut self, v: PVal) {
        self.stack.push(SItem::Val(v));
    }
    fn memo_get(&self, id: usize) -> Result<PVal> {
        self.memo
            .get(id)
            .and_then(|v| v.clone())
            .ok_or_else(|| anyhow!("pickle: bad memo id {id}"))
    }

    fn run(mut self) -> Result<PVal> {
        loop {
            let op = self
                .peek()
                .ok_or_else(|| anyhow!("pickle: missing STOP"))?;
            self.pos += 1;
            match op {
                b'\x80' => {
                    // PROTO
                    let _ = self.byte()?;
                }
                b'\x95' => {
                    // FRAME
                    let _ = self.u64_le()?;
                }
                b'.' => {
                    // STOP
                    return self.pop();
                }
                b'(' => self.stack.push(SItem::Mark),
                b'N' => self.push(PVal::Null),
                b'\x88' => self.push(PVal::Bool(true)),
                b'\x89' => self.push(PVal::Bool(false)),
                b'J' => {
                    let v = self.u32_le()? as i32;
                    self.push(PVal::Int(v as i64));
                }
                b'K' => {
                    let v = self.byte()?;
                    self.push(PVal::Int(v as i64));
                }
                b'M' => {
                    let v = self.u16_le()?;
                    self.push(PVal::Int(v as i64));
                }
                b'\x8a' => {
                    let n = self.byte()? as usize;
                    let b = self.take(n)?;
                    let mut buf = [0u8; 8];
                    for (i, v) in b.iter().enumerate().take(8) {
                        buf[i] = *v;
                    }
                    if b.len() > 0 && (b[b.len() - 1] & 0x80) != 0 {
                        for item in buf.iter_mut().skip(b.len().min(8)) {
                            *item = 0xff;
                        }
                    }
                    self.push(PVal::Int(i64::from_le_bytes(buf)));
                }
                b'\x8c' => {
                    // SHORT_BINUNICODE
                    let n = self.byte()? as usize;
                    let b = self.take(n)?;
                    self.push(PVal::Str(Rc::from(
                        String::from_utf8_lossy(b).into_owned(),
                    )));
                }
                b'X' => {
                    // BINUNICODE
                    let n = self.u32_le()? as usize;
                    let b = self.take(n)?;
                    self.push(PVal::Str(Rc::from(
                        String::from_utf8_lossy(b).into_owned(),
                    )));
                }
                b'\x8d' => {
                    // BINUNICODE8
                    let n = self.u64_le()? as usize;
                    let b = self.take(n)?;
                    self.push(PVal::Str(Rc::from(
                        String::from_utf8_lossy(b).into_owned(),
                    )));
                }
                b'C' => {
                    // SHORT_BINBYTES
                    let n = self.byte()? as usize;
                    let b = self.take(n)?.to_vec();
                    self.push(PVal::Bytes(Rc::new(b)));
                }
                b'B' => {
                    let n = self.u32_le()? as usize;
                    let b = self.take(n)?.to_vec();
                    self.push(PVal::Bytes(Rc::new(b)));
                }
                b'\x8e' => {
                    let n = self.u64_le()? as usize;
                    let b = self.take(n)?.to_vec();
                    self.push(PVal::Bytes(Rc::new(b)));
                }
                b')' => self.push(PVal::Tuple(Rc::new(Vec::new()))),
                b']' => self.push(PVal::List(Rc::new(RefCell::new(Vec::new())))),
                b'}' => self.push(PVal::Dict(Rc::new(RefCell::new(Vec::new())))),
                b'\x8f' => self.push(PVal::Set(Rc::new(RefCell::new(Vec::new())))),
                b'\x85' => {
                    // TUPLE1
                    let a = self.pop()?;
                    self.push(PVal::Tuple(Rc::new(vec![a])));
                }
                b'\x86' => {
                    let a = self.pop()?;
                    let b = self.pop()?;
                    self.push(PVal::Tuple(Rc::new(vec![b, a])));
                }
                b'\x87' => {
                    let a = self.pop()?;
                    let b = self.pop()?;
                    let c = self.pop()?;
                    self.push(PVal::Tuple(Rc::new(vec![c, b, a])));
                }
                b't' => {
                    let vals = self.pop_mark()?;
                    self.push(PVal::Tuple(Rc::new(vals)));
                }
                b'a' => {
                    let v = self.pop()?;
                    let list = self.pop()?;
                    if let PVal::List(l) = &list {
                        l.borrow_mut().push(v);
                    }
                    self.push(list);
                }
                b'e' => {
                    let vals = self.pop_mark()?;
                    let list = self.pop()?;
                    if let PVal::List(l) = &list {
                        l.borrow_mut().extend(vals);
                    }
                    self.push(list);
                }
                b'\x90' => {
                    let vals = self.pop_mark()?;
                    let set = self.pop()?;
                    if let PVal::Set(s) = &set {
                        s.borrow_mut().extend(vals);
                    }
                    self.push(set);
                }
                b's' => {
                    let v = self.pop()?;
                    let k = self.pop()?;
                    let dict = self.pop()?;
                    if let PVal::Dict(d) = &dict {
                        let mut m = d.borrow_mut();
                        if let Some(slot) = m.iter_mut().find(|(dk, _)| pkey_eq(dk, &k)) {
                            slot.1 = v;
                        } else {
                            m.push((k, v));
                        }
                    }
                    self.push(dict);
                }
                b'u' => {
                    let vals = self.pop_mark()?;
                    let dict = self.pop()?;
                    if let PVal::Dict(d) = &dict {
                        let mut m = d.borrow_mut();
                        let mut it = vals.into_iter();
                        while let (Some(k), Some(v)) = (it.next(), it.next()) {
                            if let Some(slot) =
                                m.iter_mut().find(|(dk, _)| pkey_eq(dk, &k))
                            {
                                slot.1 = v;
                            } else {
                                m.push((k, v));
                            }
                        }
                    }
                    self.push(dict);
                }
                b'h' => {
                    let id = self.byte()? as usize;
                    let v = self.memo_get(id)?;
                    self.push(v);
                }
                b'j' => {
                    let id = self.u32_le()? as usize;
                    let v = self.memo_get(id)?;
                    self.push(v);
                }
                b'\x94' => {
                    let v = self
                        .stack
                        .last()
                        .and_then(|s| match s {
                            SItem::Val(v) => Some(v.clone()),
                            _ => None,
                        })
                        .ok_or_else(|| anyhow!("pickle: MEMOIZE without value"))?;
                    self.memo.push(Some(v));
                }
                b'\x93' => {
                    // STACK_GLOBAL
                    let name = self.pop()?;
                    let module = self.pop()?;
                    let module = module.as_str().unwrap_or("").to_string();
                    let name = name.as_str().unwrap_or("").to_string();
                    self.push(PVal::Global(format!("{module}.{name}")));
                }
                b'\x81' => {
                    // NEWOBJ
                    let args = self.pop()?;
                    let class = self.pop()?;
                    let class = match class {
                        PVal::Global(g) => g,
                        _ => "?".into(),
                    };
                    self.push(PVal::Object(Rc::new(RefCell::new(PyObj {
                        class,
                        args: args.as_list().unwrap_or_default(),
                        fields: Vec::new(),
                        state_raw: None,
                    }))));
                }
                b'\x92' => {
                    // NEWOBJ_EX
                    let kwargs = self.pop()?;
                    let _ = kwargs;
                    let args = self.pop()?;
                    let class = self.pop()?;
                    let class = match class {
                        PVal::Global(g) => g,
                        _ => "?".into(),
                    };
                    self.push(PVal::Object(Rc::new(RefCell::new(PyObj {
                        class,
                        args: args.as_list().unwrap_or_default(),
                        fields: Vec::new(),
                        state_raw: None,
                    }))));
                }
                b'R' => {
                    // REDUCE
                    let args = self.pop()?;
                    let callable = self.pop()?;
                    let class = match &callable {
                        PVal::Global(g) => g.clone(),
                        _ => "?".into(),
                    };
                    let args = args.as_list().unwrap_or_default();
                    match class.as_str() {
                        "builtins.set" | "builtins.frozenset" => {
                            let items = args
                                .first()
                                .and_then(|v| v.as_list())
                                .unwrap_or_default();
                            self.push(PVal::Set(Rc::new(RefCell::new(items))));
                        }
                        "builtins.list" => {
                            let items = args
                                .first()
                                .and_then(|v| v.as_list())
                                .unwrap_or_default();
                            self.push(PVal::List(Rc::new(RefCell::new(items))));
                        }
                        "builtins.tuple" => {
                            let items = args
                                .first()
                                .and_then(|v| v.as_list())
                                .unwrap_or_default();
                            self.push(PVal::Tuple(Rc::new(items)));
                        }
                        "builtins.dict" | "collections.defaultdict" => {
                            self.push(PVal::Dict(Rc::new(RefCell::new(Vec::new()))));
                        }
                        _ => {
                            self.push(PVal::Object(Rc::new(RefCell::new(PyObj {
                                class,
                                args,
                                fields: Vec::new(),
                                state_raw: None,
                            }))));
                        }
                    }
                }
                b'b' => {
                    // BUILD
                    let state = self.pop()?;
                    let obj = self.pop()?;
                    if let PVal::Object(o) = &obj {
                        let mut merged: Vec<(String, PVal)> = Vec::new();
                        gather_state_dict(&state, &mut merged);
                        let mut b = o.borrow_mut();
                        b.state_raw = Some(state.clone());
                        for (k, v) in merged {
                            if let Some(slot) =
                                b.fields.iter_mut().find(|(fk, _)| fk == &k)
                            {
                                slot.1 = v;
                            } else {
                                b.fields.push((k, v));
                            }
                        }
                    }
                    self.push(obj);
                }
                b'0' => {
                    // POP
                    let _ = self.pop()?;
                }
                b'1' => {
                    // POP_MARK
                    let _ = self.pop_mark()?;
                }
                b'2' => {
                    // DUP
                    let v = self
                        .stack
                        .last()
                        .and_then(|s| match s {
                            SItem::Val(v) => Some(v.clone()),
                            _ => None,
                        })
                        .ok_or_else(|| anyhow!("pickle: DUP without value"))?;
                    self.push(v);
                }
                other => bail!(
                    "pickle: unsupported opcode 0x{other:02x} at {}",
                    self.pos - 1
                ),
            }
        }
    }
}

fn pkey_eq(a: &PVal, b: &PVal) -> bool {
    match (a, b) {
        (PVal::Str(x), PVal::Str(y)) => x == y,
        (PVal::Int(x), PVal::Int(y)) => x == y,
        (PVal::Null, PVal::Null) => true,
        _ => false,
    }
}

fn gather_state_dict(state: &PVal, out: &mut Vec<(String, PVal)>) {
    match state {
        PVal::Dict(d) => {
            for (k, v) in d.borrow().iter() {
                if let PVal::Str(s) = k {
                    out.push((s.to_string(), v.clone()));
                }
            }
        }
        PVal::Tuple(t) => {
            for item in t.iter() {
                gather_state_dict(item, out);
            }
        }
        _ => {}
    }
}

fn parse_pickle(data: &[u8]) -> Result<PVal> {
    let parser = PickleParser {
        data,
        pos: 0,
        stack: Vec::new(),
        memo: Vec::new(),
    };
    parser.run()
}

// ─── RPYC parsing ────────────────────────────────────────────────────────

fn rpyc_slot(data: &[u8], slot: u32) -> Option<Vec<u8>> {
    const HEADER: &[u8] = b"RENPY RPC2";
    if !data.starts_with(HEADER) {
        if slot != 1 {
            return None;
        }
        return zlib_decompress(data).ok();
    }
    let mut pos = HEADER.len();
    while pos + 12 <= data.len() {
        let id = u32::from_le_bytes(data[pos..pos + 4].try_into().ok()?);
        let start = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().ok()?) as usize;
        let len = u32::from_le_bytes(data[pos + 8..pos + 12].try_into().ok()?) as usize;
        if id == 0 {
            break;
        }
        if id == slot {
            let end = start.checked_add(len)?;
            if end > data.len() {
                return None;
            }
            return zlib_decompress(&data[start..end]).ok();
        }
        pos += 12;
    }
    None
}

// ─── Extraction ──────────────────────────────────────────────────────────

fn hex_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.as_bytes() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn hex_decode(s: &str) -> Option<String> {
    if s.len() % 2 != 0 {
        return None;
    }
    let mut bytes = Vec::with_capacity(s.len() / 2);
    let raw = s.as_bytes();
    for i in (0..raw.len()).step_by(2) {
        let part = std::str::from_utf8(&raw[i..i + 2]).ok()?;
        bytes.push(u8::from_str_radix(part, 16).ok()?);
    }
    String::from_utf8(bytes).ok()
}

fn fnv1a64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn say_key(file: &str, identifier: &str, lead: &str, prefix: &str) -> String {
    format!(
        "{file}#say:{identifier}|w={}|p={}",
        hex_encode(lead),
        hex_encode(prefix)
    )
}

fn parse_say_key(rest: &str) -> Option<(String, String, String)> {
    let rest = rest.strip_prefix("say:")?;
    let mut parts = rest.split('|');
    let identifier = parts.next()?.to_string();
    let lead = hex_decode(parts.next()?.strip_prefix("w=")?)?;
    let prefix = hex_decode(parts.next()?.strip_prefix("p=")?)?;
    Some((identifier, lead, prefix))
}

fn string_key(source: &str) -> String {
    format!("renpy/strings.rpy#str:{:016x}", fnv1a64(source))
}

struct ExtractCtx {
    strings: Vec<GameString>,
    seen_keys: HashSet<String>,
    seen_ui: HashSet<String>,
    fallback_file: String,
}

impl ExtractCtx {
    fn script_file(&self, obj: &PyObj) -> String {
        let fname = obj
            .field_str("filename")
            .unwrap_or_else(|| self.fallback_file.clone());
        let mut rel = fname.replace('\\', "/");
        if let Some(pos) = rel.rfind("game/") {
            rel = rel[pos + 5..].to_string();
        }
        if rel.ends_with(".rpyc") {
            rel.truncate(rel.len() - 1);
        } else if !rel.ends_with(".rpy") {
            rel.push_str(".rpy");
        }
        format!("renpy/{rel}")
    }

    fn add_say(
        &mut self,
        obj: &PyObj,
        identifier: &str,
        what: &str,
        lead: &str,
        prefix: &str,
    ) {
        if what.is_empty() || identifier.is_empty() {
            return;
        }
        let file = self.script_file(obj);
        let key = say_key(&file, identifier, lead, prefix);
        if !self.seen_keys.insert(key.clone()) {
            return;
        }
        self.strings.push(GameString {
            key,
            source: what.to_string(),
            translation: None,
            origin: Origin::None,
            keep: keep_tokens(what),
            problems: Vec::new(),
        });
    }

    fn add_ui_string(&mut self, old: &str) {
        if old.trim().is_empty() {
            return;
        }
        if !self.seen_ui.insert(old.to_string()) {
            return;
        }
        let key = string_key(old);
        if !self.seen_keys.insert(key.clone()) {
            return;
        }
        self.strings.push(GameString {
            key,
            source: old.to_string(),
            translation: None,
            origin: Origin::None,
            keep: keep_tokens(old),
            problems: Vec::new(),
        });
    }
}

fn obj_field(obj: &PyObj, key: &str) -> Option<PVal> {
    obj.field(key)
}

fn obj_str(obj: &PyObj, key: &str) -> Option<String> {
    obj.field_str(key)
}

fn build_say_lead(obj: &PyObj) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(who) = obj_str(obj, "who") {
        if !who.trim().is_empty() {
            parts.push(who);
        }
    }
    if let Some(attrs) = obj_field(obj, "attributes").and_then(|v| v.as_list()) {
        for a in attrs {
            if let Some(s) = a.as_str() {
                parts.push(s.to_string());
            }
        }
    }
    if let Some(temp) = obj_field(obj, "temporary_attributes").and_then(|v| v.as_list()) {
        if !temp.is_empty() {
            parts.push("@".into());
            for a in temp {
                if let Some(s) = a.as_str() {
                    parts.push(s.to_string());
                }
            }
        }
    }
    if matches!(obj_field(obj, "interact").and_then(|v| v.as_bool()), Some(false)) {
        parts.push("nointeract".into());
    }
    if let Some(with_) = obj_str(obj, "with_") {
        if !with_.trim().is_empty() {
            parts.push("with".into());
            parts.push(with_);
        }
    }
    parts.join(" ")
}

fn node_line(obj: &PyObj) -> Option<String> {
    if let Some(line) = obj_str(obj, "line") {
        if !line.trim().is_empty() {
            return Some(line);
        }
    }
    obj_str(obj, "source")
}

fn handle_translate_say(ctx: &mut ExtractCtx, obj: &PyObj) {
    let Some(identifier) = obj_str(obj, "identifier") else {
        return;
    };
    let Some(what) = obj_str(obj, "what") else {
        return;
    };
    let lead = build_say_lead(obj);
    ctx.add_say(obj, &identifier, &what, &lead, "");
}

fn handle_translate_block(ctx: &mut ExtractCtx, obj: &PyObj) {
    let Some(identifier) = obj_str(obj, "identifier") else {
        return;
    };
    let Some(block) = obj_field(obj, "block").and_then(|v| v.as_list()) else {
        return;
    };
    let mut prefix_lines: Vec<String> = Vec::new();
    let mut say: Option<(String, String)> = None;
    for item in block {
        let PVal::Object(node) = item else { continue };
        let node = node.borrow();
        match node.class.as_str() {
            "renpy.ast.Say" => {
                if say.is_none() {
                    let what = node.field_str("what").unwrap_or_default();
                    let lead = build_say_lead(&node);
                    say = Some((what, lead));
                }
            }
            "renpy.ast.UserStatement" => {
                if let Some(line) = node_line(&node) {
                    prefix_lines.push(line);
                }
            }
            _ => {
                if let Some(line) = node_line(&node) {
                    prefix_lines.push(line);
                }
            }
        }
    }
    let Some((what, lead)) = say else {
        return;
    };
    let prefix = prefix_lines.join("\n");
    ctx.add_say(obj, &identifier, &what, &lead, &prefix);
}

fn handle_menu(ctx: &mut ExtractCtx, obj: &PyObj) {
    let Some(items) = obj_field(obj, "items").and_then(|v| v.as_list()) else {
        return;
    };
    for item in items {
        let Some(parts) = item.as_list() else { continue };
        let Some(caption) = parts.first().and_then(|v| v.as_str()) else {
            continue;
        };
        if !caption.trim().is_empty() {
            ctx.add_ui_string(caption);
        }
    }
}

fn scan_sl_value_strings(v: &PVal, out: &mut Vec<String>) {
    match v {
        PVal::Str(s) => {
            let mut found = Vec::new();
            extract_python_code_strings(s, &mut found);
            out.extend(found);
        }
        PVal::Tuple(t) => {
            for item in t.iter() {
                scan_sl_value_strings(item, out);
            }
        }
        PVal::List(l) => {
            for item in l.borrow().iter() {
                scan_sl_value_strings(item, out);
            }
        }
        PVal::Dict(d) => {
            for (_, val) in d.borrow().iter() {
                scan_sl_value_strings(val, out);
            }
        }
        _ => {}
    }
}

fn visit_ast(v: &PVal, ctx: &mut ExtractCtx, visited: &mut HashSet<usize>) {
    match v {
        PVal::Tuple(t) => {
            let ptr = Rc::as_ptr(t) as usize;
            if ptr != 0 && !visited.insert(ptr ^ 0x11) {
                return;
            }
            for x in t.iter() {
                visit_ast(x, ctx, visited);
            }
        }
        PVal::List(l) => {
            let ptr = Rc::as_ptr(l) as usize;
            if !visited.insert(ptr ^ 0x22) {
                return;
            }
            let vals = l.borrow().clone();
            for x in &vals {
                visit_ast(x, ctx, visited);
            }
        }
        PVal::Dict(d) => {
            let ptr = Rc::as_ptr(d) as usize;
            if !visited.insert(ptr ^ 0x33) {
                return;
            }
            let pairs = d.borrow().clone();
            for (_, val) in pairs {
                visit_ast(&val, ctx, visited);
            }
        }
        PVal::Object(o) => {
            let ptr = Rc::as_ptr(o) as usize;
            if !visited.insert(ptr ^ 0x44) {
                return;
            }
            let class = o.borrow().class.clone();
            match class.as_str() {
                "renpy.ast.TranslateSay" => handle_translate_say(ctx, &o.borrow()),
                "renpy.ast.Translate" => handle_translate_block(ctx, &o.borrow()),
                "renpy.ast.Menu" => handle_menu(ctx, &o.borrow()),
                class if class.starts_with("renpy.sl2.") => {
                    let mut found = Vec::new();
                    {
                        let b = o.borrow();
                        for a in &b.args {
                            scan_sl_value_strings(a, &mut found);
                        }
                        for (_, f) in &b.fields {
                            scan_sl_value_strings(f, &mut found);
                        }
                    }
                    for s in found {
                        ctx.add_ui_string(&s);
                    }
                }
                "renpy.ast.PyCode" => {
                    let source = {
                        let b = o.borrow();
                        if let Some(PVal::Tuple(t)) = &b.state_raw {
                            t.iter().find_map(|item| match item {
                                PVal::Str(s) => Some(s.to_string()),
                                _ => None,
                            })
                        } else {
                            None
                        }
                    };
                    if let Some(source) = source {
                        let mut found = Vec::new();
                        extract_python_code_strings(&source, &mut found);
                        for s in found {
                            ctx.add_ui_string(&s);
                        }
                    }
                }
                "renpy.astsupport.PyExpr" => {
                    let code = o
                        .borrow()
                        .args
                        .first()
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    if let Some(code) = code {
                        let mut found = Vec::new();
                        extract_translatable_calls(&code, &mut found);
                        extract_character_names(&code, &mut found);
                        extract_python_code_strings(&code, &mut found);
                        for s in found {
                            ctx.add_ui_string(&s);
                        }
                    }
                }
                _ => {}
            }
            let (args, fields, state_raw) = {
                let b = o.borrow();
                (b.args.clone(), b.fields.clone(), b.state_raw.clone())
            };
            for a in &args {
                visit_ast(a, ctx, visited);
            }
            for (_, f) in &fields {
                visit_ast(f, ctx, visited);
            }
            if let Some(state) = &state_raw {
                visit_ast(state, ctx, visited);
            }
        }
        _ => {}
    }
}

fn contains_japanese(text: &str) -> bool {
    text.chars().any(|c| {
        let o = c as u32;
        (0x3000..=0x30FF).contains(&o)
            || (0x3400..=0x9FFF).contains(&o)
            || (0xF900..=0xFAFF).contains(&o)
            || (0xFF00..=0xFFEF).contains(&o)
    })
}

// Pull Japanese string literals out of arbitrary Ren'Py Python code/data
// assignments (for example `TOUCH_TUT2 = [("...", "...", 400, 140)]`).
// Numbers and identifiers are untouched, and translating a literal through
// Ren'Py's string table doesn't mutate the underlying Python values.
fn extract_python_code_strings(code: &str, out: &mut Vec<String>) {
    let b = code.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'#' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let starts_string = matches!(b[i], b'"' | b'\'')
            || (matches!(b[i], b'r' | b'R' | b'u' | b'U')
                && i + 1 < b.len()
                && matches!(b[i + 1], b'"' | b'\''));
        if !starts_string {
            i += 1;
            continue;
        }
        let triple = matches!(b[i], b'"' | b'\'')
            && i + 2 < b.len()
            && b[i + 1] == b[i]
            && b[i + 2] == b[i];
        let line_start = code[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let before = code[line_start..i].trim();
        if let Some((lit, consumed)) = parse_python_string(&b[i..]) {
            let is_docstring = triple
                && (before.is_empty()
                    || before.ends_with(':')
                    || before.ends_with("else")
                    || before.ends_with("try"));
            if !is_docstring && !lit.trim().is_empty() && contains_japanese(&lit) {
                out.push(lit);
            }
            i += consumed;
        } else {
            i += 1;
        }
    }
}

// Scan Python expression source for `_("...")`, `__("...")`, `___("...")`,
// `_p("...")` translatable string literals.
fn extract_translatable_calls(code: &str, out: &mut Vec<String>) {
    let bytes = code.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'_' {
            i += 1;
            continue;
        }
        let prev_ok = i == 0
            || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if !prev_ok {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < bytes.len() && bytes[j] == b'_' {
            j += 1;
        }
        let underscores = j - i;
        let is_p = j < bytes.len() && bytes[j] == b'p';
        if is_p {
            j += 1;
        }
        if !(underscores >= 1 && underscores <= 3) && !is_p {
            i = j.max(i + 1);
            continue;
        }
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'(' {
            i = j.max(i + 1);
            continue;
        }
        j += 1;
        let mut value = String::new();
        let mut parsed_any = false;
        loop {
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            if bytes[j] == b')' {
                break;
            }
            if let Some((lit, next)) = parse_python_string(&bytes[j..]) {
                value.push_str(&lit);
                parsed_any = true;
                j += next;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b')' {
                    break;
                }
                // Adjacent string literals concatenate.
                if j < bytes.len()
                    && matches!(bytes[j], b'"' | b'\'' | b'r' | b'R' | b'u' | b'U')
                {
                    continue;
                }
                break;
            }
            break;
        }
        if parsed_any {
            if is_p {
                // _p strips line breaks and joins paragraphs; keep as-is
                // except avoid adding empty placeholder strings.
            }
            if !value.trim().is_empty() {
                out.push(value);
            }
        }
        i = j.max(i + 1);
    }
}

// Extract literal name arguments from Ren'Py character definitions such as
// `Character("奏太", color=...)` and `ADVCharacter(name="...", ...)`. Ren'Py
// translates character names through the string translation table.
fn extract_character_names(code: &str, out: &mut Vec<String>) {
    let bytes = code.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let ident = &code[start..i];
        if !ident.to_ascii_lowercase().ends_with("character") {
            continue;
        }
        let mut j = i;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'(' {
            continue;
        }
        j += 1;
        loop {
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= bytes.len() {
                break;
            }
            // Skip a `name ... =` keyword prefix if present.
            if bytes[j..].starts_with(b"name") {
                let mut k = j + 4;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'=' {
                    j = k + 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                }
            }
            if let Some((lit, consumed)) = parse_python_string(&bytes[j..]) {
                if !lit.trim().is_empty() {
                    out.push(lit);
                }
                let _ = consumed;
            }
            break;
        }
    }
}

// Parse one Python string literal at the start of `b`; returns (value, bytes consumed).
fn parse_python_string(b: &[u8]) -> Option<(String, usize)> {
    let mut i = 0usize;
    let mut raw = false;
    if i < b.len() && matches!(b[i], b'r' | b'R') {
        raw = true;
        i += 1;
    } else if i < b.len() && matches!(b[i], b'u' | b'U') {
        i += 1;
    }
    if i >= b.len() || !matches!(b[i], b'"' | b'\'') {
        return None;
    }
    let quote = b[i];
    let triple = i + 2 < b.len() && b[i + 1] == quote && b[i + 2] == quote;
    i += if triple { 3 } else { 1 };
    let mut out = String::new();
    while i < b.len() {
        if triple {
            if i + 2 < b.len() && b[i] == quote && b[i + 1] == quote && b[i + 2] == quote {
                return Some((out, i + 3));
            }
        } else if b[i] == quote {
            return Some((out, i + 1));
        }
        if b[i] == b'\\' && !raw {
            i += 1;
            if i >= b.len() {
                break;
            }
            let ch = b[i] as char;
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'a' => out.push('\x07'),
                'b' => out.push('\x08'),
                'f' => out.push('\x0c'),
                'v' => out.push('\x0b'),
                '\\' => out.push('\\'),
                '\'' => out.push('\''),
                '"' => out.push('"'),
                '\n' => {}
                _ => out.push(ch),
            }
            i += 1;
        } else {
            let rest = &b[i..];
            let s = std::str::from_utf8(rest).ok()?;
            let ch = s.chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

fn script_rel_from_entry(entry: &str) -> String {
    let mut rel = entry.replace('\\', "/");
    if rel.ends_with(".rpyc") {
        rel.truncate(rel.len() - 1);
    } else if !rel.ends_with(".rpy") {
        rel.push_str(".rpy");
    }
    format!("renpy/{rel}")
}

fn extract_from_rpyc(
    bytes: &[u8],
    fallback_entry: &str,
    ctx: &mut ExtractCtx,
) {
    let Some(data) = rpyc_slot(bytes, 2).or_else(|| rpyc_slot(bytes, 1)) else {
        return;
    };
    let Ok(value) = parse_pickle(&data) else {
        return;
    };
    let Some(stmts) = (match &value {
        PVal::Tuple(t) => t.get(1).cloned(),
        _ => None,
    }) else {
        return;
    };
    ctx.fallback_file = script_rel_from_entry(fallback_entry);
    let mut visited = HashSet::new();
    visit_ast(&stmts, ctx, &mut visited);
}

fn loose_rpyc_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut list: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    list.sort();
    for path in list {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if path.is_dir() {
            if name == "tl" || name == "cache" || name == "saves" {
                continue;
            }
            loose_rpyc_files(&path, out);
        } else if name.ends_with(".rpyc") {
            out.push(path);
        }
    }
}

/// Detect whether a `.rpyc` entry belongs to the game (skip existing tl packs).
fn is_game_script_entry(name: &str) -> bool {
    let lower = name.replace('\\', "/").to_ascii_lowercase();
    lower.ends_with(".rpyc")
        && !lower.starts_with("tl/")
        && !lower.contains("/tl/")
        && !lower.ends_with(".rpymc")
}

/// Data files commonly used by Ren'Py games for dialogue/captions (e.g. CSV
/// voice tables or JSON data). Strings found there are displayed through
/// Ren'Py's text system, so extracting Japanese cells into the string table
/// lets translations apply without rewriting the data file or archive.
fn is_game_data_entry(name: &str) -> bool {
    let lower = name.replace('\\', "/").to_ascii_lowercase();
    if lower.starts_with("tl/")
        || lower.contains("/tl/")
        || lower.starts_with("cache/")
        || lower.starts_with("saves/")
    {
        return false;
    }
    let ext = lower.rsplit('.').next().unwrap_or("");
    matches!(ext, "csv" | "tsv" | "json" | "yaml" | "yml")
}

fn collect_data_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut list: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    list.sort();
    for path in list {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if path.is_dir() {
            if name.starts_with('.')
                || name == "tl"
                || name == "cache"
                || name == "saves"
                || name == "renpy"
            {
                continue;
            }
            collect_data_files(&path, out);
        } else if path.is_file() && !name.starts_with('.') && is_game_data_entry(&name) {
            out.push(path);
        }
    }
}

fn split_csv_cells(text: &str, delimiter: char) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(ch);
            }
            continue;
        }
        match ch {
            '"' if cur.is_empty() => in_quotes = true,
            c if c == delimiter => {
                cells.push(std::mem::take(&mut cur));
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                cells.push(std::mem::take(&mut cur));
            }
            '\n' => {
                cells.push(std::mem::take(&mut cur));
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() || !cells.is_empty() {
        cells.push(cur);
    }
    cells
}

fn collect_json_strings(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) => {
            if contains_japanese(s) {
                out.push(s.clone());
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_json_strings(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values() {
                collect_json_strings(v, out);
            }
        }
        _ => {}
    }
}

fn extract_data_strings(text: &str, rel: &str, out: &mut Vec<String>) {
    let lower = rel.to_ascii_lowercase();
    let text = text.trim_start_matches('\u{feff}');
    if lower.ends_with(".csv") || lower.ends_with(".tsv") {
        let delim = if lower.ends_with(".tsv") { '\t' } else { ',' };
        for cell in split_csv_cells(text, delim) {
            if contains_japanese(&cell) {
                out.push(cell);
            }
        }
    } else if lower.ends_with(".json") {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
            collect_json_strings(&value, out);
        }
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((_, right)) = line.split_once(':') else {
                continue;
            };
            let mut val = right.trim();
            if let Some(stripped) = val.strip_prefix("- ") {
                val = stripped.trim();
            }
            if val.len() >= 2
                && ((val.starts_with('"') && val.ends_with('"'))
                    || (val.starts_with('\'') && val.ends_with('\'')))
            {
                val = &val[1..val.len() - 1];
            }
            if contains_japanese(val) {
                out.push(val.to_string());
            }
        }
    }
}

/// Extract Ren'Py dialogue, menu captions, and `_()` UI strings.
pub fn extract_renpy(root: &Path) -> Result<StringTable> {
    let game_dir = root.join("game");
    if !game_dir.is_dir() {
        bail!("no game/ folder found at {}", game_dir.display());
    }
    let mut ctx = ExtractCtx {
        strings: Vec::new(),
        seen_keys: HashSet::new(),
        seen_ui: HashSet::new(),
        fallback_file: "renpy/script.rpy".into(),
    };

    let mut archive_paths: Vec<PathBuf> = std::fs::read_dir(&game_dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .map(|x| x.eq_ignore_ascii_case("rpa"))
                    .unwrap_or(false)
        })
        .collect();
    archive_paths.sort();

    let mut any_script = false;
    for archive_path in &archive_paths {
        let Ok(index) = parse_rpa(archive_path) else {
            continue;
        };
        let mut names: Vec<String> = index
            .entries
            .keys()
            .filter(|name| is_game_script_entry(name))
            .cloned()
            .collect();
        names.sort();
        for name in names {
            let Some(chunks) = index.entries.get(&name) else {
                continue;
            };
            let Ok(bytes) = read_rpa_entry(archive_path, chunks) else {
                continue;
            };
            any_script = true;
            extract_from_rpyc(&bytes, &name, &mut ctx);
        }

        let mut data_names: Vec<String> = index
            .entries
            .keys()
            .filter(|name| is_game_data_entry(name))
            .cloned()
            .collect();
        data_names.sort();
        for name in data_names {
            let Some(chunks) = index.entries.get(&name) else {
                continue;
            };
            let Ok(bytes) = read_rpa_entry(archive_path, chunks) else {
                continue;
            };
            // Keep extraction bounded for unexpectedly huge data files.
            if bytes.len() > 16 * 1024 * 1024 {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            let mut found = Vec::new();
            extract_data_strings(text, &name, &mut found);
            for item in found {
                ctx.add_ui_string(&item);
            }
        }
    }

    let mut loose = Vec::new();
    loose_rpyc_files(&game_dir, &mut loose);
    loose.sort();
    // Prefer loose scripts over archive duplicates by processing them first
    // would be nicer, but seen_keys already de-dupes identical identifiers.
    for path in loose {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&game_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        any_script = true;
        extract_from_rpyc(&bytes, &rel, &mut ctx);
    }

    let mut data_files = Vec::new();
    collect_data_files(&game_dir, &mut data_files);
    data_files.sort();
    for path in data_files {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.len() > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let rel = path
            .strip_prefix(&game_dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .into_owned();
        let mut found = Vec::new();
        extract_data_strings(text, &rel, &mut found);
        for item in found {
            ctx.add_ui_string(&item);
        }
    }

    if !any_script {
        bail!(
            "no Ren'Py compiled scripts (*.rpyc) found in {}",
            game_dir.display()
        );
    }

    Ok(StringTable {
        game_name: root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        engine: "Ren'Py".into(),
        language: "ja".into(),
        encryption: None,
        strings: ctx.strings,
    })
}

// ─── Apply ───────────────────────────────────────────────────────────────

fn quote_renpy(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x07' => out.push_str("\\a"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\x0b' => out.push_str("\\v"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn load_sources_for_apply(backup_dir: &Path) -> HashMap<String, String> {
    let path = backup_dir
        .parent()
        .map(|p| p.join("strings.jsonl"))
        .unwrap_or_default();
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(key) = value.get("key").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(source) = value.get("source").and_then(|v| v.as_str()) else {
            continue;
        };
        out.insert(key.to_string(), source.to_string());
    }
    out
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into())
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Loose Ren'Py helper written next to the translation pack. Ren'Py's string
/// table only does exact lookups, so UI text assembled at runtime from
/// translated fragments, `%` format templates, and literal concatenation needs
/// a compositional fallback. This installs one on `StringTranslator.translate`
/// without touching any original script or archive file.
const LANGUAGE_HELPER: &str = r##"

# Runtime helper: Ren'Py's string table only matches complete strings. UI text
# is often assembled at runtime from translated fragments and %-format
# templates, so translate those compositions using the same table.
init 999 python:

    def _mima_install_string_composition():
        import re
        import renpy.translation

        cls = renpy.translation.StringTranslator
        original = cls.translate
        if getattr(original, "_mima_compositional", False):
            return

        fmt_re = re.compile(
            r"%(?:\([^)]+\))?[#0\- +]*(?:\*|\d+)?(?:\.(?:\*|\d+))?[hlL]?([diouxXeEfFgGcrsa%])"
        )

        def has_jp(s):
            for c in s:
                o = ord(c)
                if (0x3000 <= o <= 0x30FF) or (0x3400 <= o <= 0x9FFF) or (0xF900 <= o <= 0xFAFF) or (0xFF00 <= o <= 0xFFEF):
                    return True
            return False

        def needs_jp(s):
            for c in s:
                o = ord(c)
                if 0x3040 <= o <= 0x30FF:
                    if o == 0x30FB:
                        continue
                    return True
                if 0x3400 <= o <= 0x9FFF or 0xF900 <= o <= 0xFAFF:
                    return True
                if 0xFF21 <= o <= 0xFF3A or 0xFF41 <= o <= 0xFF5A:
                    return True
            return False

        def parse_format(template):
            parts = []
            pos = 0
            count = 0
            for m in fmt_re.finditer(template):
                if m.start() < pos:
                    continue
                lit = template[pos:m.start()]
                if lit:
                    parts.append((0, lit, None))
                conv = m.group(1)
                spec = m.group(0)
                pos = m.end()
                if conv == "%":
                    parts.append((0, "%", None))
                    continue
                if "*" in spec:
                    return None
                parts.append((1, spec, conv))
                count += 1
            if pos < len(template):
                lit = template[pos:]
                if lit:
                    parts.append((0, lit, None))
            merged = []
            for kind, val, conv in parts:
                if kind == 0 and merged and merged[-1][0] == 0:
                    merged[-1] = (0, merged[-1][1] + val, None)
                else:
                    merged.append((kind, val, conv))
            if count == 0:
                return None
            return merged

        def make_regex(tokens):
            out = [r"\A"]
            for kind, val, conv in tokens:
                if kind == 0:
                    out.append(re.escape(val))
                elif conv in "diu":
                    out.append(r"(\s*[-+]?\d+)")
                elif conv in "oxX":
                    out.append(r"(\s*(?:[-+]?0[xX])?[0-9a-fA-F]+)")
                elif conv in "eEfFgG":
                    out.append(r"(\s*[-+]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][-+]?\d+)?)")
                elif conv == "c":
                    out.append(r"(.)")
                else:
                    out.append(r"(.*?)")
            out.append(r"\Z")
            return re.compile("".join(out), re.DOTALL)

        def build_state(translations):
            templates = []
            literal_index = {}
            for old, new in list(translations.items()):
                if not isinstance(old, str) or not isinstance(new, str):
                    continue
                if not old or old == new or not has_jp(old):
                    continue
                old_tokens = parse_format(old)
                if old_tokens is not None:
                    new_tokens = parse_format(new)
                    if new_tokens is None:
                        continue
                    old_count = sum(1 for k, _, _ in old_tokens if k == 1)
                    new_count = sum(1 for k, _, _ in new_tokens if k == 1)
                    if old_count != new_count:
                        continue
                    literal_len = sum(len(v) for k, v, _ in old_tokens if k == 0)
                    if literal_len == 0 or not any(v.strip() for k, v, _ in old_tokens if k == 0):
                        continue
                    prefix = old_tokens[0][1] if old_tokens[0][0] == 0 else ""
                    suffix = old_tokens[-1][1] if old_tokens[-1][0] == 0 else ""
                    templates.append({
                        "regex": make_regex(old_tokens),
                        "prefix": prefix,
                        "suffix": suffix,
                        "new_tokens": new_tokens,
                        "literal_len": literal_len,
                        "old_len": len(old),
                    })
                else:
                    literal_index.setdefault(old[0], []).append((old, new))
            templates.sort(key=lambda t: (-t["literal_len"], -t["old_len"]))
            for cands in literal_index.values():
                cands.sort(key=lambda p: -len(p[0]))
            return {
                "templates": templates,
                "literals": literal_index,
                "cache": {},
            }

        def get_state(stl):
            n = len(stl.translations)
            cached = getattr(stl, "_mima_composition_state", None)
            if cached is not None and cached[0] == n:
                return cached[1]
            data = build_state(stl.translations)
            try:
                stl._mima_composition_state = (n, data)
            except Exception:
                pass
            return data

        def lookup_exact(stl, text):
            new = stl.translations.get(text)
            if new is not None and new != text:
                return new
            if "{#" in text:
                notags = re.sub(r"\{\#.*?\}", "", text)
                new = stl.translations.get(notags)
                if new is not None and new != notags:
                    return new
            return None

        def render_template(stl, data, tpl, text, depth, stack):
            if tpl["prefix"] and not text.startswith(tpl["prefix"]):
                return None
            if tpl["suffix"] and not text.endswith(tpl["suffix"]):
                return None
            m = tpl["regex"].match(text)
            if not m:
                return None
            groups = m.groups()
            out = []
            gi = 0
            for kind, val, conv in tpl["new_tokens"]:
                if kind == 0:
                    out.append(val)
                else:
                    if gi >= len(groups):
                        return None
                    v = groups[gi]
                    gi += 1
                    if conv in "sra" and v and has_jp(v):
                        v = translate_text(stl, data, v, depth + 1, stack)
                    out.append(v)
            res = "".join(out)
            return res if res != text else None

        def translate_text(stl, data, text, depth, stack):
            if not isinstance(text, str) or not text or not has_jp(text):
                return text
            exact = lookup_exact(stl, text)
            if exact is not None:
                return exact
            if depth > 8:
                return text
            cache = data["cache"]
            if text in cache:
                return cache[text]
            if text in stack:
                return text
            stack.add(text)
            try:
                for tpl in data["templates"]:
                    res = render_template(stl, data, tpl, text, depth, stack)
                    if res is not None:
                        cache[text] = res
                        return res
                res = segment_literals(stl, data, text, depth, stack)
                if res != text:
                    cache[text] = res
                    return res
            finally:
                stack.discard(text)
            cache[text] = text
            return text

        def segment_literals(stl, data, text, depth, stack):
            matches = []
            i = 0
            n = len(text)
            templates = data["templates"]
            literals = data["literals"]
            while i < n:
                rest = text[i:]
                hit = None
                for tpl in templates:
                    if tpl["prefix"] and not rest.startswith(tpl["prefix"]):
                        continue
                    if tpl["suffix"] and not rest.endswith(tpl["suffix"]):
                        continue
                    res = render_template(stl, data, tpl, rest, depth, stack)
                    if res is not None:
                        hit = (i, n, res)
                        break
                if hit is not None:
                    matches.append(hit)
                    break
                cands = literals.get(text[i])
                matched = None
                if cands:
                    for old, new in cands:
                        if text.startswith(old, i):
                            matched = (i, i + len(old), new)
                            break
                if matched is not None:
                    matches.append(matched)
                    i = matched[1]
                else:
                    i += 1
            if not matches:
                return text
            out = []
            last = 0
            for start, end, new in matches:
                gap = text[last:start]
                if gap:
                    gap_res = translate_text(stl, data, gap, depth + 1, stack)
                    if gap_res == gap:
                        if needs_jp(gap):
                            return text
                        out.append(gap)
                    else:
                        out.append(gap_res)
                out.append(new)
                last = end
            tail = text[last:]
            if tail:
                tail_res = translate_text(stl, data, tail, depth + 1, stack)
                if tail_res == tail:
                    if needs_jp(tail):
                        return text
                    out.append(tail)
                else:
                    out.append(tail_res)
            res = "".join(out)
            return res if res != text else text

        def composed_translate(self, old):
            result = original(self, old)
            if not isinstance(old, str) or not old or result != old:
                return result
            try:
                data = get_state(self)
                return translate_text(self, data, old, 0, set())
            except Exception:
                return result

        composed_translate._mima_compositional = True
        cls.translate = composed_translate


    _mima_install_string_composition()
"##;

/// Write the current translations as a loose Ren'Py translation pack under
/// `game/tl/mima/`, plus a small `game/mima_language.rpy` that selects it.
pub fn apply_renpy(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
) -> Result<crate::apply::ApplyReport> {
    let sources = load_sources_for_apply(backup_dir);
    let mut say_blocks: BTreeMap<String, String> = BTreeMap::new();
    let mut say_sources: BTreeMap<String, String> = BTreeMap::new();
    let mut ui_rows: BTreeMap<String, String> = BTreeMap::new();

    for (key, text) in translations {
        if text.trim().is_empty() {
            continue;
        }
        let Some((_, rest)) = key.split_once('#') else {
            continue;
        };
        if let Some((identifier, lead, prefix)) = parse_say_key(rest) {
            let code = quote_renpy(text);
            let say_line = if lead.is_empty() {
                code
            } else {
                format!("{lead} {code}")
            };
            let mut block = String::new();
            for line in prefix.split('\n') {
                if !line.trim().is_empty() {
                    block.push_str("    ");
                    block.push_str(line.trim());
                    block.push('\n');
                }
            }
            block.push_str("    ");
            block.push_str(&say_line);
            block.push('\n');
            if let Some(src) = sources.get(key) {
                say_sources.insert(identifier.clone(), src.clone());
            }
            say_blocks.insert(identifier, block);
        } else if let Some(hash) = rest.strip_prefix("str:") {
            let _ = hash;
            if let Some(old) = sources.get(key) {
                ui_rows.insert(old.clone(), text.clone());
            }
        }
    }

    if say_blocks.is_empty() && ui_rows.is_empty() {
        return Ok(crate::apply::ApplyReport {
            applied: 0,
            files: 0,
        });
    }

    let mut out = String::from("# Generated by Mima. Do not edit by hand.\n");
    if !ui_rows.is_empty() {
        out.push_str(&format!("translate {TRANSLATION_LANGUAGE} strings:\n\n"));
        for (old, new) in &ui_rows {
            out.push_str(&format!("    old {}\n", quote_renpy(old)));
            out.push_str(&format!("    new {}\n\n", quote_renpy(new)));
        }
    }
    for (id, block) in &say_blocks {
        if let Some(src) = say_sources.get(id) {
            let one_line = src.replace('\r', "\\r").replace('\n', "\\n");
            out.push_str(&format!("# {id}: {one_line}\n"));
        }
        out.push_str(&format!("translate {TRANSLATION_LANGUAGE} {id}:\n\n"));
        out.push_str(block);
        out.push('\n');
    }

    let lang_code = format!(
        "# Generated by Mima.\ndefine config.language = \"{TRANSLATION_LANGUAGE}\"\n{LANGUAGE_HELPER}"
    );
    let rel_script = format!("game/tl/{TRANSLATION_LANGUAGE}/mima.rpy");
    let rel_lang = format!("game/{LANGUAGE_FILE}");
    let script_path = root.join(&rel_script);
    let lang_path = root.join(&rel_lang);

    let mut touched: Vec<String> = Vec::new();
    let mut created: Vec<String> = Vec::new();
    let existing = crate::apply::applied_files(backup_dir);

    for (path, rel, content) in [
        (&script_path, &rel_script, out.as_bytes()),
        (&lang_path, &rel_lang, lang_code.as_bytes()),
    ] {
        let manifest_key = format!("root:{rel}");
        if path.exists() && !existing.iter().any(|f| f == &manifest_key) {
            crate::apply::backup_root_file(root, path, backup_dir)?;
            touched.push(manifest_key.clone());
        } else if !path.exists() {
            created.push(manifest_key.clone());
        }
        write_atomic(path, content)?;
        // Drop any stale compiled bytecode next to our loose script.
        let compiled = path.with_extension("rpyc");
        if compiled.is_file() {
            let _ = std::fs::remove_file(&compiled);
        }
    }

    let applied = say_blocks.len() + ui_rows.len();
    crate::apply::save_manifest(backup_dir, &touched)?;
    crate::apply::record_created_files(backup_dir, &created)?;
    let files = touched.len() + created.len();
    Ok(crate::apply::ApplyReport { applied, files })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_csv_and_json_data_strings_only() {
        let mut out = Vec::new();
        extract_data_strings(
            "voice_file,touch,dialogue_text\nmitsuki_01,T01,\"おはよう、\"\"そうたくん\"\"\"\n",
            "data/voices.csv",
            &mut out,
        );
        assert_eq!(out, vec!["おはよう、\"そうたくん\"".to_string()]);
        let mut json_out = Vec::new();
        extract_data_strings(
            r#"{"id": "T01", "label": "あいう", "en": "Hello"}"#,
            "data/lines.json",
            &mut json_out,
        );
        assert_eq!(json_out, vec!["あいう".to_string()]);
    }

    #[test]
    fn language_file_installs_composition_helper() {
        let code = format!(
            "# Generated by Mima.\ndefine config.language = \"{TRANSLATION_LANGUAGE}\"\n{LANGUAGE_HELPER}"
        );
        assert!(code.contains("define config.language = \"mima\""));
        assert!(code.contains("StringTranslator"));
        assert!(code.contains("_mima_install_string_composition()"));
    }

    #[test]
    fn keeps_renpy_tags_and_variables() {
        assert_eq!(
            keep_tokens("Hello {b}[name]{/b}!"),
            vec!["{b}".to_string(), "{/b}".to_string(), "[name]".to_string()]
        );
    }

    #[test]
    fn extracts_underscore_calls() {
        let mut out = Vec::new();
        extract_translatable_calls(
            "textbutton _(\"Start\") action Start() _p('{i}Two\\nlines{/i}')",
            &mut out,
        );
        assert_eq!(out, vec!["Start".to_string(), "{i}Two\nlines{/i}".to_string()]);
    }

    #[test]
    fn extracts_character_names() {
        let mut out = Vec::new();
        extract_translatable_calls(
            "define sota = Character(\"奏太\", color=\"#CCDDFF\", who_underline=True)",
            &mut out,
        );
        extract_character_names(
            "define sota = Character(\"奏太\", color=\"#CCDDFF\", who_underline=True) define x = ADVCharacter(name='Ｍｉｋｕ')",
            &mut out,
        );
        assert!(out.contains(&"奏太".to_string()));
        assert!(out.contains(&"Ｍｉｋｕ".to_string()));
    }

    #[test]
    fn extracts_japanese_python_data_strings_only() {
        let mut out = Vec::new();
        extract_python_code_strings(
            r#"TOUCH_TUT2 = [("① 部位をえらぶ", "説明\n二行目", 400, 140)]
# "コメント"
X = "English""#,
            &mut out,
        );
        assert_eq!(
            out,
            vec!["① 部位をえらぶ".to_string(), "説明\n二行目".to_string()]
        );
    }

    #[test]
    fn extracts_screen_language_japanese_literals() {
        let mut out = Vec::new();
        scan_sl_value_strings(
            &PVal::List(Rc::new(RefCell::new(vec![
                PVal::Str(Rc::from("\"とじる\"")),
                PVal::Str(Rc::from("'Solid(\"#fff\")'")),
                PVal::Str(Rc::from("\"——肩がほぐれた——\"")),
            ]))),
            &mut out,
        );
        assert_eq!(
            out,
            vec!["とじる".to_string(), "——肩がほぐれた——".to_string()]
        );
    }

    #[test]
    fn apply_renpy_writes_voice_blocks_with_source_comment() {
        let root = std::env::temp_dir().join(format!(
            "mima-renpy-apply-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let backup = root.join(".mima").join("backup");
        std::fs::create_dir_all(&backup).unwrap();
        let key = "renpy/script.rpy#say:rel_h4_fake_2fe5235d|w=6d697473756b69|p=766f6963652022617564696f2f766f6963652f6d697473756b692f6d697473756b695f6431365f30355f3030352e77617622";
        let source = "ん……っ、あ……ふかい……♡";
        let row = serde_json::json!({"key": key, "source": source, "translation": "\"Nn... ah... deep... ♡\""});
        std::fs::write(
            root.join(".mima").join("strings.jsonl"),
            format!("{row}\n"),
        )
        .unwrap();
        let translations = vec![(
            key.to_string(),
            "\"Nn... ah... deep... ♡\"".to_string(),
        )];
        let report = apply_renpy(&root, &translations, &backup).unwrap();
        assert_eq!(report.applied, 1);
        let out = std::fs::read_to_string(root.join("game/tl/mima/mima.rpy")).unwrap();
        assert!(out.contains(&format!("# rel_h4_fake_2fe5235d: {source}")));
        assert!(out.contains("translate mima rel_h4_fake_2fe5235d:"));
        assert!(out.contains("voice \"audio/voice/mitsuki/mitsuki_d16_05_005.wav\""));
        assert!(out.contains("mitsuki \"\\\"Nn... ah... deep... ♡\\\"\""));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_simple_pickle_dict_and_list() {
        // pickle protocol 5: {"a": [1, 2]}
        let data = [
            0x80, 0x05, b'}', b'(', 0x8c, 1, b'a', b']', b'(', b'K', 1, b'K', 2, b'e', b'u', b'.',
        ];
        let value = parse_pickle(&data).unwrap();
        let PVal::Dict(d) = value else { panic!("not dict") };
        let d = d.borrow();
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].0.as_str(), Some("a"));
        let list = d[0].1.as_list().unwrap();
        assert_eq!(list[0].as_i64(), Some(1));
        assert_eq!(list[1].as_i64(), Some(2));
    }
}
