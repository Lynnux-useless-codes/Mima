pub const KSD_HEADER: [u8; 5] = [0xFE, 0xFE, 0x02, 0xFF, 0xFE];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KiriKiriStyle {
    /// Use CRLF line endings (typical for KiriKiri save data).
    pub crlf: bool,
    /// Spaces per indentation level (usually 1).
    pub indent: usize,
    /// Preserve a trailing newline after the closing bracket.
    pub trailing_newline: bool,
}

impl Default for KiriKiriStyle {
    fn default() -> Self {
        Self {
            crlf: true,
            indent: 1,
            trailing_newline: false,
        }
    }
}

pub fn is_kirikiri_save(bytes: &[u8]) -> bool {
    bytes.len() >= 21 && bytes[..5] == KSD_HEADER
}

fn looks_like_ksd_header(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFE
}

/// Decode a KiriKiri `.ksd`/`.kdt` file into a JSON-like value tree + style.
pub fn decode(bytes: &[u8]) -> Result<(Value, KiriKiriStyle), String> {
    if !looks_like_ksd_header(bytes) {
        return Err("not a KiriKiri save file".into());
    }
    if !is_kirikiri_save(bytes) {
        return Err("unsupported KiriKiri save header".into());
    }
    let compressed_len = u64::from_le_bytes(
        bytes[5..13]
            .try_into()
            .map_err(|_| "bad KiriKiri save header".to_string())?,
    ) as usize;
    let uncompressed_len = u64::from_le_bytes(
        bytes[13..21]
            .try_into()
            .map_err(|_| "bad KiriKiri save header".to_string())?,
    ) as usize;
    if bytes.len() < 21 + compressed_len {
        return Err("KiriKiri save is truncated".into());
    }
    let payload = &bytes[21..21 + compressed_len];
    let mut decoder = ZlibDecoder::new(payload);
    let mut raw = Vec::with_capacity(uncompressed_len.min(64 * 1024 * 1024));
    decoder
        .read_to_end(&mut raw)
        .map_err(|e| format!("KiriKiri zlib decompression failed: {e}"))?;
    if raw.len() != uncompressed_len {
        return Err(format!(
            "KiriKiri save size mismatch (header {uncompressed_len}, got {})",
            raw.len()
        ));
    }
    if raw.len() % 2 != 0 {
        return Err("KiriKiri save UTF-16 payload has an odd byte length".into());
    }
    let units: Vec<u16> = raw
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let text = String::from_utf16(&units)
        .map_err(|_| "KiriKiri save payload is not valid UTF-16LE".to_string())?;
    let style = detect_style(&text);
    let value = parse_tjs(&text)?;
    Ok((value, style))
}

/// Encode a value tree back into a KiriKiri `.ksd`/`.kdt` file.
pub fn encode(root: &Value, style: &KiriKiriStyle) -> Result<Vec<u8>, String> {
    let text = serialize_tjs(root, style);
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut raw = Vec::with_capacity(units.len() * 2);
    for u in units {
        raw.extend_from_slice(&u.to_le_bytes());
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(&raw)
        .map_err(|e| format!("KiriKiri zlib compression failed: {e}"))?;
    let compressed = encoder
        .finish()
        .map_err(|e| format!("KiriKiri zlib compression failed: {e}"))?;
    let mut out = Vec::with_capacity(21 + compressed.len());
    out.extend_from_slice(&KSD_HEADER);
    out.extend_from_slice(&(compressed.len() as u64).to_le_bytes());
    out.extend_from_slice(&(raw.len() as u64).to_le_bytes());
    out.extend_from_slice(&compressed);
    Ok(out)
}

fn detect_style(text: &str) -> KiriKiriStyle {
    let crlf = text.contains("\r\n");
    let trailing_newline = text.ends_with('\n') || text.ends_with('\r');
    let indent = text
        .lines()
        .find_map(|line| {
            let spaces = line.chars().take_while(|c| *c == ' ').count();
            if spaces > 0 && line.chars().any(|c| c != ' ' && c != '\r') {
                Some(spaces)
            } else {
                None
            }
        })
        .unwrap_or(1)
        .clamp(1, 8);
    KiriKiriStyle {
        crlf,
        indent,
        trailing_newline,
    }
}

struct Parser<'a> {
    chars: Vec<char>,
    pos: usize,
    src: &'a str,
}

