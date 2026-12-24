fn parse_script_string(s: &str) -> Result<(String, usize), String> {
    let bytes = s.as_bytes();
    if bytes.first().copied() != Some(b'"') {
        return Err("expected script string".into());
    }
    let mut out = String::new();
    let mut i = 1;
    while i < bytes.len() {
        let c = s[i..].chars().next().ok_or_else(|| "bad script string".to_string())?;
        i += c.len_utf8();
        if c == '"' {
            return Ok((out, i));
        }
        if c == '\\' && i < bytes.len() {
            let e = s[i..].chars().next().unwrap();
            i += e.len_utf8();
            match e {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                other => out.push(other),
            }
        } else {
            out.push(c);
        }
    }
    Err("unterminated script string".into())
}

fn escape_openbor_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn parse_script_literal(s: &str) -> Result<Value, String> {
    let t = s.trim();
    if t.starts_with('"') {
        let (val, used) = parse_script_string(t)?;
        if t[used..].trim().is_empty() {
            return Ok(Value::String(val));
        }
        return Err("unexpected trailing script string data".into());
    }
    if t == "NULL()" || t == "null()" {
        return Ok(Value::Null);
    }
    if let Ok(i) = t.parse::<i64>() {
        return Ok(Value::Number(i.into()));
    }
    if let Ok(u) = t.parse::<u64>() {
        return Ok(Value::Number(u.into()));
    }
    if let Ok(f) = t.parse::<f64>() {
        if let Some(n) = Number::from_f64(f) {
            return Ok(Value::Number(n));
        }
    }
    Err(format!("unsupported OpenBOR script value {t:?}"))
}

fn format_script_literal(v: &Value) -> Result<String, String> {
    match v {
        Value::String(s) => Ok(escape_openbor_string(s)),
        Value::Null => Ok("NULL()".into()),
        Value::Bool(b) => Ok(if *b { "1".into() } else { "0".into() }),
        Value::Number(n) => {
            if n.is_f64() {
                Ok(format!("{:.6}", n.as_f64().unwrap_or(0.0)))
            } else {
                Ok(n.to_string())
            }
        }
        _ => Err("OpenBOR globals must be strings, numbers, booleans, or NULL".into()),
    }
}

fn find_call_end(line: &str, after_open: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut i = after_open;
    let mut depth = 1i32;
    let mut quote = false;
    let mut escape = false;
    while i < bytes.len() {
        let b = bytes[i];
        if quote {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                quote = false;
            }
        } else {
            match b {
                b'"' => quote = true,
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn split_arg_ranges(line: &str, start: usize, end: usize) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut seg_start = start;
    let mut i = start;
    let mut depth = 0i32;
    let mut quote = false;
    let mut escape = false;
    while i < end {
        let b = bytes[i];
        if quote {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                quote = false;
            }
        } else {
            match b {
                b'"' => quote = true,
                b'(' => depth += 1,
                b')' => depth -= 1,
                b',' if depth == 0 => {
                    out.push(trim_range(bytes, seg_start, i));
                    seg_start = i + 1;
                }
                _ => {}
            }
        }
        i += 1;
    }
    out.push(trim_range(bytes, seg_start, end));
    out
}

fn trim_range(bytes: &[u8], mut start: usize, mut end: usize) -> (usize, usize) {
    while start < end && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    while end > start && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    (start, end)
}

fn parse_model_value(v: &Value) -> Result<bool, String> {
    match v {
        Value::Bool(b) => Ok(*b),
        Value::Number(n) => Ok(n.as_i64().unwrap_or(0) != 0),
        _ => Err("model selectable value must be a boolean".into()),
    }
}

fn parse_script_doc(bytes: &[u8]) -> Result<ScriptDoc, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "OpenBOR script save is not UTF-8".to_string())?;
    let lines: Vec<String> = text.split_inclusive('\n').map(|s| s.to_string()).collect();
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" }.to_string();
    let indent = lines
        .iter()
        .find_map(|l| {
            let t = l.trim_start_matches([' ', '\t']);
            if t.starts_with("setglobalvar(") || t.starts_with("changemodelproperty(") {
                Some(l[..l.len() - t.len()].to_string())
            } else {
                None
            }
        })
        .unwrap_or_else(|| "\t".to_string());
    let mut entries = Vec::new();
    let mut globals = Map::new();
    let mut models = Map::new();

    for (line_idx, line) in lines.iter().enumerate() {
        let (keyword, arg_count, handler) = if line.contains("setglobalvar(") {
            ("setglobalvar", 2usize, 0u8)
        } else if line.contains("changemodelproperty(") {
            ("changemodelproperty", 3usize, 1u8)
        } else {
            continue;
        };
        let open = line.find(&format!("{keyword}(")).unwrap() + keyword.len() + 1;
        let Some(close) = find_call_end(line, open) else {
            continue;
        };
        let args = split_arg_ranges(line, open, close);
        if args.len() < arg_count {
            continue;
        }
        if handler == 0 {
            let (s0, e0) = args[0];
            let (s1, e1) = args[1];
            let raw_id = line[s0..e0].trim();
            let kind = if raw_id.starts_with('"') {
                let (name, used) = parse_script_string(raw_id)?;
                if !raw_id[used..].trim().is_empty() {
                    continue;
                }
                ScriptEntryKind::NamedGlobal(name)
            } else if let Ok(idx) = raw_id.parse::<i64>() {
                ScriptEntryKind::IndexedGlobal(idx)
            } else {
                continue;
            };
            let Ok(value) = parse_script_literal(&line[s1..e1]) else {
                continue;
            };
            let key = match &kind {
                ScriptEntryKind::NamedGlobal(n) => n.clone(),
                ScriptEntryKind::IndexedGlobal(i) => format!("[{i}]"),
                _ => unreachable!(),
            };
            if !value.is_null() {
                globals.insert(key, value.clone());
            }
            entries.push(ScriptEntry {
                kind,
                line_idx,
                value_start: s1,
                value_end: e1,
                value,
            });
        } else {
            let (s0, e0) = args[0];
            let (s1, e1) = args[1];
            let (s2, e2) = args[2];
            let raw_model = line[s0..e0].trim();
            if !raw_model.starts_with('"') {
                continue;
            }
            let Ok((name, used)) = parse_script_string(raw_model) else {
                continue;
            };
            if !raw_model[used..].trim().is_empty() {
                continue;
            }
            if line[s1..e1].trim().parse::<i32>().ok() != Some(4) {
                continue;
            }
            let Ok(value) = parse_script_literal(&line[s2..e2]) else {
                continue;
            };
            let b = parse_model_value(&value).unwrap_or(false);
            models.insert(name.clone(), Value::Bool(b));
            entries.push(ScriptEntry {
                kind: ScriptEntryKind::ModelSelect(name),
                line_idx,
                value_start: s2,
                value_end: e2,
                value,
            });
        }
    }
    let mut root = Map::new();
    root.insert("globals".into(), Value::Object(globals));
    root.insert("selectable_models".into(), Value::Object(models));
    Ok(ScriptDoc {
        lines,
        entries,
        root: Value::Object(root),
        newline,
        indent,
    })
}

