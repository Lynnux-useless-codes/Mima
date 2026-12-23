//! Dialogue word-wrapping for RPG Maker message windows.
//!
//! RPG Maker MV/MZ do not wrap message text by window width: a line runs off
//! the edge unless the game data contains explicit line breaks. Japanese
//! source lines fit; longer translations do not. At apply time we wrap each
//! translated line to the real message-window width using the game's font
//! metrics (TTF/OTF, and WOFF via zlib) with a conservative fallback.
//!
//! Control codes (`\C[2]`, `\FS[22]`, `\I[5]`, ...) are kept intact and are
//! not counted as text; font-size codes affect following text.
//!
//! Custom message-window plugins that shrink the box are detected too: e.g.
//! `inazuma/SkitMessageWindow` bubbles use their 776px skin image, offset text
//! by `textOffsetX`, and subtract `textRightMargin`, leaving ~628px usable.

use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// Options for writing translations into the game.
#[derive(Clone, Debug)]
pub struct ApplyOptions {
    /// Wrap translated dialogue to the message window width.
    pub wrap_dialogue: bool,
}

impl Default for ApplyOptions {
    fn default() -> Self {
        Self {
            wrap_dialogue: true,
        }
    }
}

/// Resolved message-window geometry plus font metrics for one game.
pub(crate) struct MessageLayout {
    enabled: bool,
    font_px: f32,
    /// Text width left of the window edge without a face image.
    usable: f32,
    /// Text width left of the window edge when a face image is shown.
    usable_face: f32,
    widths: Option<FontWidths>,
}

struct FontWidths {
    /// Advance width as a fraction of the em square.
    em: HashMap<char, f32>,
}

