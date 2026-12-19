//! KiriKiri save data (`.ksd` / `.kdt`).
//!
//! File layout:
//! - 5-byte signature: `FE FE 02 FF FE`
//! - `u64` little-endian compressed payload size
//! - `u64` little-endian uncompressed payload size
//! - zlib stream containing a UTF-16LE TJS2 value expression such as
//!   `(const) %[ "key" => 123, ... ]`.
//!
//! We decode the TJS2 subset KiriKiri writes for saves into `serde_json::Value`
//! (objects/arrays/scalars, `void` → `Null`) so the Save Editor can reuse its
//! normal tree/editing code, then serialize it back in the same layout/style.

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde_json::{Map, Number, Value};
use std::io::{Read as _, Write as _};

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

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            src,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn starts_with(&self, s: &str) -> bool {
        let mut i = self.pos;
        for c in s.chars() {
            if self.chars.get(i).copied() != Some(c) {
                return false;
            }
            i += 1;
        }
        true
    }

    fn consume_str(&mut self, s: &str) -> bool {
        if self.starts_with(s) {
            self.pos += s.chars().count();
            true
        } else {
            false
        }
    }

    fn err(&self, msg: impl Into<String>) -> String {
        let line = self.src[..self
            .src
            .char_indices()
            .nth(self.pos)
            .map(|(i, _)| i)
            .unwrap_or(self.src.len())]
            .matches('\n')
            .count()
            + 1;
        format!("TJS parse error at line {line}: {}", msg.into())
    }

    fn parse_value(&mut self) -> Result<Value, String> {
        self.skip_ws();
        if self.consume_str("(const)") {
            self.skip_ws();
        }
        match self.peek() {
            Some('%') if self.starts_with("%[") => self.parse_object(),
            Some('[') => self.parse_array(),
            Some('"') => Ok(Value::String(self.parse_string()?)),
            Some('v') if self.starts_with("void") => {
                self.pos += 4;
                Ok(Value::Null)
            }
            Some('t') if self.starts_with("true") => {
                self.pos += 4;
                Ok(Value::Bool(true))
            }
            Some('f') if self.starts_with("false") => {
                self.pos += 5;
                Ok(Value::Bool(false))
            }
            Some('n') if self.starts_with("null") => {
                self.pos += 4;
                Ok(Value::Null)
            }
            Some(c) if c == '-' || c == '+' || c.is_ascii_digit() => self.parse_number(),
            Some(c) => Err(self.err(format!("unexpected character {c:?}"))),
            None => Err(self.err("unexpected end of TJS data")),
        }
    }

    fn parse_object(&mut self) -> Result<Value, String> {
        self.consume_str("%[");
        let mut map = Map::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(']') {
                self.pos += 1;
                break;
            }
            if self.peek() != Some('"') {
                return Err(self.err("expected quoted object key"));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if !self.consume_str("=>") {
                return Err(self.err("expected => after object key"));
            }
            let value = self.parse_value()?;
            map.insert(key, value);
            self.skip_ws();
            if self.peek() == Some(',') {
                self.pos += 1;
                continue;
            }
            if self.peek() == Some(']') {
                self.pos += 1;
                break;
            }
            return Err(self.err("expected , or ] in object"));
        }
        Ok(Value::Object(map))
    }

    fn parse_array(&mut self) -> Result<Value, String> {
        self.consume_str("[");
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(']') {
                self.pos += 1;
                break;
            }
            items.push(self.parse_value()?);
            self.skip_ws();
            if self.peek() == Some(',') {
                self.pos += 1;
                continue;
            }
            if self.peek() == Some(']') {
                self.pos += 1;
                break;
            }
            return Err(self.err("expected , or ] in array"));
        }
        Ok(Value::Array(items))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.bump() != Some('"') {
            return Err(self.err("expected string"));
        }
        let mut out = String::new();
        loop {
            let Some(c) = self.bump() else {
                return Err(self.err("unterminated string"));
            };
            match c {
                '"' => break,
                '\\' => {
                    let Some(esc) = self.bump() else {
                        return Err(self.err("unterminated escape"));
                    };
                    match esc {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000C}'),
                        'v' => out.push('\u{000B}'),
                        'a' => out.push('\u{0007}'),
                        '0' => out.push('\0'),
                        'x' => {
                            let mut hex = String::new();
                            for _ in 0..2 {
                                if let Some(h) = self.bump() {
                                    hex.push(h);
                                }
                            }
                            let code = u32::from_str_radix(&hex, 16)
                                .map_err(|_| self.err("bad \\x escape"))?;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        'u' => {
                            let mut hex = String::new();
                            for _ in 0..4 {
                                if let Some(h) = self.bump() {
                                    hex.push(h);
                                }
                            }
                            let code = u32::from_str_radix(&hex, 16)
                                .map_err(|_| self.err("bad \\u escape"))?;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
        Ok(out)
    }

    fn parse_number(&mut self) -> Result<Value, String> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric()
                || matches!(c, '+' | '-' | '.' | '_')
            {
                self.pos += 1;
            } else {
                break;
            }
        }
        let token: String = self.chars[start..self.pos].iter().collect();
        let clean = token.replace('_', "");
        if let Some(hex) = clean
            .strip_prefix("0x")
            .or_else(|| clean.strip_prefix("0X"))
        {
            if let Ok(v) = u64::from_str_radix(hex, 16) {
                return Ok(Value::Number(Number::from(v)));
            }
        }
        if let Ok(i) = clean.parse::<i64>() {
            return Ok(Value::Number(Number::from(i)));
        }
        if let Ok(u) = clean.parse::<u64>() {
            return Ok(Value::Number(Number::from(u)));
        }
        if let Ok(f) = clean.parse::<f64>() {
            if let Some(n) = Number::from_f64(f) {
                return Ok(Value::Number(n));
            }
        }
        Err(self.err(format!("invalid number {token:?}")))
    }
}

/// Parse the TJS2 value syntax used by KiriKiri save data.
pub fn parse_tjs(src: &str) -> Result<Value, String> {
    let mut parser = Parser::new(src);
    let value = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.chars.len() {
        return Err(parser.err("trailing data after TJS value"));
    }
    Ok(value)
}

fn push_newline(out: &mut String, style: &KiriKiriStyle) {
    out.push_str(if style.crlf { "\r\n" } else { "\n" });
}

fn push_indent(out: &mut String, level: usize, style: &KiriKiriStyle) {
    for _ in 0..level.saturating_mul(style.indent) {
        out.push(' ');
    }
}

fn tjs_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn write_tjs_value(
    value: &Value,
    line_indent: usize,
    style: &KiriKiriStyle,
    out: &mut String,
) {
    match value {
        Value::Object(map) => {
            out.push_str("(const) %[");
            push_newline(out, style);
            for (i, (key, val)) in map.iter().enumerate() {
                push_indent(out, line_indent + 1, style);
                out.push_str(&tjs_quote(key));
                out.push_str(" => ");
                write_tjs_value(val, line_indent + 1, style, out);
                if i + 1 < map.len() {
                    out.push(',');
                }
                push_newline(out, style);
            }
            push_indent(out, line_indent, style);
            out.push(']');
        }
        Value::Array(items) => {
            out.push_str("(const) [");
            push_newline(out, style);
            for (i, val) in items.iter().enumerate() {
                push_indent(out, line_indent + 1, style);
                write_tjs_value(val, line_indent + 1, style, out);
                if i + 1 < items.len() {
                    out.push(',');
                }
                push_newline(out, style);
            }
            push_indent(out, line_indent, style);
            out.push(']');
        }
        Value::String(s) => out.push_str(&tjs_quote(s)),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Null => out.push_str("void"),
    }
}

/// Serialize a value tree as KiriKiri TJS2 text in the detected style.
pub fn serialize_tjs(root: &Value, style: &KiriKiriStyle) -> String {
    let mut out = String::new();
    write_tjs_value(root, 0, style, &mut out);
    if style.trailing_newline {
        push_newline(&mut out, style);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tjs_roundtrip_matches_original_text() {
        let text = "(const) %[\r\n \"a\" => 1,\r\n \"b\" => (const) [\r\n  2,\r\n  (const) %[\r\n   \"x\" => void,\r\n   \"s\" => \"he said \\\"hi\\\" and \\'ok\\'\"\r\n  ]\r\n ],\r\n \"empty\" => (const) [\r\n ],\r\n \"obj\" => (const) %[\r\n ]\r\n]";
        let value = parse_tjs(text).unwrap();
        let style = KiriKiriStyle {
            crlf: true,
            indent: 1,
            trailing_newline: false,
        };
        assert_eq!(serialize_tjs(&value, &style), text);
    }

    #[test]
    fn ksd_encode_decode_roundtrip() {
        let root: Value = serde_json::from_str(
            r#"{"schemaVersion":2,"nested":{"x":1,"list":[1,2,{"flag":true}]},"empty":[]}"#,
        )
        .unwrap();
        let style = KiriKiriStyle::default();
        let encoded = encode(&root, &style).unwrap();
        assert!(is_kirikiri_save(&encoded));
        let (decoded, detected) = decode(&encoded).unwrap();
        assert_eq!(decoded, root);
        assert_eq!(detected, style);
        assert_eq!(encode(&decoded, &detected).unwrap(), encoded);
    }

    #[test]
    fn ksd_edit_roundtrip_preserves_void_and_escapes() {
        let root: Value = serde_json::from_str(
            r#"{"name":"it's \"quoted\"","n":-1,"f":50.0,"nothing":null,"nested":{"ok":true}}"#,
        )
        .unwrap();
        let style = KiriKiriStyle::default();
        let bytes = encode(&root, &style).unwrap();
        let (mut decoded, detected) = decode(&bytes).unwrap();
        assert_eq!(detected, style);
        assert_eq!(decoded, root);
        crate::savefile::apply_save_edits(
            &mut decoded,
            &[(vec![crate::savefile::SaveKey::Key("n".into())], crate::savefile::SaveEdit::Int(42))],
        )
        .unwrap();
        let bytes2 = encode(&decoded, &detected).unwrap();
        let (again, _) = decode(&bytes2).unwrap();
        assert_eq!(again.get("n").and_then(|v| v.as_i64()), Some(42));
        assert!(matches!(again.get("nothing"), Some(Value::Null)));
    }
}
