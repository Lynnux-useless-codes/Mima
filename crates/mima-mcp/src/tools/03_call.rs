pub fn call(name: &str, args: &Value) -> Result<Value, String> {
    let empty = json!({});
    let args = if args.is_null() { &empty } else { args };
    if !args.is_object() {
        return Err("arguments must be a JSON object".into());
    }

    match name {
        "list_projects" => list_projects(args),
        "create_project" => create_project(args),
        "get_project" => get_project(args),
        "list_files" => list_files(args),
        "get_file" => get_file(args),
        "search_strings" => search_strings(args),
        "get_glossary" => get_glossary(args),
        "translate_project" => translate_project(args),
        "translate_files" => translate_files(args),
        "translate_strings" => translate_strings(args),
        "translation_status" => translation_status(args),
        "translation_cancel" => translation_cancel(args),
        "get_encryption_info" => get_encryption_info(args),
        "verify_encryption_roundtrip" => verify_encryption_roundtrip(args),
        other => {
            if let Some(result) = crate::saves::call(other, args) {
                result
            } else {
                Err(format!(
                    "unknown tool `{other}`; available tools: list_projects, create_project, \
                     get_project, list_files, get_file, search_strings, get_glossary, \
                     translate_project, translate_files, translate_strings, translation_status, \
                     translation_cancel, get_encryption_info, verify_encryption_roundtrip, \
                     load_save, get_save_info, list_save_fields, get_save_field, \
                     set_save_values, write_save, discard_save_changes"
                ))
            }
        }
    }
}

// ─── Argument helpers ────────────────────────────────────────────────────

fn str_arg(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

fn required_str(args: &Value, key: &str) -> Result<String, String> {
    str_arg(args, key)?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("`{key}` is required and must be a non-empty string"))
}

fn bool_arg(args: &Value, key: &str, default: bool) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("`{key}` must be a boolean")),
    }
}

fn usize_arg(
    args: &Value,
    key: &str,
    default: usize,
    min: usize,
    max: usize,
) -> Result<usize, String> {
    let value = match args.get(key) {
        None | Some(Value::Null) => return Ok(default),
        Some(Value::Number(n)) => n
            .as_u64()
            .ok_or_else(|| format!("`{key}` must be a non-negative integer"))?
            as usize,
        Some(_) => return Err(format!("`{key}` must be a non-negative integer")),
    };
    if value < min {
        return Err(format!("`{key}` must be at least {min}"));
    }
    if value > max {
        return Err(format!("`{key}` must be at most {max}"));
    }
    Ok(value)
}

fn pagination(args: &Value) -> Result<(usize, usize), String> {
    let offset = usize_arg(args, "offset", 0, 0, usize::MAX)?;
    let limit = usize_arg(args, "limit", DEFAULT_LIMIT, 1, MAX_LIMIT)?;
    Ok((offset, limit))
}

fn string_array_arg(args: &Value, key: &str) -> Result<Option<Vec<String>>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::String(text) => out.push(text.clone()),
                    _ => return Err(format!("`{key}` must be an array of strings")),
                }
            }
            Ok(Some(out))
        }
        Some(_) => Err(format!("`{key}` must be an array of strings")),
    }
}

/// Parse `lines: ["5-9", "12"]` (numbers are accepted too).
fn line_ranges_arg(args: &Value, key: &str) -> Result<Vec<(usize, usize)>, String> {
    let Some(items) = args.get(key).and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in items {
        let spec = match item {
            Value::String(text) => text.clone(),
            Value::Number(number) => number.to_string(),
            _ => return Err(format!("`{key}` entries must be line numbers or ranges")),
        };
        let spec = spec.trim();
        if spec.is_empty() {
            continue;
        }
        let (from, to) = if let Some((from, to)) = spec.split_once(" to ") {
            (from.trim(), to.trim())
        } else if let Some((from, to)) = spec.split_once("..") {
            (from.trim(), to.trim())
        } else if let Some((from, to)) = spec.split_once('-') {
            (from.trim(), to.trim())
        } else {
            (spec, spec)
        };
        let from = from
            .parse::<usize>()
            .map_err(|_| format!("invalid line range `{spec}`"))?;
        let to = to
            .parse::<usize>()
            .map_err(|_| format!("invalid line range `{spec}`"))?;
        if from == 0 || to == 0 || to < from {
            return Err(format!("invalid line range `{spec}`"));
        }
        out.push((from, to));
    }
    Ok(out)
}

fn select_project(table: &StringTable, only_untranslated: bool) -> Vec<usize> {
    table
        .strings
        .iter()
        .enumerate()
        .filter(|(_, s)| !only_untranslated || !is_translated(s))
        .map(|(index, _)| index)
        .collect()
}

