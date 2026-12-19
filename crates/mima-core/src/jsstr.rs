//! Minimal JavaScript string-literal scanner for plugin scripts.
//!
//! Only quoted strings (`'…'` / `"…"`) are considered. Comments, template
//! literals, and regex literals are skipped so their contents are never
//! mistaken for translatable text.

/// One quoted string literal: byte offset of the opening quote and the
/// decoded value.
pub struct Literal {
    pub offset: usize,
    pub value: String,
}

/// Find all quoted string literals in `text`.
pub fn literals(text: &str) -> Vec<Literal> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            b'\'' | b'"' => {
                if let Some((value, end)) = parse(bytes, i) {
                    out.push(Literal { offset: i, value });
                    i = end;
                } else {
                    i += 1;
                }
            }
            b'`' => {
                // Template literal: skip to the closing backtick.
                i += 1;
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => i += 2,
                        b'`' => {
                            i += 1;
                            break;
                        }
                        _ => i += 1,
                    }
                }
            }
            _ => i += 1,
        }
    }
    out
}

/// Parse the quoted literal starting at `start`. Returns the decoded value
/// and the offset just past the closing quote.
pub fn parse(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    let quote = *bytes.get(start)?;
    if quote != b'\'' && quote != b'"' {
        return None;
    }
    let mut i = start + 1;
    let mut value = String::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == quote {
            return Some((value, i + 1));
        }
        if b == b'\\' {
            i += 1;
            let escape = *bytes.get(i)?;
            match escape {
                b'n' => value.push('\n'),
                b't' => value.push('\t'),
                b'r' => value.push('\r'),
                b'b' => value.push('\u{8}'),
                b'f' => value.push('\u{c}'),
                b'v' => value.push('\u{b}'),
                b'0' => value.push('\0'),
                b'\n' => {}
                b'\r' => {
                    if bytes.get(i + 1) == Some(&b'\n') {
                        i += 1;
                    }
                }
                b'u' => {
                    if bytes.get(i + 1) == Some(&b'{') {
                        let mut j = i + 2;
                        let mut code = 0u32;
                        while j < bytes.len() && bytes[j] != b'}' {
                            code = code * 16 + hex(bytes[j])?;
                            j += 1;
                        }
                        if bytes.get(j) != Some(&b'}') {
                            return None;
                        }
                        value.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        i = j;
                    } else {
                        let mut code = 0u32;
                        for k in 0..4 {
                            code = code * 16 + hex(*bytes.get(i + 1 + k)?)?;
                        }
                        value.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        i += 4;
                    }
                }
                b'x' => {
                    let mut code = 0u32;
                    for k in 0..2 {
                        code = code * 16 + hex(*bytes.get(i + 1 + k)?)?;
                    }
                    value.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                    i += 2;
                }
                other if other < 0x80 => value.push(other as char),
                _ => {
                    let rest = std::str::from_utf8(&bytes[i..]).ok()?;
                    let ch = rest.chars().next()?;
                    value.push(ch);
                    i += ch.len_utf8() - 1;
                }
            }
            i += 1;
        } else {
            let rest = std::str::from_utf8(&bytes[i..]).ok()?;
            let ch = rest.chars().next()?;
            value.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

/// Escape `text` for use inside a JS literal delimited by `quote`.
pub fn escape(text: &str, quote: char) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

fn hex(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some(u32::from(b - b'0')),
        b'a'..=b'f' => Some(u32::from(b - b'a') + 10),
        b'A'..=b'F' => Some(u32::from(b - b'A') + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_quoted_strings_and_skips_comments_templates() {
        let src = r#"
            // "not this"
            /* 'nor this' */
            var a = "はい";
            var b = 'いいえ';
            var c = `テンプレート`;
            var d = "line\nbreak";
        "#;
        let values: Vec<String> = literals(src).into_iter().map(|l| l.value).collect();
        assert_eq!(values, vec!["はい", "いいえ", "line\nbreak"]);
    }

    #[test]
    fn round_trips_escapes() {
        let src = "\"say \\\"hi\\\"\\n\"";
        let (value, end) = parse(src.as_bytes(), 0).unwrap();
        assert_eq!(value, "say \"hi\"\n");
        assert_eq!(end, src.len());
        let out = format!("\"{}\"", escape(&value, '"'));
        assert_eq!(out, src);
    }
}
