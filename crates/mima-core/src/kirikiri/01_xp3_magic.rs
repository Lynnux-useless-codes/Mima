const XP3_MAGIC: &[u8] = b"XP3\r\n \n\x1a\x8b\x67\x01";
const XP3_HEADER_MIN: u64 = 0x28;
const XP3_SEGMENT_SIZE: usize = 28;
/// Per-entry flag used by protected XP3 archives whose payloads are
/// encrypted. Mima decrypts these on read.
const XP3_ENCRYPTED_FLAG: u32 = 0x8000_0000;
/// Marker entry shipped by protected XP3 archives.
const XP3_PROTECTED_MARKER: &str = "This is a protected archive";
/// Human-readable protection type shown next to the project name.
pub const PROTECTED_XP3_LABEL: &str = "Protected XP3";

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

fn entry_is_encrypted(entry: &Xp3Entry) -> bool {
    entry.info_flags & XP3_ENCRYPTED_FLAG != 0
}

/// Cipher id of the protected text-script container
/// (`FE FE <mode> FF FE ...`), if present.
fn protected_script_mode(bytes: &[u8]) -> Option<u8> {
    (bytes.len() >= 5
        && bytes[0] == 0xFE
        && bytes[1] == 0xFE
        && bytes[3] == 0xFF
        && bytes[4] == 0xFE)
        .then_some(bytes[2])
}

/// XOR the UTF-16 code units of cipher mode 1. The transform is an
/// involution, so the same function encodes and decodes.
fn cipher_script_word(x: u16) -> u16 {
    let shifted = x.wrapping_shl(1);
    (((x >> 1) ^ shifted) & 0x5555) ^ shifted
}

/// Decode the extra text-script container used by protected XP3 archives.
///
/// `.ks` / `.tjs` payloads start with `FE FE <cipher> FF FE`: two marker bytes,
/// a cipher id, and a raw UTF-16LE BOM. The remaining UTF-16 code units are
/// bit-permuted with an involution:
/// `f(x) = (((x >> 1) ^ (x << 1)) & 0x5555) ^ (x << 1)`.
/// Our game (and this format) uses cipher 1.
fn decode_protected_script(bytes: Vec<u8>) -> Result<Vec<u8>> {
    let Some(mode) = protected_script_mode(&bytes) else {
        return Ok(bytes);
    };
    if mode != 1 {
        bail!("unsupported protected-script cipher mode {mode}");
    }
    let payload = &bytes[5..];
    if payload.len() % 2 != 0 {
        bail!("truncated protected-script payload");
    }
    let mut out = Vec::with_capacity(bytes.len() - 3);
    out.extend_from_slice(&[0xFF, 0xFE]);
    for chunk in payload.chunks_exact(2) {
        let x = u16::from_le_bytes([chunk[0], chunk[1]]);
        out.extend_from_slice(&cipher_script_word(x).to_le_bytes());
    }
    Ok(out)
}

/// Encode decrypted UTF-16LE script bytes back into the protected container
/// expected by `read_entry_data`.
fn encode_protected_script(bytes: &[u8], mode: u8) -> Result<Vec<u8>> {
    if mode != 1 {
        bail!("unsupported protected-script cipher mode {mode}");
    }
    if !bytes.starts_with(&[0xFF, 0xFE]) || (bytes.len() - 2) % 2 != 0 {
        bail!("protected script content is not UTF-16LE with BOM");
    }
    let mut out = Vec::with_capacity(bytes.len() + 3);
    out.extend_from_slice(&[0xFE, 0xFE, mode, 0xFF, 0xFE]);
    for chunk in bytes[2..].chunks_exact(2) {
        let x = u16::from_le_bytes([chunk[0], chunk[1]]);
        out.extend_from_slice(&cipher_script_word(x).to_le_bytes());
    }
    Ok(out)
}

/// Detect protected XP3 archives whose payloads are XOR-encoded on disk.
///
/// Returns a human-readable encryption type (currently `Protected XP3`) when
/// any root-level archive uses protected entries / the protected-archive
/// marker, or `None` otherwise. The xp3dec.tpm XOR filter is supported
/// transparently and is not reported.
pub fn detect_kirikiri_encryption(root: &Path) -> Option<String> {
    let mut found = false;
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
        if index.entries.iter().any(|entry| {
            entry_is_encrypted(entry) || entry.name.contains(XP3_PROTECTED_MARKER)
        }) {
            found = true;
            break;
        }
    }
    found.then(|| PROTECTED_XP3_LABEL.to_string())
}

/// Read an entry and undo only the archive-level transforms (XP3 protection
/// XOR and optional xp3dec.tpm filter), leaving the inner script container
/// intact. Needed when rebuilding to know whether an original entry was a
/// protected script container.
/// Per-archive encryption summary for MCP/diagnostics.
#[derive(Debug, Clone, Default)]
pub struct Xp3ArchiveEncryptionInfo {
    pub name: String,
    pub readable: bool,
    pub entries: usize,
    pub protected_entries: usize,
    pub protected_scripts: usize,
    pub protected_assets: usize,
    pub marker: bool,
    pub protected: bool,
    pub script_cipher_modes: Vec<u8>,
}

/// Encryption summary across the root-level XP3 archives.
#[derive(Debug, Clone, Default)]
pub struct Xp3EncryptionInfo {
    pub archives: Vec<Xp3ArchiveEncryptionInfo>,
    /// Any archive has protected entries/marker.
    pub protected: bool,
    /// Script-container cipher modes found in protected script entries.
    pub script_cipher_modes: Vec<u8>,
}

fn is_protected_script_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".ks") || lower.ends_with(".tjs")
}

