fn parse_python_string(b: &[u8]) -> Option<(String, usize)> {
    let mut i = 0usize;
    let mut raw = false;
    if i < b.len() && matches!(b[i], b'r' | b'R') {
        raw = true;
        i += 1;
    } else if i < b.len() && matches!(b[i], b'u' | b'U') {
        i += 1;
    }
    if i >= b.len() || !matches!(b[i], b'"' | b'\'') {
        return None;
    }
    let quote = b[i];
    let triple = i + 2 < b.len() && b[i + 1] == quote && b[i + 2] == quote;
    i += if triple { 3 } else { 1 };
    let mut out = String::new();
    while i < b.len() {
        if triple {
            if i + 2 < b.len() && b[i] == quote && b[i + 1] == quote && b[i + 2] == quote {
                return Some((out, i + 3));
            }
        } else if b[i] == quote {
            return Some((out, i + 1));
        }
        if b[i] == b'\\' && !raw {
            i += 1;
            if i >= b.len() {
                break;
            }
            let ch = b[i] as char;
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'a' => out.push('\x07'),
                'b' => out.push('\x08'),
                'f' => out.push('\x0c'),
                'v' => out.push('\x0b'),
                '\\' => out.push('\\'),
                '\'' => out.push('\''),
                '"' => out.push('"'),
                '\n' => {}
                _ => out.push(ch),
            }
            i += 1;
        } else {
            let rest = &b[i..];
            let s = std::str::from_utf8(rest).ok()?;
            let ch = s.chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    None
}

fn script_rel_from_entry(entry: &str) -> String {
    let mut rel = entry.replace('\\', "/");
    if rel.ends_with(".rpyc") {
        rel.truncate(rel.len() - 1);
    } else if !rel.ends_with(".rpy") {
        rel.push_str(".rpy");
    }
    format!("renpy/{rel}")
}

fn extract_from_rpyc(
    bytes: &[u8],
    fallback_entry: &str,
    ctx: &mut ExtractCtx,
) {
    let Some(data) = rpyc_slot(bytes, 2).or_else(|| rpyc_slot(bytes, 1)) else {
        return;
    };
    let Ok(value) = parse_pickle(&data) else {
        return;
    };
    let Some(stmts) = (match &value {
        PVal::Tuple(t) => t.get(1).cloned(),
        _ => None,
    }) else {
        return;
    };
    ctx.fallback_file = script_rel_from_entry(fallback_entry);
    let mut visited = HashSet::new();
    visit_ast(&stmts, ctx, &mut visited);
}

fn loose_rpyc_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut list: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    list.sort();
    for path in list {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if path.is_dir() {
            if name == "tl" || name == "cache" || name == "saves" {
                continue;
            }
            loose_rpyc_files(&path, out);
        } else if name.ends_with(".rpyc") {
            out.push(path);
        }
    }
}

/// Detect whether a `.rpyc` entry belongs to the game (skip existing tl packs).
fn is_game_script_entry(name: &str) -> bool {
    let lower = name.replace('\\', "/").to_ascii_lowercase();
    lower.ends_with(".rpyc")
        && !lower.starts_with("tl/")
        && !lower.contains("/tl/")
        && !lower.ends_with(".rpymc")
}

/// Data files commonly used by Ren'Py games for dialogue/captions (e.g. CSV
/// voice tables or JSON data). Strings found there are displayed through
/// Ren'Py's text system, so extracting Japanese cells into the string table
/// lets translations apply without rewriting the data file or archive.
fn is_game_data_entry(name: &str) -> bool {
    let lower = name.replace('\\', "/").to_ascii_lowercase();
    if lower.starts_with("tl/")
        || lower.contains("/tl/")
        || lower.starts_with("cache/")
        || lower.starts_with("saves/")
    {
        return false;
    }
    let ext = lower.rsplit('.').next().unwrap_or("");
    matches!(ext, "csv" | "tsv" | "json" | "yaml" | "yml")
}

fn collect_data_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut list: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    list.sort();
    for path in list {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if path.is_dir() {
            if name.starts_with('.')
                || name == "tl"
                || name == "cache"
                || name == "saves"
                || name == "renpy"
            {
                continue;
            }
            collect_data_files(&path, out);
        } else if path.is_file() && !name.starts_with('.') && is_game_data_entry(&name) {
            out.push(path);
        }
    }
}

fn split_csv_cells(text: &str, delimiter: char) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(ch);
            }
            continue;
        }
        match ch {
            '"' if cur.is_empty() => in_quotes = true,
            c if c == delimiter => {
                cells.push(std::mem::take(&mut cur));
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                cells.push(std::mem::take(&mut cur));
            }
            '\n' => {
                cells.push(std::mem::take(&mut cur));
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() || !cells.is_empty() {
        cells.push(cur);
    }
    cells
}

fn collect_json_strings(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) => {
            if contains_japanese(s) {
                out.push(s.clone());
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_json_strings(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            for v in map.values() {
                collect_json_strings(v, out);
            }
        }
        _ => {}
    }
}

fn extract_data_strings(text: &str, rel: &str, out: &mut Vec<String>) {
    let lower = rel.to_ascii_lowercase();
    let text = text.trim_start_matches('\u{feff}');
    if lower.ends_with(".csv") || lower.ends_with(".tsv") {
        let delim = if lower.ends_with(".tsv") { '\t' } else { ',' };
        for cell in split_csv_cells(text, delim) {
            if contains_japanese(&cell) {
                out.push(cell);
            }
        }
    } else if lower.ends_with(".json") {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
            collect_json_strings(&value, out);
        }
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((_, right)) = line.split_once(':') else {
                continue;
            };
            let mut val = right.trim();
            if let Some(stripped) = val.strip_prefix("- ") {
                val = stripped.trim();
            }
            if val.len() >= 2
                && ((val.starts_with('"') && val.ends_with('"'))
                    || (val.starts_with('\'') && val.ends_with('\'')))
            {
                val = &val[1..val.len() - 1];
            }
            if contains_japanese(val) {
                out.push(val.to_string());
            }
        }
    }
}

