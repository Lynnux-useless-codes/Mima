/// Locate the `exp=` quoted value in a tag without stopping at inner quotes
/// that are part of a JS string literal (e.g. `exp="f.x = 'say "hi"'"`).
pub(crate) fn exp_attr_span(tag: &str) -> Option<(char, usize, usize)> {
    let bytes = tag.as_bytes();
    let mut search = 0usize;
    while let Some(rel) = tag[search..].find("exp=") {
        let idx = search + rel;
        let prev_ok = idx > 0
            && (bytes[idx - 1].is_ascii_whitespace() || bytes[idx - 1] == b'[');
        if prev_ok {
            let mut i = idx + 4;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i] as char;
                let start = i + 1;
                let mut scan = start;
                let mut escaped = false;
                while scan < tag.len() {
                    let ch = tag[scan..].chars().next().unwrap();
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == quote {
                        let after = scan + ch.len_utf8();
                        let mut j = after;
                        while j < tag.len() {
                            let n = tag[j..].chars().next().unwrap();
                            if !n.is_whitespace() {
                                break;
                            }
                            j += n.len_utf8();
                        }
                        let boundary = j >= tag.len() || tag[j..].starts_with(']') || {
                            let mut k = j;
                            while k < tag.len()
                                && (bytes[k].is_ascii_alphanumeric()
                                    || bytes[k] == b'_')
                            {
                                k += 1;
                            }
                            k > j && tag[k..].trim_start().starts_with('=')
                        };
                        if boundary {
                            return Some((quote, start, scan));
                        }
                    }
                    scan += ch.len_utf8();
                }
                return Some((quote, start, tag.len().saturating_sub(1)));
            }
        }
        search = idx + 4;
    }
    None
}
