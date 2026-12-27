// TyranoScript engine UI/alerts live in `tyrano/lang.js` as
// `window.tyrano_lang={...};`. Extract Japanese string leaves and replace
// only those spans when applying, so surrounding JS and untouched entries
// stay byte-identical.

fn lang_object_range(text: &str) -> Option<(usize, usize)> {
    let marker = "window.tyrano_lang";
    let marker_pos = text.find(marker)?;
    let after_marker = marker_pos + marker.len();
    let eq_rel = text[after_marker..].find('=')?;
    let eq_pos = after_marker + eq_rel + 1;
    let brace_rel = text[eq_pos..].find('{')?;
    let brace = eq_pos + brace_rel;
    let end = find_json_object_end(text, brace)?;
    Some((brace, end))
}

fn find_json_object_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.get(start) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
        } else {
            match b {
                b'"' | b'\'' => quote = Some(b),
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn walk_lang_strings(
    value: &serde_json::Value,
    path: &mut Vec<String>,
    out: &mut Vec<(Vec<String>, String)>,
) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                path.push(key.clone());
                walk_lang_strings(child, path, out);
                path.pop();
            }
        }
        serde_json::Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                path.push(index.to_string());
                walk_lang_strings(child, path, out);
                path.pop();
            }
        }
        serde_json::Value::String(text) => out.push((path.clone(), text.clone())),
        _ => {}
    }
}

pub(crate) fn extract_tyrano_lang(
    label: &str,
    text: &str,
    out: &mut Vec<GameString>,
    seen: &mut HashSet<String>,
) {
    let Some((start, end)) = lang_object_range(text) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text[start..end]) else {
        return;
    };
    let mut leaves = Vec::new();
    let mut path = Vec::new();
    walk_lang_strings(&value, &mut path, &mut leaves);
    for (path, source) in leaves {
        if !extractable_text(&source) {
            continue;
        }
        let key = format!("{label}#lang:{}", path.join(":"));
        push_tyrano_string(out, seen, key, source, None);
    }
}

fn skip_json_ws(text: &str, mut pos: usize) -> usize {
    let bytes = text.as_bytes();
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    pos
}

fn scan_json_string(text: &str, pos: usize) -> Option<(usize, usize, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(pos) != Some(&b'"') {
        return None;
    }
    let mut i = pos + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some((pos + 1, i, i + 1)),
            _ => i += 1,
        }
    }
    None
}

fn skip_json_value(text: &str, pos: usize, end: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if pos >= end {
        return None;
    }
    match bytes[pos] {
        b'"' => scan_json_string(text, pos).map(|(_, _, after)| after),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut i = pos;
            while i < end {
                match bytes[i] {
                    b'"' => {
                        let (_, _, after) = scan_json_string(text, i)?;
                        i = after;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth = depth.checked_sub(1)?;
                        if depth == 0 {
                            return Some(i + 1);
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            None
        }
        _ => {
            let mut i = pos;
            while i < end && !matches!(bytes[i], b',' | b'}' | b']') {
                i += 1;
            }
            Some(i)
        }
    }
}

fn find_lang_string_span(
    text: &str,
    start: usize,
    end: usize,
    path: &[String],
) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    if path.is_empty() || bytes.get(start) != Some(&b'{') {
        return None;
    }
    let mut i = skip_json_ws(text, start + 1);
    while i < end {
        if bytes[i] == b'}' {
            break;
        }
        let (_, _, after_key) = scan_json_string(text, i)?;
        let key: String = serde_json::from_str(&text[i..after_key]).ok()?;
        i = skip_json_ws(text, after_key);
        if bytes.get(i) != Some(&b':') {
            return None;
        }
        i = skip_json_ws(text, i + 1);
        if key == path[0] {
            if path.len() == 1 {
                if bytes.get(i) != Some(&b'"') {
                    return None;
                }
                let (value_start, value_end, _) = scan_json_string(text, i)?;
                return Some((value_start, value_end));
            }
            return find_lang_string_span(text, i, end, &path[1..]);
        }
        i = skip_json_ws(text, skip_json_value(text, i, end)?);
        if bytes.get(i) == Some(&b',') {
            i = skip_json_ws(text, i + 1);
            continue;
        }
        if bytes.get(i) == Some(&b'}') {
            break;
        }
        return None;
    }
    None
}

pub(crate) fn apply_tyrano_lang(
    bytes: &[u8],
    updates: &BTreeMap<String, String>,
) -> Result<(Vec<u8>, usize)> {
    let (text, encoding, bom) = crate::kirikiri::decode_script(bytes);
    let Some((obj_start, obj_end)) = lang_object_range(&text) else {
        return Ok((bytes.to_vec(), 0));
    };
    let mut changes: Vec<(usize, usize, String)> = Vec::new();
    for (path_text, translation) in updates {
        let path: Vec<String> = path_text.split(':').map(str::to_string).collect();
        let Some((start, end)) =
            find_lang_string_span(&text, obj_start, obj_end, &path)
        else {
            continue;
        };
        let quoted = serde_json::to_string(translation)?;
        if quoted.len() < 2 || !quoted.starts_with('"') || !quoted.ends_with('"') {
            continue;
        }
        let escaped = quoted[1..quoted.len() - 1].to_string();
        if &text[start..end] != escaped {
            changes.push((start, end, escaped));
        }
    }
    if changes.is_empty() {
        return Ok((bytes.to_vec(), 0));
    }
    changes.sort_by(|a, b| b.0.cmp(&a.0));
    let count = changes.len();
    let mut out = text;
    for (start, end, value) in changes {
        out.replace_range(start..end, &value);
    }
    Ok((crate::kirikiri::encode_script(&out, encoding, &bom), count))
}