fn select_files(
    table: &StringTable,
    files: &[String],
    only_untranslated: bool,
) -> Result<Vec<usize>, String> {
    let mut resolved = std::collections::HashSet::new();
    for file in files {
        resolved.insert(store::resolve_file(table, file)?);
    }
    Ok(table
        .strings
        .iter()
        .enumerate()
        .filter(|(_, s)| resolved.contains(store::file_of(&s.key)))
        .filter(|(_, s)| !only_untranslated || !is_translated(s))
        .map(|(index, _)| index)
        .collect())
}

fn select_strings(
    table: &StringTable,
    file: &str,
    ranges: &[(usize, usize)],
    keys: &[String],
    skip_translated: bool,
) -> Result<Vec<usize>, String> {
    if ranges.is_empty() && keys.is_empty() {
        return Err("pass `lines` and/or `keys` to choose strings".into());
    }

    let file = store::resolve_file(table, file)?;
    let lines = line_numbers(table);
    let mut indices = Vec::new();

    if !ranges.is_empty() {
        let mut matched = 0usize;
        for (index, string) in table.strings.iter().enumerate() {
            if store::file_of(&string.key) != file {
                continue;
            }
            let line = lines[index];
            if ranges.iter().any(|(from, to)| line >= *from && line <= *to) {
                matched += 1;
                if !skip_translated || !is_translated(string) {
                    indices.push(index);
                }
            }
        }
        if matched == 0 {
            return Err(format!(
                "no strings in `{file}` match the requested line ranges"
            ));
        }
    }

    if !keys.is_empty() {
        let mut missing = Vec::new();
        for key in keys {
            match table
                .strings
                .iter()
                .enumerate()
                .find(|(_, string)| string.key == *key)
            {
                Some((index, string)) => {
                    if !skip_translated || !is_translated(string) {
                        indices.push(index);
                    }
                }
                None => missing.push(key.clone()),
            }
        }
        if !missing.is_empty() {
            return Err(format!("keys not found: {}", missing.join(", ")));
        }
    }

    indices.sort_unstable();
    indices.dedup();
    Ok(indices)
}

fn slice_bounds(total: usize, offset: usize, limit: usize) -> (usize, usize) {
    let start = offset.min(total);
    let end = start.saturating_add(limit).min(total);
    (start, end)
}

fn is_translated(s: &GameString) -> bool {
    s.translation
        .as_deref()
        .map(|t| !t.trim().is_empty())
        .unwrap_or(false)
}

fn origin_name(origin: Origin) -> &'static str {
    match origin {
        Origin::None => "none",
        Origin::Machine => "machine",
        Origin::Edited => "edited",
        Origin::Adopted => "adopted",
    }
}

fn string_json(s: &GameString, line: usize, include_keep: bool) -> Value {
    let mut value = json!({
        "key": s.key,
        "file": store::file_of(&s.key),
        "line": line,
        "source": s.source,
        "translation": s.translation,
        "origin": origin_name(s.origin),
        "problems": s.problems,
    });
    if include_keep {
        value["keep"] = json!(s.keep);
    }
    value
}

/// 1-based line number of each string within its own file.
fn line_numbers(table: &StringTable) -> Vec<usize> {
    let mut counters: HashMap<&str, usize> = HashMap::new();
    table
        .strings
        .iter()
        .map(|s| {
            let count = counters.entry(store::file_of(&s.key)).or_insert(0);
            *count += 1;
            *count
        })
        .collect()
}

fn cache_info(table: &LoadedTable) -> Value {
    json!({
        "available": true,
        "path": table.cache_path,
        "bytes": table.bytes,
        "modified_unix": store::modified_unix(table.modified),
    })
}

fn project_encryption_info(encryption: Option<&str>) -> Value {
    let encrypted = encryption.is_some();
    let supported = encryption
        .map(|kind| kind.eq_ignore_ascii_case("Protected XP3"))
        .unwrap_or(true);
    json!({
        "encrypted": encrypted,
        "type": encryption,
        "read_supported": supported,
        "write_supported": supported,
        "decrypt_on_read": encrypted && supported,
        "reencrypt_on_write": encrypted && supported,
    })
}

fn encryption_target(args: &Value) -> Result<(PathBuf, mima_core::EngineId), String> {
    let root = if let Some(raw) = str_arg(args, "path")? {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("`path` must not be empty".into());
        }
        let path = PathBuf::from(raw);
        if !path.is_dir() {
            return Err(format!("`path` is not a directory: {raw}"));
        }
        store::resolve_game_root(&path)
    } else {
        let project = store::resolve_project(str_arg(args, "project")?.as_deref())?;
        let root = store::resolve_game_root(Path::new(&project.path));
        if !root.is_dir() {
            return Err(format!("game folder not found: {}", root.display()));
        }
        root
    };
    let engine = mima_core::detect_engine(&root);
    if engine == mima_core::EngineId::Unsupported {
        return Err(format!("no supported game found under {}", root.display()));
    }
    Ok((root, engine))
}

fn root_has_file_i(root: &Path, name: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_type().map(|t| t.is_file()).unwrap_or(false)
            && entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(name)
    })
}

