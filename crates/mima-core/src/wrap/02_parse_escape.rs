/// Parse an RPG Maker escape sequence starting at `start` (a backslash).
/// Returns the raw token, its (upper-cased) code, an optional numeric
/// parameter, and the byte offset just past the token.
fn parse_escape(s: &str, start: usize) -> Option<(&str, String, Option<u32>, usize)> {
    let bytes = s.as_bytes();
    if bytes.get(start) != Some(&b'\\') {
        return None;
    }
    let mut j = start + 1;
    let first = *bytes.get(j)?;
    if matches!(
        first,
        b'$' | b'.' | b'|' | b'^' | b'!' | b'<' | b'>' | b'{' | b'}' | b'\\'
    ) {
        return Some((&s[start..j + 1], (first as char).to_string(), None, j + 1));
    }
    if !first.is_ascii_alphabetic() {
        return None;
    }
    // The guard also caps letter codes at two characters so `\acText`
    // tokenizes as `\ac` + `Text`.
    let letters_start = j;
    while j - letters_start < 2
        && bytes
            .get(j)
            .map(|b| b.is_ascii_alphabetic())
            .unwrap_or(false)
    {
        j += 1;
    }
    let code = s[letters_start..j].to_uppercase();
    let mut param = None;
    if bytes.get(j) == Some(&b'[') {
        if let Some(close) = s[j..].find(']') {
            let digits = &s[j + 1..j + close];
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                param = digits.parse::<u32>().ok();
            }
            j += close + 1;
        }
    }
    Some((&s[start..j], code, param, j))
}

fn is_wide(ch: char) -> bool {
    let o = ch as u32;
    (0x1100..=0x11FF).contains(&o)      // Hangul Jamo
        || (0x2E80..=0x303F).contains(&o) // CJK radicals, punctuation
        || (0x3040..=0x30FF).contains(&o) // kana
        || (0x3400..=0x9FFF).contains(&o) // ideographs
        || (0xA960..=0xA97F).contains(&o)
        || (0xAC00..=0xD7FF).contains(&o) // Hangul syllables
        || (0xF900..=0xFAFF).contains(&o)
        || (0xFE30..=0xFE4F).contains(&o)
        || (0xFF00..=0xFFEF).contains(&o) // full-width forms
        || (0x20000..=0x3FFFF).contains(&o)
}

/// Conservative Latin/CJK width estimate when no usable font is available.
fn fallback_em(ch: char) -> f32 {
    if is_wide(ch) {
        return 1.0;
    }
    match ch {
        '\u{3000}' => 1.0,
        ' ' => 0.30,
        'i' | 'l' | 'I' | 'j' | 't' | 'f' | 'r' | '.' | ',' | ':' | ';' | '!' | '|'
        | '\'' | '"' | '`' => 0.30,
        '(' | ')' | '[' | ']' | '{' | '}' | '/' | '\\' | '-' | '+' | '=' | '~' | '^'
        | '<' | '>' => 0.38,
        'm' | 'w' | 'M' | 'W' | '@' => 0.85,
        'A'..='Z' => 0.63,
        '0'..='9' => 0.56,
        _ => 0.55,
    }
}

fn load_font_widths(
    root: &Path,
    font_name: Option<&str>,
    chars: &HashSet<char>,
) -> Option<FontWidths> {
    let dir = root.join("fonts");
    let path = font_name
        .map(|name| dir.join(name))
        .filter(|path| path.is_file())
        .or_else(|| first_font_file(&dir))?;
    let raw = std::fs::read(&path).ok()?;
    let data = decode_font(raw)?;
    let face = ttf_parser::Face::parse(&data, 0).ok()?;
    let units = face.units_per_em() as f32;
    if units <= 0.0 {
        return None;
    }
    let mut em = HashMap::new();
    for &ch in chars {
        if let Some(glyph) = face.glyph_index(ch) {
            if let Some(advance) = face.glyph_hor_advance(glyph) {
                em.insert(ch, advance as f32 / units);
            }
        }
    }
    Some(FontWidths { em })
}

