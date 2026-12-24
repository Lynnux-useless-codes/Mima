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
    Ok(RpaIndex { entries })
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

