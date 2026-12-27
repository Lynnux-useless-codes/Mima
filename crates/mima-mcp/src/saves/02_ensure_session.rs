fn ensure_session(
    sessions: &mut HashMap<PathBuf, SaveSession>,
    path: &Path,
) -> Result<(), String> {
    if !sessions.contains_key(path) {
        let session = load_fresh(path)?;
        sessions.insert(path.to_path_buf(), session);
    }
    Ok(())
}

fn backup_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "save".into());
    path.with_file_name(format!("{name}.bak"))
}

fn format_name(format: &SaveFormat) -> &'static str {
    match format {
        SaveFormat::Json => "JSON save",
        SaveFormat::KiriKiri(_) => "KiriKiri save",
        SaveFormat::RpgMakerMv => "RPG Maker MV save",
        SaveFormat::RenPy(_) => "Ren'Py save",
        SaveFormat::RenPyPersistent(_) => "Ren'Py persistent save",
        SaveFormat::OpenBor(_) => "OpenBOR save",
        SaveFormat::DotNet(_) => ".NET BinaryFormatter (Unity) save",
        SaveFormat::Es3(_) => "Easy Save 3 save",
        SaveFormat::Unreal(_) => "Unreal Engine save",
    }
}

fn kind_name(kind: SaveKind) -> &'static str {
    match kind {
        SaveKind::Bool => "bool",
        SaveKind::Int => "int",
        SaveKind::Float => "float",
        SaveKind::Str => "string",
    }
}

fn pending_json(change: &PendingChange) -> Value {
    json!({
        "path": change.display,
        "kind": kind_name(change.kind),
        "old": change.old,
        "new": change.new,
    })
}

fn pending_list(pending: &[PendingChange]) -> Value {
    Value::Array(pending.iter().map(pending_json).collect())
}

fn info_json(path: &Path, session: &SaveSession) -> Value {
    let mut kinds = [0usize; 4];
    for entry in &session.loaded.entries {
        match entry.kind {
            SaveKind::Bool => kinds[0] += 1,
            SaveKind::Int => kinds[1] += 1,
            SaveKind::Float => kinds[2] += 1,
            SaveKind::Str => kinds[3] += 1,
        }
    }
    let mut out = Map::new();
    out.insert("path".into(), Value::String(path.to_string_lossy().into_owned()));
    out.insert(
        "format".into(),
        Value::String(format_name(&session.loaded.format).into()),
    );
    out.insert("field_count".into(), json!(session.loaded.entries.len()));
    out.insert(
        "kinds".into(),
        json!({
            "bool": kinds[0],
            "int": kinds[1],
            "float": kinds[2],
            "string": kinds[3],
        }),
    );
    match &session.loaded.root {
        Value::Object(map) => {
            out.insert(
                "top_level_keys".into(),
                json!(map.keys().cloned().collect::<Vec<_>>()),
            );
        }
        Value::Array(items) => {
            out.insert("root_kind".into(), Value::String("array".into()));
            out.insert("root_length".into(), json!(items.len()));
        }
        _ => {
            out.insert("root_kind".into(), Value::String("scalar".into()));
        }
    }
    out.insert("pending_count".into(), json!(session.pending.len()));
    out.insert("dirty".into(), json!(!session.pending.is_empty()));
    out.insert("pending_changes".into(), pending_list(&session.pending));
    Value::Object(out)
}

fn field_json(root: &Value, index: usize, entry: &SaveEntry) -> Value {
    json!({
        "index": index,
        "path": entry.display,
        "kind": kind_name(entry.kind),
        "template": mima_core::template_path(&entry.path),
        "value": save_value_at(root, &entry.path).cloned().unwrap_or(Value::Null),
    })
}

// ─── Tools ────────────────────────────────────────────────────────────────

fn load_save(args: &Value) -> Result<Value, String> {
    let raw = required_str(args, "path")?;
    let path = resolve_direct_save_path(&raw)?;
    let mut sessions = sessions()?;
    let discarded = sessions
        .get(&path)
        .map(|session| session.pending.len())
        .unwrap_or(0);
    let session = load_fresh(&path)?;
    let mut out = info_json(&path, &session);
    sessions.insert(path, session);
    if let Some(map) = out.as_object_mut() {
        map.insert("status".into(), Value::String("loaded".into()));
        map.insert(
            "discarded_pending_changes".into(),
            json!(discarded),
        );
        map.insert(
            "hint".into(),
            Value::String(
                "Use list_save_fields to browse fields, get_save_field for field context/notes, \
                 set_save_values to stage edits in memory, and write_save with confirm=true after \
                 user confirmation to write the file (a .bak backup is kept)."
                    .into(),
            ),
        );
    }
    Ok(out)
}

fn get_save_info(args: &Value) -> Result<Value, String> {
    let raw = required_str(args, "path")?;
    let path = resolve_direct_save_path(&raw)?;
    let mut sessions = sessions()?;
    ensure_session(&mut sessions, &path)?;
    let session = sessions
        .get(&path)
        .ok_or_else(|| "save session disappeared".to_string())?;
    Ok(info_json(&path, session))
}