fn first_font_file(dir: &Path) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "ttf" | "otf" | "woff"
                    )
                })
                .unwrap_or(false)
        })
        .collect();
    files.sort_by_key(|path| {
        // Prefer outline fonts over WOFF, then stable name order.
        let rank = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| match e.to_ascii_lowercase().as_str() {
                "ttf" => 0,
                "otf" => 1,
                _ => 2,
            })
            .unwrap_or(3);
        (rank, path.to_string_lossy().into_owned())
    });
    files.into_iter().next()
}

/// RPG Maker MV font from `fonts/gamefont.css`.
fn mv_font_name(data_dir: &Path) -> Option<String> {
    let root = data_dir.parent().unwrap_or(data_dir);
    let css = std::fs::read_to_string(root.join("fonts").join("gamefont.css")).ok()?;
    let start = css.find("url(")? + 4;
    let rest = &css[start..];
    let end = rest.find(')')?;
    let name = rest[..end]
        .trim()
        .trim_matches(['\'', '"'])
        .trim()
        .to_string();
    (!name.is_empty()).then_some(name)
}

/// RPM Maker MV box width from the ubiquitous Community_Basic plugin, if any.
fn mv_box_width(data_dir: &Path) -> Option<f32> {
    let root = data_dir.parent().unwrap_or(data_dir);
    let text = std::fs::read_to_string(root.join("js").join("plugins.js")).ok()?;
    let start = text.find('[')?;
    let end = text.rfind(']')?;
    let plugins: Vec<Value> = serde_json::from_str(&text[start..=end]).ok()?;
    for plugin in plugins {
        let name = plugin
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if !name.contains("community_basic") {
            continue;
        }
        let params = plugin.get("parameters").and_then(Value::as_object)?;
        for (key, value) in params {
            let key = key.to_ascii_lowercase();
            if key.contains("screenwidth") || key == "width" {
                if let Some(width) = value
                    .as_str()
                    .and_then(|v| v.trim().parse::<f32>().ok())
                {
                    if width >= 320.0 {
                        return Some(width);
                    }
                }
            }
        }
    }
    None
}

fn message_image_width(root: &Path, name: &str) -> Option<f32> {
    for ext in ["png", "png_", "rpgmvp", "webp", "jpg", "jpeg"] {
        let rel = format!("img/ui/message/{name}.{ext}");
        if !root.join(&rel).is_file() {
            continue;
        }
        if let Ok(info) = crate::images::load_image_preview(root, &rel) {
            if let Some(width) = info.width {
                if width > 0 {
                    return Some(width as f32);
                }
            }
        }
    }
    None
}

