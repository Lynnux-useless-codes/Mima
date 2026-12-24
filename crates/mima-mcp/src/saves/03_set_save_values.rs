fn set_save_values(args: &Value) -> Result<Value, String> {
    let raw = required_str(args, "path")?;
    let path = resolve_direct_save_path(&raw)?;
    let edits = args
        .get("edits")
        .and_then(Value::as_array)
        .ok_or_else(|| "`edits` is required and must be a non-empty array".to_string())?;
    if edits.is_empty() {
        return Err("`edits` must contain at least one edit".into());
    }
    if edits.len() > MAX_EDITS {
        return Err(format!("`edits` must contain at most {MAX_EDITS} entries"));
    }

    let mut sessions = sessions()?;
    ensure_session(&mut sessions, &path)?;
    let session = sessions
        .get_mut(&path)
        .ok_or_else(|| "save session disappeared".to_string())?;

    let mut specs: Vec<(usize, SaveEdit)> = Vec::with_capacity(edits.len());
    for (i, edit) in edits.iter().enumerate() {
        let obj = edit
            .as_object()
            .ok_or_else(|| format!("edits[{i}] must be an object with `path` and `value`"))?;
        let field = obj
            .get("path")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("edits[{i}].path is required and must be a non-empty string"))?;
        let value = obj
            .get("value")
            .ok_or_else(|| format!("edits[{i}].value is required"))?;
        let (idx, entry) = session
            .loaded
            .entries
            .iter()
            .enumerate()
            .find(|(_, entry)| entry.display == field)
            .ok_or_else(|| {
                format!(
                    "edits[{i}]: save field `{field}` not found; use list_save_fields for exact paths"
                )
            })?;
        let edit = value_to_save_edit(entry.kind, value)
            .map_err(|e| format!("edits[{i}] (`{field}`): {e}"))?;
        specs.push((idx, edit));
    }

    let pairs: Vec<(Vec<SaveKey>, SaveEdit)> = specs
        .iter()
        .map(|(idx, edit)| (session.loaded.entries[*idx].path.clone(), edit.clone()))
        .collect();
    let mut candidate = session.loaded.root.clone();
    mima_core::apply_save_edits(&mut candidate, &pairs)?;
    serialize_loaded_save(&candidate, &session.loaded.style, &session.loaded.format)
        .map_err(|e| format!("edits cannot be represented in this save format: {e}"))?;

    let mut affected: Vec<usize> = Vec::new();
    for (idx, _) in &specs {
        if !affected.contains(idx) {
            affected.push(*idx);
        }
    }
    let mut updates: Vec<(usize, Option<PendingChange>)> = Vec::with_capacity(affected.len());
    for &idx in &affected {
        let entry = session.loaded.entries[idx].clone();
        let new_value = save_value_at(&candidate, &entry.path)
            .cloned()
            .unwrap_or(Value::Null);
        let existing = session
            .pending
            .iter()
            .position(|change| change.path == entry.path);
        let old_value = match existing {
            Some(pi) => session.pending[pi].old.clone(),
            None => save_value_at(&session.loaded.root, &entry.path)
                .cloned()
                .unwrap_or(Value::Null),
        };
        if new_value == old_value {
            updates.push((idx, None));
        } else {
            updates.push((
                idx,
                Some(PendingChange {
                    path: entry.path,
                    display: entry.display,
                    kind: entry.kind,
                    old: old_value,
                    new: new_value,
                }),
            ));
        }
    }
    session.loaded.root = candidate;
    for (idx, update) in updates {
        let entry_path = session.loaded.entries[idx].path.clone();
        let existing = session
            .pending
            .iter()
            .position(|change| change.path == entry_path);
        match (existing, update) {
            (Some(pi), Some(change)) => session.pending[pi] = change,
            (Some(pi), None) => {
                session.pending.remove(pi);
            }
            (None, Some(change)) => session.pending.push(change),
            (None, None) => {}
        }
    }

    let dirty = !session.pending.is_empty();
    Ok(json!({
        "status": "staged",
        "path": path.to_string_lossy(),
        "written": false,
        "applied_edits": specs.len(),
        "pending_count": session.pending.len(),
        "dirty": dirty,
        "pending_changes": pending_list(&session.pending),
        "hint": if dirty {
            "Changes are staged in memory only. Review pending_changes with the user; only after \
             they confirm, call write_save with confirm=true to write the file (a .bak backup is kept)."
        } else {
            "No pending changes: the staged values match the file on disk."
        },
    }))
}

fn write_save(args: &Value) -> Result<Value, String> {
    let raw = required_str(args, "path")?;
    let path = resolve_direct_save_path(&raw)?;
    match args.get("confirm") {
        Some(Value::Bool(true)) => {}
        Some(Value::Bool(false)) | None | Some(Value::Null) => {
            return Err("Refusing to write without confirmation: review pending_changes with the \
                        user, then call write_save again with `confirm: true`."
                .into());
        }
        Some(_) => return Err("`confirm` must be a boolean".into()),
    }
    let mut sessions = sessions()?;
    let session = sessions.get_mut(&path).ok_or_else(|| {
        format!(
            "save file `{}` is not loaded; call load_save first",
            path.display()
        )
    })?;
    if session.pending.is_empty() {
        return Err("No staged save changes to write; call set_save_values first.".into());
    }
    let current_stamp = disk_stamp(&path)?;
    if current_stamp != session.stamp {
        return Err(format!(
            "The save file `{}` changed on disk since it was loaded; staged changes were NOT \
             written. Call load_save to reload it (discarding staged changes) and stage edits again.",
            path.display()
        ));
    }
    let pending_count = session.pending.len();
    let changes = pending_list(&session.pending);
    let backup = backup_path(&path);
    write_loaded_save_file(
        &path,
        &session.loaded.root,
        &session.loaded.style,
        &session.loaded.format,
    )
    .map_err(|e| format!("cannot write save file `{}`: {e}", path.display()))?;

    // Reload from disk so subsequent edits use the freshly written file as
    // their baseline and staged changes are cleared.
    let fresh = load_fresh(&path)?;
    let format = format_name(&fresh.loaded.format).to_string();
    let field_count = fresh.loaded.entries.len();
    *session = fresh;
    Ok(json!({
        "status": "written",
        "path": path.to_string_lossy(),
        "written": true,
        "format": format,
        "field_count": field_count,
        "changed_fields": pending_count,
        "changes": changes,
        "backup_path": backup.to_string_lossy(),
        "backup_created": backup.is_file(),
        "dirty": false,
        "pending_count": 0,
        "hint": "Save written and reloaded; staged changes cleared and the previous file kept as .bak.",
    }))
}

fn discard_save_changes(args: &Value) -> Result<Value, String> {
    let raw = required_str(args, "path")?;
    let path = resolve_direct_save_path(&raw)?;
    let mut sessions = sessions()?;
    let discarded = sessions
        .get(&path)
        .map(|session| session.pending.len())
        .unwrap_or(0);
    let fresh = load_fresh(&path)?;
    let mut out = info_json(&path, &fresh);
    sessions.insert(path, fresh);
    if let Some(map) = out.as_object_mut() {
        map.insert("status".into(), Value::String("discarded".into()));
        map.insert("discarded_changes".into(), json!(discarded));
    }
    Ok(out)
}