impl MessageLayout {
    pub(crate) fn load(data_dir: &Path, chars: &HashSet<char>, enabled: bool) -> Self {
        let system = std::fs::read_to_string(data_dir.join("System.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());

        let advanced = system
            .as_ref()
            .and_then(|value| value.get("advanced"))
            .and_then(Value::as_object);

        let root = data_dir.parent().unwrap_or(data_dir);

        let (font_px, mut usable, mut usable_face, font_name) = if let Some(advanced) = advanced {
            // RPG Maker MZ: Scene_Boot.adjustBoxSize() uses uiAreaWidth - 8
            // (boxMargin 4 on each side) and Window_Base padding is 12.
            let ui_width = advanced
                .get("uiAreaWidth")
                .and_then(Value::as_f64)
                .unwrap_or(816.0) as f32;
            let box_width = ui_width - 8.0;
            let font_px = advanced
                .get("fontSize")
                .and_then(Value::as_f64)
                .map(|size| size as f32)
                .unwrap_or(26.0);
            // Window_Message.newLineX: margin 4 without a face, face width
            // 144 + 20 spacing with one.
            (
                font_px,
                box_width - 24.0 - 4.0,
                box_width - 24.0 - 164.0,
                advanced
                    .get("mainFontFilename")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            )
        } else {
            // RPG Maker MV: Window_Base padding 18, font 28, face 168.
            let box_width = mv_box_width(data_dir).unwrap_or(816.0);
            (
                28.0,
                box_width - 36.0,
                box_width - 36.0 - 168.0,
                mv_font_name(data_dir),
            )
        };

        // Custom message-window plugins can be much narrower than the stock
        // geometry (e.g. SkitMessageWindow bubbles are sized by their skin
        // image and offset text by textOffsetX/textRightMargin). Use the
        // narrowest usable width so translations still fit those windows.
        if let Some(custom) = custom_message_usable_width(root) {
            usable = usable.min(custom);
            usable_face = usable_face.min(custom);
        }
        let widths = load_font_widths(root, font_name.as_deref(), chars);

        Self {
            enabled,
            font_px,
            usable: usable.max(160.0),
            usable_face: usable_face.max(120.0),
            widths,
        }
    }

    /// Wrap one message body. `\n` starts a new paragraph; each paragraph is
    /// wrapped independently and keeps its leading indentation.
    pub(crate) fn wrap_dialogue(&self, text: &str, has_face: bool) -> String {
        if !self.enabled {
            return text.to_string();
        }
        let max = if has_face {
            self.usable_face
        } else {
            self.usable
        };
        let max = (max - if self.widths.is_some() { 2.0 } else { max * 0.03 }).max(20.0);

        let mut lines: Vec<String> = Vec::new();
        for raw in text.split('\n') {
            let indent_len: usize = raw
                .chars()
                .take_while(|c| *c == ' ' || *c == '\u{3000}')
                .map(char::len_utf8)
                .sum();
            let (indent, content) = raw.split_at(indent_len);
            match self.wrap_line(indent, content, max) {
                wrapped if wrapped.is_empty() => lines.push(String::new()),
                wrapped => lines.extend(wrapped),
            }
        }
        lines.join("\n")
    }

    fn wrap_line(&self, indent: &str, content: &str, max: f32) -> Vec<String> {
        let atoms = self.atomize(content);
        if atoms.is_empty() {
            return if indent.is_empty() {
                Vec::new()
            } else {
                vec![indent.to_string()]
            };
        }

        let indent_w: f32 = indent
            .chars()
            .map(|c| self.char_width(c, self.font_px))
            .sum();
        let mut out: Vec<String> = Vec::new();
        let mut current = indent.to_string();
        let mut current_w = indent_w;
        let mut has_content = false;
        let mut pending_spaces = String::new();
        let mut pending_w = 0.0f32;

        let flush = |current: &mut String,
                         current_w: &mut f32,
                         has_content: &mut bool,
                         out: &mut Vec<String>| {
            out.push(current.trim_end_matches([' ', '\u{3000}']).to_string());
            current.clear();
            current.push_str(indent);
            *current_w = indent_w;
            *has_content = false;
        };

        for atom in atoms {
            match atom.kind {
                AtomKind::Space => {
                    pending_spaces.push_str(&atom.text);
                    pending_w += atom.width;
                }
                AtomKind::Control => {
                    if atom.width > 0.0
                        && has_content
                        && current_w + atom.width > max
                    {
                        flush(&mut current, &mut current_w, &mut has_content, &mut out);
                    }
                    current.push_str(&atom.text);
                    current_w += atom.width;
                    has_content = true;
                }
                AtomKind::Word => {
                    let need = if has_content {
                        pending_w + atom.width
                    } else {
                        atom.width
                    };
                    if has_content && current_w + need > max {
                        flush(&mut current, &mut current_w, &mut has_content, &mut out);
                        pending_spaces.clear();
                        pending_w = 0.0;
                    } else if !pending_spaces.is_empty() {
                        current.push_str(&pending_spaces);
                        current_w += pending_w;
                        pending_spaces.clear();
                        pending_w = 0.0;
                    }

                    if atom.width > (max - current_w).max(0.0) && !atom.chars.is_empty() {
                        // The word itself does not fit; break between chars.
                        for (ch, width) in &atom.chars {
                            if has_content && current_w + width > max {
                                flush(
                                    &mut current,
                                    &mut current_w,
                                    &mut has_content,
                                    &mut out,
                                );
                            }
                            current.push(*ch);
                            current_w += width;
                            has_content = true;
                        }
                    } else {
                        current.push_str(&atom.text);
                        current_w += atom.width;
                        has_content = true;
                    }
                }
            }
        }

        out.push(
            current
                .trim_end_matches([' ', '\u{3000}'])
                .to_string(),
        );
        // Drop a trailing line that only contains indentation.
        while out.len() > 1 && out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
            out.pop();
        }
        out
    }

    fn atomize(&self, line: &str) -> Vec<Atom> {
        let mut out: Vec<Atom> = Vec::new();
        let mut font_px = self.font_px;
        let bytes = line.as_bytes();
        let mut index = 0usize;
        let mut word = String::new();
        let mut word_chars: Vec<(char, f32)> = Vec::new();
        let mut word_w = 0.0f32;

        let flush_word = |out: &mut Vec<Atom>,
                          word: &mut String,
                          chars: &mut Vec<(char, f32)>,
                          width: &mut f32| {
            if word.is_empty() {
                return;
            }
            out.push(Atom {
                text: std::mem::take(word),
                width: *width,
                kind: AtomKind::Word,
                chars: std::mem::take(chars),
            });
            *width = 0.0;
        };

        while index < bytes.len() {
            if bytes[index] == b'\\' {
                if let Some((token, code, param, end)) = parse_escape(line, index) {
                    flush_word(&mut out, &mut word, &mut word_chars, &mut word_w);
                    let mut width = 0.0;
                    match code.as_str() {
                        "I" => width = 36.0,
                        "FS" => {
                            if let Some(size) = param {
                                font_px = size as f32;
                            }
                        }
                        "{" => font_px = (font_px + 12.0).min(96.0),
                        "}" => font_px = (font_px - 12.0).max(24.0),
                        _ => {}
                    }
                    out.push(Atom {
                        text: token.to_string(),
                        width,
                        kind: AtomKind::Control,
                        chars: Vec::new(),
                    });
                    index = end;
                    continue;
                }
            }

            let ch = line[index..].chars().next().unwrap_or(' ');
            let width = self.char_width(ch, font_px);
            if ch == ' ' || ch == '\u{3000}' {
                flush_word(&mut out, &mut word, &mut word_chars, &mut word_w);
                if let Some(last) = out.last_mut() {
                    if last.kind == AtomKind::Space {
                        last.text.push(ch);
                        last.width += width;
                        index += ch.len_utf8();
                        continue;
                    }
                }
                out.push(Atom {
                    text: ch.to_string(),
                    width,
                    kind: AtomKind::Space,
                    chars: Vec::new(),
                });
            } else if is_wide(ch) {
                flush_word(&mut out, &mut word, &mut word_chars, &mut word_w);
                out.push(Atom {
                    text: ch.to_string(),
                    width,
                    kind: AtomKind::Word,
                    chars: vec![(ch, width)],
                });
            } else {
                word.push(ch);
                word_chars.push((ch, width));
                word_w += width;
            }
            index += ch.len_utf8();
        }
        flush_word(&mut out, &mut word, &mut word_chars, &mut word_w);
        out
    }

    fn char_width(&self, ch: char, font_px: f32) -> f32 {
        let em = self
            .widths
            .as_ref()
            .and_then(|widths| widths.em.get(&ch).copied())
            .unwrap_or_else(|| fallback_em(ch));
        (em * font_px).max(0.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AtomKind {
    Word,
    Space,
    Control,
}

struct Atom {
    text: String,
    width: f32,
    kind: AtomKind,
    chars: Vec<(char, f32)>,
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(width: f32) -> MessageLayout {
        MessageLayout {
            enabled: true,
            font_px: 20.0,
            usable: width,
            usable_face: width,
            widths: None,
        }
    }

    fn assert_fits(layout: &MessageLayout, text: &str, max: f32) {
        for line in text.split('\n') {
            let width: f32 = layout.atomize(line).iter().map(|atom| atom.width).sum();
            assert!(width <= max + 0.01, "{line:?} is {width}px > {max}px");
        }
    }

    #[test]
    fn wraps_words_without_splitting_them() {
        let layout = layout(120.0);
        let text = layout.wrap_dialogue(
            "You can adjust the BGM and sound effect volumes in the options.",
            false,
        );
        assert!(text.contains('\n'));
        assert_fits(&layout, &text, 120.0);
        for word in ["adjust", "options", "volumes"] {
            assert!(text.contains(word), "word {word} was split: {text:?}");
        }
    }

    #[test]
    fn keeps_control_codes_and_icon_width() {
        let layout = layout(160.0);
        let text = layout.wrap_dialogue(
            "\\C[2]Hello there\\C[0] \\I[5]this is a longer line that must wrap",
            false,
        );
        assert!(text.starts_with("\\C[2]Hello"));
        assert!(text.contains("\\I[5]"));
        assert_eq!(text.matches("\\C[2]").count(), 1);
        assert_eq!(text.matches("\\C[0]").count(), 1);
        assert_fits(&layout, &text, 160.0);
    }

    #[test]
    fn preserves_paragraphs_and_indentation() {
        let layout = layout(130.0);
        let text = layout.wrap_dialogue("  first paragraph here\n\nsecond", false);
        let lines: Vec<&str> = text.split('\n').collect();
        assert!(lines[0].starts_with("  first"));
        assert!(lines.iter().any(|line| line.is_empty()));
        assert!(lines.last().unwrap().starts_with("second"));
        assert!(text.contains("  paragraph"));
    }

    #[test]
    fn breaks_cjk_between_characters() {
        let layout = layout(50.0);
        let text = layout.wrap_dialogue("これはとても長い日本語の文章です", false);
        assert!(text.contains('\n'));
        assert_fits(&layout, &text, 50.0);
    }

    #[test]
    fn hard_breaks_a_word_longer_than_the_line() {
        let layout = layout(40.0);
        let text = layout.wrap_dialogue("Supercalifragilisticexpialidocious", false);
        assert!(text.contains('\n'));
        assert_fits(&layout, &text, 40.0);
    }

    #[test]
    fn skit_message_window_uses_bubble_image_width() {
        let root = std::env::temp_dir().join(format!(
            "mima-wrap-skit-{}",
            std::process::id()
        ));
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(
            data.join("System.json"),
            serde_json::json!({
                "advanced": {"uiAreaWidth": 1440, "fontSize": 30, "mainFontFilename": "nishiki-teki_mod.ttf"}
            })
            .to_string(),
        )
        .unwrap();
        let plugins = serde_json::json!([{
            "name": "inazuma/SkitMessageWindow",
            "status": true,
            "description": "",
            "parameters": {
                "textOffsetX": "65",
                "textRightMargin": "55",
                "defaultWindow": "{\"x\":\"0\",\"y\":\"-50\",\"width\":\"725\"}"
            }
        }]);
        let plugins_text = format!("var $plugins = {};\n", plugins);
        std::fs::create_dir_all(root.join("js")).unwrap();
        std::fs::write(root.join("js").join("plugins.js"), plugins_text).unwrap();
        let img_dir = root.join("img").join("ui").join("message");
        std::fs::create_dir_all(&img_dir).unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&776u32.to_be_bytes());
        png.extend_from_slice(&264u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        png.extend_from_slice(&[0, 0, 0, 0]);
        std::fs::write(img_dir.join("right.png"), &png).unwrap();

        let layout = MessageLayout::load(&data, &HashSet::new(), true);
        assert_eq!(layout.usable, 628.0);
        assert_eq!(layout.usable_face, 628.0);
        let text = layout.wrap_dialogue(
            "When it reaches its limit, either handle it yourself or ask someone to help release it!",
            false,
        );
        assert!(text.lines().count() >= 2, "expected wrapping, got {text:?}");
        assert_fits(&layout, &text, 628.0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_escape_codes() {
        assert_eq!(
            parse_escape("\\C[12]x", 0).map(|(t, c, p, e)| (t, c, p, e)),
            Some(("\\C[12]", "C".into(), Some(12), 6))
        );
        assert_eq!(
            parse_escape("\\FS[22]x", 0).map(|(t, c, p, e)| (t, c, p, e)),
            Some(("\\FS[22]", "FS".into(), Some(22), 7))
        );
        assert_eq!(
            parse_escape("\\acHello", 0).map(|(t, c, _, e)| (t, c, e)),
            Some(("\\ac", "AC".into(), 3))
        );
        assert!(parse_escape("plain", 0).is_none());
    }

    #[test]
    fn woff_decoder_rebuilds_sfnt_header() {
        // Minimal WOFF with one uncompressed table.
        let mut woff = Vec::new();
        woff.extend_from_slice(b"wOFF");
        woff.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // flavor
        woff.extend_from_slice(&0u32.to_be_bytes()); // length (unused)
        woff.extend_from_slice(&1u16.to_be_bytes()); // numTables
        woff.extend_from_slice(&0u16.to_be_bytes()); // reserved
        woff.extend_from_slice(&0u32.to_be_bytes()); // totalSfntSize
        woff.extend_from_slice(&0u16.to_be_bytes()); // major
        woff.extend_from_slice(&0u16.to_be_bytes()); // minor
        woff.extend_from_slice(&0u32.to_be_bytes()); // metaOffset
        woff.extend_from_slice(&0u32.to_be_bytes()); // metaLength
        woff.extend_from_slice(&0u32.to_be_bytes()); // metaOrigLength
        woff.extend_from_slice(&0u32.to_be_bytes()); // privOffset
        woff.extend_from_slice(&0u32.to_be_bytes()); // privLength
        let table = [1u8, 2, 3, 4];
        woff.extend_from_slice(b"head");
        woff.extend_from_slice(&64u32.to_be_bytes()); // offset
        woff.extend_from_slice(&4u32.to_be_bytes()); // compLength
        woff.extend_from_slice(&4u32.to_be_bytes()); // origLength
        woff.extend_from_slice(&0u32.to_be_bytes()); // checksum
        woff.extend_from_slice(&table);

        let sfnt = decompress_woff(&woff).expect("woff decodes");
        assert_eq!(&sfnt[0..4], &0x0001_0000u32.to_be_bytes());
        assert_eq!(&sfnt[12..16], b"head");
        assert_eq!(&sfnt[20..24], &28u32.to_be_bytes());
        assert_eq!(&sfnt[24..28], &4u32.to_be_bytes());
        assert_eq!(&sfnt[28..32], &table);
    }
}
