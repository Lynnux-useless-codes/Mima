fn infer_value_from_values(vals: &[&Value], key_looks_unique: bool) -> (Value, bool) {
    if vals.is_empty() {
        return (Value::Object(Map::new()), false);
    }
    let all_equal = vals.iter().all(|v| *v == vals[0]);
    let key_unique = key_looks_unique
        && vals
            .iter()
            .all(|v| matches!(v, Value::String(_) | Value::Number(_)))
        && (vals.len() <= 1 || !all_equal);
    if key_unique {
        return (majority_save_add_type(vals).default_value(), true);
    }
    if vals.len() >= 2
        && all_distinct_values(vals)
        && !vals.iter().all(|v| v.is_object())
    {
        return (majority_save_add_type(vals).default_value(), false);
    }
    if vals.iter().all(|v| v.is_object()) {
        let maps: Vec<&Map<String, Value>> =
            vals.iter().filter_map(|v| v.as_object()).collect();
        let fields = infer_fields_from_objects(&maps);
        let mut map = Map::new();
        for f in fields {
            map.insert(f.key, f.value);
        }
        return (Value::Object(map), false);
    }
    if vals.iter().all(|v| v.is_array()) {
        if vals.iter().all(|v| *v == vals[0]) {
            return (vals[0].clone(), false);
        }
        return (Value::Array(Vec::new()), false);
    }
    if vals.iter().all(|v| *v == vals[0]) {
        return (vals[0].clone(), false);
    }
    // Most common value when there is an actual repeat; otherwise a safe
    // default of the majority type.
    let mut best: Option<(&Value, usize)> = None;
    for v in vals {
        let count = vals.iter().filter(|w| **w == *v).count();
        if count < 2 {
            continue;
        }
        let replace = match best {
            None => true,
            Some((_, bc)) => count > bc,
        };
        if replace {
            best = Some((*v, count));
        }
    }
    if let Some((v, _)) = best {
        (v.clone(), false)
    } else {
        (majority_save_add_type(vals).default_value(), false)
    }
}

fn infer_fields_from_objects(objects: &[&Map<String, Value>]) -> Vec<InferredField> {
    if objects.is_empty() {
        return Vec::new();
    }
    let total = objects.len();
    let mut keys: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for obj in objects {
        for k in obj.keys() {
            if k.starts_with('@') {
                continue;
            }
            if seen.insert(k.clone()) {
                keys.push(k.clone());
            }
        }
    }
    let mut out = Vec::new();
    for key in keys {
        let raw_vals: Vec<&Value> = objects.iter().filter_map(|o| o.get(&key)).collect();
        if raw_vals.is_empty() {
            continue;
        }
        if total > 1 && raw_vals.len() * 2 < total {
            continue;
        }
        let normalized: Vec<Value> =
            raw_vals.iter().map(|v| inference_logical_value(v)).collect();
        let vals: Vec<&Value> = normalized.iter().collect();
        let (value, unique) =
            infer_value_from_values(&vals, save_key_looks_unique(&key));
        let summary = inferred_summary_for_value(&value);
        out.push(InferredField {
            key,
            value,
            summary,
            unique,
            occurrences: raw_vals.len(),
            total,
        });
    }
    out
}

fn infer_array_item_template(items: &[Value]) -> Option<InferredTemplate> {
    if items.is_empty() {
        return None;
    }
    let logical_items: Vec<Value> =
        items.iter().map(inference_logical_value).collect();
    let items = logical_items.as_slice();
    let obj_items: Vec<&Map<String, Value>> =
        items.iter().filter_map(|v| v.as_object()).collect();
    if !obj_items.is_empty() && obj_items.len() * 2 >= items.len() {
        let fields = infer_fields_from_objects(&obj_items);
        let mut map = Map::new();
        for f in &fields {
            map.insert(f.key.clone(), f.value.clone());
        }
        let summary = format!(
            "object · {} field{}",
            fields.len(),
            if fields.len() == 1 { "" } else { "s" }
        );
        return Some(InferredTemplate {
            value: Value::Object(map),
            fields,
            summary,
            source_count: items.len(),
        });
    }
    let vals: Vec<&Value> = items.iter().collect();
    let (value, _unique) = infer_value_from_values(&vals, false);
    let summary = inferred_summary_for_value(&value);
    Some(InferredTemplate {
        value,
        fields: Vec::new(),
        summary,
        source_count: items.len(),
    })
}