/// Usable text width for the inazuma SkitMessageWindow plugin, if enabled.
/// Custom bubble windows use `img/ui/message/{right,left,bottom,nameless}`
/// skin dimensions: inner width = image width - 24 (padding 12 each side),
/// contents width subtracts textRightMargin, and text starts at 4 + textOffsetX.
fn custom_message_usable_width(root: &Path) -> Option<f32> {
    let text = std::fs::read_to_string(root.join("js").join("plugins.js")).ok()?;
    let start = text.find('[')?;
    let end = text.rfind(']')?;
    let plugins: Vec<Value> = serde_json::from_str(&text[start..=end]).ok()?;
    for plugin in plugins {
        if plugin.get("status").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let name = plugin
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if !name.ends_with("skitmessagewindow") {
            continue;
        }
        let params = plugin
            .get("parameters")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let num = |key: &str, default: f32| -> f32 {
            params
                .get(key)
                .and_then(Value::as_str)
                .and_then(|v| v.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(default)
        };
        let text_offset_x = num("textOffsetX", 65.0);
        let right_margin = num("textRightMargin", 0.0);

        let mut widths: Vec<f32> = Vec::new();
        for image_name in ["right", "left", "bottom", "nameless"] {
            if let Some(width) = message_image_width(root, image_name) {
                widths.push(width);
            }
        }
        if let Some(window_width) = widths.into_iter().reduce(f32::min) {
            let inner = (window_width - 24.0).max(0.0);
            let contents = (inner - right_margin).max(0.0);
            let start_x = 4.0 + text_offset_x;
            return Some((contents - start_x).max(160.0));
        }
        // No bubble skin loaded: default window uses width from defaultWindow.
        if let Some(default_raw) = params.get("defaultWindow").and_then(Value::as_str) {
            if let Ok(dw) = serde_json::from_str::<Value>(default_raw) {
                let width = dw
                    .get("width")
                    .and_then(|v| {
                        v.as_f64()
                            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
                    })
                    .unwrap_or(0.0) as f32;
                if width > 0.0 {
                    return Some(((width - 24.0).max(0.0) - 4.0).max(160.0));
                }
            }
        }
    }
    None
}

/// Turn a WOFF (zlib-compressed tables) into plain sfnt data for ttf-parser.
/// WOFF2 uses Brotli and returns `None`, falling back to estimated widths.
pub(crate) fn decode_font(raw: Vec<u8>) -> Option<Vec<u8>> {
    if raw.starts_with(b"wOFF") {
        decompress_woff(&raw)
    } else if raw.starts_with(b"wOF2") {
        None
    } else {
        Some(raw)
    }
}

fn be16(data: &[u8], offset: usize) -> Option<u16> {
    let bytes = data.get(offset..offset + 2)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn be32(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn decompress_woff(raw: &[u8]) -> Option<Vec<u8>> {
    let num_tables = be16(raw, 12)? as usize;
    let flavor = be32(raw, 4)?;
    let mut entries = Vec::with_capacity(num_tables);
    for index in 0..num_tables {
        let offset = 44 + index * 20;
        entries.push((
            be32(raw, offset)?,
            be32(raw, offset + 4)? as usize,
            be32(raw, offset + 8)? as usize,
            be32(raw, offset + 12)? as usize,
            be32(raw, offset + 16)?,
        ));
    }

    let mut entry_selector = 0u16;
    while (1u16 << (entry_selector + 1)) <= num_tables as u16 {
        entry_selector += 1;
    }
    let search_range = (1u16 << entry_selector) * 16;
    let range_shift = num_tables as u16 * 16 - search_range;

    let mut out = Vec::with_capacity(12 + num_tables * 16 + 1024);
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&(num_tables as u16).to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());
    let directory_start = out.len();
    out.resize(directory_start + num_tables * 16, 0);

    let mut data_offset = directory_start + num_tables * 16;
    for (index, (tag, offset, comp_len, orig_len, checksum)) in entries.iter().enumerate() {
        let source = raw.get(*offset..*offset + *comp_len)?;
        let table = if *comp_len < *orig_len {
            let mut decoded = Vec::with_capacity(*orig_len);
            let mut decoder = flate2::read::ZlibDecoder::new(source);
            decoder.read_to_end(&mut decoded).ok()?;
            if decoded.len() != *orig_len {
                return None;
            }
            decoded
        } else {
            source.to_vec()
        };
        let record = directory_start + index * 16;
        out[record..record + 4].copy_from_slice(&tag.to_be_bytes());
        out[record + 4..record + 8].copy_from_slice(&checksum.to_be_bytes());
        out[record + 8..record + 12].copy_from_slice(&(data_offset as u32).to_be_bytes());
        out[record + 12..record + 16].copy_from_slice(&(*orig_len as u32).to_be_bytes());
        out.extend_from_slice(&table);
        data_offset += table.len();
        while data_offset % 4 != 0 {
            out.push(0);
            data_offset += 1;
        }
    }
    Some(out)
}

