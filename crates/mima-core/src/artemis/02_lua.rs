// Minimal Lua lexer used by Artemis script editors. It records every string
// literal with its byte span and decoded value, so edits can replace only
// the selected literal and leave the rest of the file byte-identical.

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LuaTokKind {
    Str(usize),
    Ident,
    Number,
    Sym(String),
}

#[derive(Clone, Debug)]
pub(crate) struct LuaToken {
    pub(crate) kind: LuaTokKind,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct LuaString {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) value: String,
}

pub(crate) struct LuaLex {
    pub(crate) tokens: Vec<LuaToken>,
    pub(crate) strings: Vec<LuaString>,
}

impl LuaToken {
    pub(crate) fn is_sym(&self, text: &str) -> bool {
        matches!(&self.kind, LuaTokKind::Sym(s) if s == text)
    }
}

fn long_bracket_open(src: &str, pos: usize) -> Option<(usize, usize)> {
    let bytes = src.as_bytes();
    if bytes.get(pos) != Some(&b'[') {
        return None;
    }
    let mut i = pos + 1;
    while bytes.get(i) == Some(&b'=') {
        i += 1;
    }
    if bytes.get(i) != Some(&b'[') {
        return None;
    }
    Some((i - pos - 1, i + 1))
}

fn find_long_close(bytes: &[u8], from: usize, eqs: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b']' {
            let mut ok = true;
            for j in 0..eqs {
                if bytes.get(i + 1 + j) != Some(&b'=') {
                    ok = false;
                    break;
                }
            }
            if ok && bytes.get(i + 1 + eqs) == Some(&b']') {
                return Some((i, i + eqs + 2));
            }
        }
        i += 1;
    }
    None
}

pub(crate) fn lex_lua(src: &str) -> LuaLex {
    let bytes = src.as_bytes();
    let mut tokens = Vec::new();
    let mut strings = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'-' && bytes.get(i + 1) == Some(&b'-') {
            if let Some((eqs, content)) = long_bracket_open(src, i + 2) {
                if let Some((_, after)) = find_long_close(bytes, content, eqs) {
                    i = after;
                } else {
                    i = bytes.len();
                }
            } else if let Some(nl) = bytes[i + 2..].iter().position(|&c| c == b'\n') {
                i = i + 2 + nl + 1;
            } else {
                i = bytes.len();
            }
            continue;
        }
        if b == b'[' {
            if let Some((eqs, content)) = long_bracket_open(src, i) {
                let start = i;
                let (close_start, after) =
                    find_long_close(bytes, content, eqs).unwrap_or((bytes.len(), bytes.len()));
                let value = src[content..close_start].to_string();
                let ordinal = strings.len();
                strings.push(LuaString {
                    start,
                    end: after,
                    value,
                });
                tokens.push(LuaToken {
                    kind: LuaTokKind::Str(ordinal),
                    start,
                    end: after,
                });
                i = after;
                continue;
            }
        }
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            let mut j = i + 1;
            let mut value = String::new();
            let mut end = bytes.len();
            while j < bytes.len() {
                let c = bytes[j];
                if c == quote {
                    end = j + 1;
                    break;
                }
                if c == b'\\' && j + 1 < bytes.len() {
                    let (piece, next) = decode_escape(src, j);
                    value.push_str(&piece);
                    j = next;
                    continue;
                }
                let ch = src[j..].chars().next().unwrap();
                value.push(ch);
                j += ch.len_utf8();
            }
            let ordinal = strings.len();
            strings.push(LuaString {
                start,
                end,
                value,
            });
            tokens.push(LuaToken {
                kind: LuaTokKind::Str(ordinal),
                start,
                end,
            });
            i = end;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' || b >= 0x80 {
            let start = i;
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                if c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80 {
                    i += 1;
                } else {
                    break;
                }
            }
            tokens.push(LuaToken {
                kind: LuaTokKind::Ident,
                start,
                end: i,
            });
            continue;
        }
        if b.is_ascii_digit()
            || (b == b'.' && bytes.get(i + 1).map(|c| c.is_ascii_digit()).unwrap_or(false))
        {
            let start = i;
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                if c.is_ascii_alphanumeric() || c == b'.' || c == b'_' {
                    if c == b'.' && bytes.get(i + 1) == Some(&b'.') {
                        break;
                    }
                    i += 1;
                } else {
                    break;
                }
            }
            tokens.push(LuaToken {
                kind: LuaTokKind::Number,
                start,
                end: i,
            });
            continue;
        }
        let start = i;
        let two = if i + 1 < bytes.len() {
            Some(&src[i..i + 2])
        } else {
            None
        };
        if let Some(op) = two {
            if matches!(op, "==" | "~=" | "<=" | ">=" | ".." | "::" | "//" | "<<" | ">>") {
                i += 2;
                tokens.push(LuaToken {
                    kind: LuaTokKind::Sym(op.to_string()),
                    start,
                    end: i,
                });
                continue;
            }
        }
        let ch = src[i..].chars().next().unwrap();
        i += ch.len_utf8();
        tokens.push(LuaToken {
            kind: LuaTokKind::Sym(ch.to_string()),
            start,
            end: i,
        });
    }
    LuaLex { tokens, strings }
}