fn infer_object_field_suggestions(
    root: &Value,
    scope: &[mima_core::SaveKey],
    current_map: &Map<String, Value>,
) -> Vec<InferredField> {
    let Some((last, parent_path)) = scope.split_last() else {
        return Vec::new();
    };
    let Some(parent_val) = mima_core::save_value_at(root, parent_path) else {
        return Vec::new();
    };
    let siblings: Vec<&Map<String, Value>> = match (parent_val, last) {
        (Value::Array(arr), mima_core::SaveKey::Index(ci)) => arr
            .iter()
            .enumerate()
            .filter(|(i, _)| i != ci)
            .filter_map(|(_, v)| v.as_object())
            .collect(),
        (Value::Object(map), mima_core::SaveKey::Key(ck)) => map
            .iter()
            .filter(|(k, _)| k.as_str() != ck.as_str() && !k.starts_with('@'))
            .filter_map(|(_, v)| v.as_object())
            .collect(),
        _ => Vec::new(),
    };
    if siblings.is_empty() {
        return Vec::new();
    }
    let mut out = infer_fields_from_objects(&siblings);
    out.retain(|f| !current_map.contains_key(&f.key));
    out.sort_by(|a, b| b.occurrences.cmp(&a.occurrences));
    out.truncate(16);
    out
}

#[derive(Clone)]
enum SaveExplainMode {
    WholeSave,
    Key(String),
}

struct SaveExplainJobState {
    id: u64,
    mode: SaveExplainMode,
    save_path: String,
    cancel: Arc<AtomicBool>,
    total: usize,
    done: usize,
}

/// Resolve a typed/pasted path into an existing file or folder. Accepts
/// whitespace, surrounding quotes, and `~/` home paths.
fn resolve_save_path_input(raw: &str) -> Result<std::path::PathBuf, String> {
    let mut trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed = &trimmed[1..trimmed.len() - 1];
    }
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        return Err("Enter a file or folder path".into());
    }
    let expanded = if trimmed == "~" {
        std::env::var_os("HOME").map(std::path::PathBuf::from)
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(rest))
    } else {
        Some(std::path::PathBuf::from(trimmed))
    };
    let path = expanded.ok_or_else(|| "Could not resolve home directory".to_string())?;
    let meta = std::fs::metadata(&path).map_err(|e| format!("Path not found: {e}"))?;
    if meta.is_dir() {
        Ok(path)
    } else if meta.is_file() {
        Ok(path)
    } else {
        Err("Path is not a file or folder".into())
    }
}

fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn format_modified_ago(modified: Option<std::time::SystemTime>) -> String {
    let Some(modified) = modified else {
        return "—".into();
    };
    let Ok(elapsed) = std::time::SystemTime::now().duration_since(modified) else {
        return "just now".into();
    };
    let secs = elapsed.as_secs();
    if secs < 60 {
        "just now".into()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86400)
    }
}

/// Save Editor files: JSON saves (`.json`/`.sav`), .NET BinaryFormatter saves
/// (`.sav`), KiriKiri save data (`.ksd`/`.kdt`), RPG Maker MV saves
/// (`.rpgsave`), Ren'Py saves (`.save`), and Ren'Py `persistent` data.
fn is_openbor_script_extension(ext: &str) -> bool {
    let b = ext.as_bytes();
    b.len() == 3 && b[0].eq_ignore_ascii_case(&b's') && b[1].is_ascii_digit() && b[2].is_ascii_digit()
}

fn is_openbor_aux_path(path: &std::path::Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    use std::io::Read as _;
    let mut head = [0u8; 4];
    if f.read_exact(&mut head).is_err() {
        return false;
    }
    let ver = u32::from_le_bytes(head);
    (ext.eq_ignore_ascii_case("hi") && meta.len() == 544 && ver == 0x0003_3747)
        || (ext.eq_ignore_ascii_case("cfg") && meta.len() == 324 && ver == 0x0003_3748)
}

/// Content sniff for Easy Save 3 plaintext JSON stored with a generic name
/// such as `Save/Save1.txt` or an extensionless save file.
fn file_looks_like_es3_text(path: &std::path::Path) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    use std::io::Read as _;
    let mut head = [0u8; 8192];
    let Ok(n) = f.read(&mut head) else {
        return false;
    };
    let text = String::from_utf8_lossy(&head[..n]);
    mima_core::es3_save::looks_like_es3_bytes(text.as_bytes())
}

fn is_save_file_path(path: &std::path::Path) -> bool {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if file_name.eq_ignore_ascii_case("persistent") || is_openbor_aux_path(path) {
        return true;
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.is_empty() || ext.eq_ignore_ascii_case("txt") {
        return file_looks_like_es3_text(path);
    }
    ext.eq_ignore_ascii_case("json")
        || ext.eq_ignore_ascii_case("sav")
        || ext.eq_ignore_ascii_case("ksd")
        || ext.eq_ignore_ascii_case("kdt")
        || ext.eq_ignore_ascii_case("rpgsave")
        || ext.eq_ignore_ascii_case("save")
        || ext.eq_ignore_ascii_case("es3")
        || is_openbor_script_extension(ext)
}

/// True when a `.sav` file starts with a .NET BinaryFormatter (NRBF) header.
fn save_file_is_nrbf(path: &str) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    use std::io::Read as _;
    let mut head = [0u8; 17];
    f.read_exact(&mut head).is_ok() && mima_core::nrbf::looks_like_nrbf_save(&head)
}

