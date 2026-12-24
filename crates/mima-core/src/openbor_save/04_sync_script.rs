fn sync_script(doc: &mut ScriptDoc, new_root: &Value) -> Result<(), String> {
    let new_map = new_root
        .as_object()
        .ok_or_else(|| "OpenBOR script root must be an object".to_string())?;
    let new_globals = new_map
        .get("globals")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let new_models = new_map
        .get("selectable_models")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let old_root = doc.root.clone();
    let old_globals = old_root
        .get("globals")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let old_models = old_root
        .get("selectable_models")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    // Update existing lines.
    let mut modified: Vec<(usize, usize, usize, String)> = Vec::new();
    for entry in &doc.entries {
        let (key, value_opt) = match &entry.kind {
            ScriptEntryKind::NamedGlobal(name) => (name.clone(), new_globals.get(name)),
            ScriptEntryKind::IndexedGlobal(i) => {
                let key = format!("[{i}]");
                (key.clone(), new_globals.get(&key))
            }
            ScriptEntryKind::ModelSelect(name) => (name.clone(), new_models.get(name)),
        };
        let Some(new_val) = value_opt else {
            continue;
        };
        let changed = match &entry.kind {
            ScriptEntryKind::ModelSelect(_) => {
                parse_model_value(new_val)? != parse_model_value(&entry.value).unwrap_or(false)
            }
            _ => new_val != &entry.value,
        };
        if !changed {
            continue;
        }
        let replacement = match &entry.kind {
            ScriptEntryKind::ModelSelect(_) => {
                if parse_model_value(new_val)? { "1" } else { "0" }.to_string()
            }
            _ => format_script_literal(new_val)?,
        };
        modified.push((entry.line_idx, entry.value_start, entry.value_end, replacement));
        let _ = key;
    }
    // Apply replacements from right-to-left on each line (only one per line normally).
    modified.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    for (line_idx, start, end, repl) in modified {
        let line = doc.lines.get_mut(line_idx).unwrap();
        if line.is_char_boundary(start) && line.is_char_boundary(end) {
            line.replace_range(start..end, &repl);
        } else {
            return Err("internal OpenBOR script span error".into());
        }
    }

    // Append new globals/models before the closing brace.
    let mut new_lines: Vec<String> = Vec::new();
    for (key, val) in &new_globals {
        if old_globals.contains_key(key) || val.is_null() {
            continue;
        }
        let literal = format_script_literal(val)?;
        let call = if key.starts_with('[') && key.ends_with(']') {
            let idx = key[1..key.len() - 1]
                .parse::<i64>()
                .map_err(|_| format!("invalid indexed OpenBOR global {key:?}"))?;
            format!("{indent}setglobalvar({idx},{literal});{newline}", indent = doc.indent, newline = doc.newline)
        } else {
            format!(
                "{indent}setglobalvar({literal_key},{literal});{newline}",
                indent = doc.indent,
                literal_key = escape_openbor_string(key),
                newline = doc.newline
            )
        };
        new_lines.push(call);
    }
    for (name, val) in &new_models {
        if old_models.contains_key(name) {
            continue;
        }
        let b = parse_model_value(val)?;
        new_lines.push(format!(
            "{indent}changemodelproperty({name},{prop},{b});{newline}",
            indent = doc.indent,
            name = escape_openbor_string(name),
            prop = 4,
            b = if b { 1 } else { 0 },
            newline = doc.newline
        ));
    }
    if !new_lines.is_empty() {
        let close_idx = doc
            .lines
            .iter()
            .rposition(|l| l.trim() == "}")
            .ok_or_else(|| "OpenBOR script save has no closing brace".to_string())?;
        for (offset, line) in new_lines.into_iter().enumerate() {
            doc.lines.insert(close_idx + offset, line);
        }
    }
    Ok(())
}

// ── Public load/serialize ──────────────────────────────────────────────────

pub fn load_save(bytes: &[u8], kind: OpenBorKind) -> Result<LoadedSave, String> {
    let root = match kind {
        OpenBorKind::LevelSelect => levels_to_json(bytes)?,
        OpenBorKind::HighScore => highscore_to_json(bytes)?,
        OpenBorKind::Config => config_to_json(bytes)?,
        OpenBorKind::Script => parse_script_doc(bytes)?.root,
    };
    let entries = crate::savefile::flatten_save(&root);
    Ok(LoadedSave {
        root,
        entries,
        style: SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        },
        format: SaveFormat::OpenBor(OpenBorSaveMeta {
            kind,
            original_bytes: bytes.to_vec(),
        }),
    })
}

pub fn serialize(meta: &OpenBorSaveMeta, new_root: &Value) -> Result<Vec<u8>, String> {
    let kind = meta.kind;
    let original_root = match kind {
        OpenBorKind::LevelSelect => levels_to_json(&meta.original_bytes)?,
        OpenBorKind::HighScore => highscore_to_json(&meta.original_bytes)?,
        OpenBorKind::Config => config_to_json(&meta.original_bytes)?,
        OpenBorKind::Script => parse_script_doc(&meta.original_bytes)?.root,
    };
    if &original_root == new_root {
        return Ok(meta.original_bytes.clone());
    }
    match kind {
        OpenBorKind::LevelSelect => {
            let mut out = meta.original_bytes.clone();
            let map = new_root
                .as_object()
                .ok_or_else(|| "OpenBOR save root must be an object".to_string())?;
            let count = out.len() / SAVELEVEL_SIZE;
            for (key, val) in map {
                let Some(idx_str) = key.strip_prefix("record_") else {
                    return Err(format!("unsupported OpenBOR save record {key:?}"));
                };
                let idx: usize = idx_str
                    .parse()
                    .map_err(|_| format!("invalid OpenBOR record name {key:?}"))?;
                if idx >= count {
                    return Err("OpenBOR save cannot add new difficulty records here".into());
                }
                let rec = &mut out[idx * SAVELEVEL_SIZE..(idx + 1) * SAVELEVEL_SIZE];
                let obj = val
                    .as_object()
                    .ok_or_else(|| "OpenBOR record must be an object".to_string())?;
                sync_level_record(rec, obj)?;
            }
            if !looks_like_levels(&out) {
                return Err("edited OpenBOR save failed format validation".into());
            }
            Ok(out)
        }
        OpenBorKind::HighScore => {
            let mut out = meta.original_bytes.clone();
            let map = new_root
                .as_object()
                .ok_or_else(|| "OpenBOR high-score root must be an object".to_string())?;
            sync_highscore(&mut out, map)?;
            if !looks_like_highscore(&out) {
                return Err("edited OpenBOR high-score file failed validation".into());
            }
            Ok(out)
        }
        OpenBorKind::Config => {
            let mut out = meta.original_bytes.clone();
            let map = new_root
                .as_object()
                .ok_or_else(|| "OpenBOR config root must be an object".to_string())?;
            sync_config(&mut out, map)?;
            if !looks_like_config(&out) {
                return Err("edited OpenBOR config file failed validation".into());
            }
            Ok(out)
        }
        OpenBorKind::Script => {
            let mut doc = parse_script_doc(&meta.original_bytes)?;
            sync_script(&mut doc, new_root)?;
            let out = doc.lines.concat().into_bytes();
            if !looks_like_script(&out) {
                return Err("edited OpenBOR script save failed validation".into());
            }
            Ok(out)
        }
    }
}