fn decode_escape(src: &str, slash: usize) -> (String, usize) {
    let bytes = src.as_bytes();
    if slash + 1 >= bytes.len() {
        return ("\\".into(), slash + 1);
    }
    let esc = bytes[slash + 1];
    match esc {
        b'n' => ("\n".into(), slash + 2),
        b'r' => ("\r".into(), slash + 2),
        b't' => ("\t".into(), slash + 2),
        b'a' => ("\x07".into(), slash + 2),
        b'b' => ("\x08".into(), slash + 2),
        b'f' => ("\x0c".into(), slash + 2),
        b'v' => ("\x0b".into(), slash + 2),
        b'\\' | b'"' | b'\'' => ((esc as char).to_string(), slash + 2),
        b'\r' => {
            let mut next = slash + 2;
            if bytes.get(next) == Some(&b'\n') {
                next += 1;
            }
            ("\r\n".into(), next)
        }
        b'\n' => ("\n".into(), slash + 2),
        b'x' if slash + 3 < bytes.len() => {
            let hex = &src[slash + 2..slash + 4];
            if let Ok(v) = u32::from_str_radix(hex, 16) {
                if let Some(ch) = char::from_u32(v) {
                    return (ch.to_string(), slash + 4);
                }
            }
            ("x".into(), slash + 2)
        }
        b'u' if bytes.get(slash + 2) == Some(&b'{') => {
            if let Some(close) = src[slash + 3..].find('}') {
                let hex = &src[slash + 3..slash + 3 + close];
                if let Ok(v) = u32::from_str_radix(hex, 16) {
                    if let Some(ch) = char::from_u32(v) {
                        return (ch.to_string(), slash + 4 + close);
                    }
                }
            }
            ("u".into(), slash + 2)
        }
        b'0'..=b'9' => {
            let mut end = slash + 1;
            let mut v = 0u32;
            let mut digits = 0;
            while end < bytes.len() && digits < 3 && bytes[end].is_ascii_digit() {
                v = v * 10 + (bytes[end] - b'0') as u32;
                end += 1;
                digits += 1;
            }
            let ch = char::from_u32(v).unwrap_or('\u{fffd}');
            (ch.to_string(), end)
        }
        _ => {
            let ch = src[slash + 1..].chars().next().unwrap();
            (ch.to_string(), slash + 1 + ch.len_utf8())
        }
    }
}

pub(crate) fn encode_lua_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\{:03}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn apply_lua_string_edits(
    src: &str,
    edits: &BTreeMap<usize, String>,
) -> (String, usize) {
    if edits.is_empty() {
        return (src.to_string(), 0);
    }
    let lex = lex_lua(src);
    let mut by_span: Vec<(usize, usize, String)> = Vec::new();
    let mut changed = 0usize;
    for (&ordinal, value) in edits {
        let Some(token) = lex.strings.get(ordinal) else {
            continue;
        };
        if token.value == *value {
            continue;
        }
        by_span.push((token.start, token.end, encode_lua_string(value)));
        changed += 1;
    }
    if by_span.is_empty() {
        return (src.to_string(), 0);
    }
    by_span.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = src.to_string();
    let mut last_start = out.len();
    for (start, end, replacement) in by_span {
        if end > last_start || start > end || end > out.len() {
            break;
        }
        out.replace_range(start..end, &replacement);
        last_start = start;
    }
    (out, changed)
}