fn list_save_fields(args: &Value) -> Result<Value, String> {
    let raw = required_str(args, "path")?;
    let path = resolve_direct_save_path(&raw)?;
    let offset = usize_arg(args, "offset", 0, 0, usize::MAX)?;
    let limit = usize_arg(args, "limit", DEFAULT_LIMIT, 1, MAX_LIMIT)?;
    let query = optional_str(args, "query")?
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());
    let kind = optional_str(args, "kind")?
        .map(|k| k.trim().to_lowercase())
        .filter(|k| !k.is_empty());
    if let Some(kind) = &kind {
        if !matches!(kind.as_str(), "bool" | "int" | "float" | "string") {
            return Err("`kind` must be one of: bool, int, float, string".into());
        }
    }

    let mut sessions = sessions()?;
    ensure_session(&mut sessions, &path)?;
    let session = sessions
        .get(&path)
        .ok_or_else(|| "save session disappeared".to_string())?;
    let root = &session.loaded.root;
    let matches: Vec<usize> = session
        .loaded
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            kind.as_deref()
                .map(|k| kind_name(entry.kind) == k)
                .unwrap_or(true)
        })
        .filter(|(_, entry)| match &query {
            None => true,
            Some(q) => {
                entry.display.to_lowercase().contains(q)
                    || save_entry_text(root, entry).to_lowercase().contains(q)
            }
        })
        .map(|(idx, _)| idx)
        .collect();
    let total_matches = matches.len();
    let start = offset.min(total_matches);
    let end = start.saturating_add(limit).min(total_matches);
    let fields: Vec<Value> = matches[start..end]
        .iter()
        .map(|&idx| {
            let entry = &session.loaded.entries[idx];
            field_json(root, idx, entry)
        })
        .collect();
    let has_more = end < total_matches;
    Ok(json!({
        "path": path.to_string_lossy(),
        "format": format_name(&session.loaded.format),
        "total_fields": session.loaded.entries.len(),
        "filtered_fields": total_matches,
        "offset": offset,
        "limit": limit,
        "returned": fields.len(),
        "has_more": has_more,
        "next_offset": if has_more { Some(end) } else { None },
        "fields": fields,
        "dirty": !session.pending.is_empty(),
    }))
}

fn get_save_field(args: &Value) -> Result<Value, String> {
    let raw = required_str(args, "path")?;
    let field = required_str(args, "field")?;
    let path = resolve_direct_save_path(&raw)?;
    let mut sessions = sessions()?;
    ensure_session(&mut sessions, &path)?;
    let session = sessions
        .get(&path)
        .ok_or_else(|| "save session disappeared".to_string())?;
    let (idx, entry) = session
        .loaded
        .entries
        .iter()
        .enumerate()
        .find(|(_, entry)| entry.display == field)
        .ok_or_else(|| {
            format!(
                "save field `{field}` not found in `{}`; use list_save_fields to find exact paths",
                path.display()
            )
        })?;
    let template = mima_core::template_path(&entry.path);
    let mut out = field_json(&session.loaded.root, idx, entry);
    let obj = out
        .as_object_mut()
        .ok_or_else(|| "invalid field JSON".to_string())?;
    obj.insert(
        "format".into(),
        Value::String(format_name(&session.loaded.format).into()),
    );
    if let Some(change) = session
        .pending
        .iter()
        .find(|change| change.path == entry.path)
    {
        obj.insert("pending".into(), Value::Bool(true));
        obj.insert("original_value".into(), change.old.clone());
        obj.insert("staged_value".into(), change.new.clone());
    } else {
        obj.insert("pending".into(), Value::Bool(false));
    }
    if let Some(facts) = mima_core::save_field_facts(&session.loaded, &template) {
        obj.insert(
            "facts".into(),
            json!({
                "key": facts.key,
                "sample_path": facts.sample_path,
                "type_label": facts.type_label,
                "count": facts.count,
                "examples": facts.examples,
                "context": facts.context,
            }),
        );
    }
    if let Some(config) = mima_core::config_dir() {
        if let Ok(mut map) = mima_core::load_save_knowledge(&config.join("saves.jsonl")) {
            if let Some(knowledge) = map.remove(&template) {
                obj.insert(
                    "knowledge".into(),
                    json!({
                        "note": knowledge.note,
                        "meanings": knowledge.meanings,
                        "unclear_reason": knowledge.unclear_reason,
                        "explained_at": knowledge.explained_at,
                        "model": knowledge.model,
                        "stale": knowledge.stale,
                    }),
                );
            }
        }
    }
    Ok(out)
}

fn value_to_save_edit(kind: SaveKind, value: &Value) -> Result<SaveEdit, String> {
    match kind {
        SaveKind::Bool => match value {
            Value::Bool(b) => Ok(SaveEdit::Bool(*b)),
            Value::String(s) => mima_core::parse_save_edit(kind, s),
            _ => Err("expected a boolean value".into()),
        },
        SaveKind::Int => match value {
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Ok(SaveEdit::Int(i))
                } else if let Some(u) = n.as_u64() {
                    Ok(SaveEdit::UInt(u))
                } else {
                    Err("expected an integer value".into())
                }
            }
            Value::String(s) => mima_core::parse_save_edit(kind, s),
            _ => Err("expected an integer value".into()),
        },
        SaveKind::Float => match value {
            Value::Number(n) => n
                .as_f64()
                .filter(|f| f.is_finite())
                .map(SaveEdit::Float)
                .ok_or_else(|| "expected a finite number".into()),
            Value::String(s) => mima_core::parse_save_edit(kind, s),
            _ => Err("expected a number value".into()),
        },
        SaveKind::Str => match value {
            Value::String(s) => Ok(SaveEdit::Str(s.clone())),
            _ => Err("expected a string value".into()),
        },
    }
}

