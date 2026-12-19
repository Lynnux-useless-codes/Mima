//! MCP Save Editor tools: load one direct save file, inspect its editable
//! fields, stage value changes in memory, and write them back only after an
//! explicit confirmation. Every write keeps a `.bak` backup via
//! `mima_core::write_loaded_save_file`.

use mima_core::savefile::{
    LoadedSave, SaveEdit, SaveEntry, SaveFormat, SaveKey, SaveKind, load_save_path,
    save_entry_text, save_value_at, serialize_loaded_save, write_loaded_save_file,
};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::SystemTime;

const DEFAULT_LIMIT: usize = 50;
const MAX_LIMIT: usize = 500;
const MAX_EDITS: usize = 1000;

static SESSIONS: LazyLock<Mutex<HashMap<PathBuf, SaveSession>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone, PartialEq, Eq)]
struct DiskStamp {
    len: u64,
    modified: Option<SystemTime>,
    hash: u64,
}

struct SaveSession {
    loaded: LoadedSave,
    pending: Vec<PendingChange>,
    stamp: DiskStamp,
}

#[derive(Clone)]
struct PendingChange {
    path: Vec<SaveKey>,
    display: String,
    kind: SaveKind,
    old: Value,
    new: Value,
}

fn sessions() -> Result<MutexGuard<'static, HashMap<PathBuf, SaveSession>>, String> {
    SESSIONS
        .lock()
        .map_err(|_| "save session state is unavailable".to_string())
}

pub fn definitions() -> Vec<Value> {
    let path_prop = json!({
        "type": "string",
        "description": "Absolute path to one direct save file (not a folder). Folders are rejected; \
                        the MCP server never scans directories."
    });
    vec![
        json!({
            "name": "load_save",
            "title": "Load a save file",
            "description": "Load one direct save file into the MCP save session. `path` must point \
                            to a save file, never a folder (no folder scanning). Supports JSON/SAV, \
                            KiriKiri, RPG Maker MV, Ren'Py, OpenBOR, Unity .NET BinaryFormatter and \
                            Easy Save 3 .es3/.txt saves. Read-only until write_save: staged edits \
                            replace any unsaved in-memory edits for the same file. Returns format, \
                            field counts, top-level keys, and pending-change state.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": path_prop },
                "required": ["path"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "get_save_info",
            "title": "Show save file info",
            "description": "Show summary info for a direct save file: format, field counts by kind, \
                            top-level keys, and staged (unsaved) pending changes. Loads the file \
                            into the session automatically if it is not loaded yet. `path` must be \
                            a file, not a folder.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": path_prop },
                "required": ["path"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "list_save_fields",
            "title": "List editable save fields",
            "description": "List editable scalar fields from a direct save file with pagination. \
                            Each field has `path`, `kind` (bool/int/float/string), `value`, and \
                            `template` (array indices collapsed for field-note lookup). Filter by \
                            `query` (case-insensitive substring of path or displayed value) and/or \
                            `kind`. Use the returned `path` with set_save_values.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": path_prop,
                    "query": {
                        "type": "string",
                        "description": "Optional case-insensitive substring to match against a \
                                        field's path or value text."
                    },
                    "kind": {
                        "type": "string",
                        "enum": ["bool", "int", "float", "string"],
                        "description": "Optional scalar kind filter."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Number of matching fields to skip."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_LIMIT,
                        "default": DEFAULT_LIMIT,
                        "description": "Maximum number of fields to return."
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "get_save_field",
            "title": "Show one save field",
            "description": "Show one editable field by its exact `path` (as returned by \
                            list_save_fields), including deterministic field context/examples and \
                            any saved field note/explanations from Mima's saves.jsonl. Values shown \
                            include staged pending edits.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": path_prop,
                    "field": {
                        "type": "string",
                        "description": "Exact field path from list_save_fields, e.g. `gold.value` \
                                        or `items[0].rarity`."
                    }
                },
                "required": ["path", "field"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "set_save_values",
            "title": "Stage save value changes",
            "description": "Stage value edits in memory for a direct save file. Does NOT write to \
                            disk. Each edit names an existing field `path` (from list_save_fields) \
                            and its new JSON `value`; numeric/string forms matching the field kind \
                            are accepted. All edits are validated and serialized with the file's \
                            format before being accepted. Shows old/new pending changes to review \
                            with the user; call write_save with confirm=true only after they \
                            confirm.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": path_prop,
                    "edits": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": MAX_EDITS,
                        "description": "Fields to change. Repeating a path keeps its original old \
                                        value and uses the last new value.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "path": {
                                    "type": "string",
                                    "description": "Exact field path from list_save_fields."
                                },
                                "value": {
                                    "description": "New value (boolean, number, or string; \
                                                    string forms are also accepted for scalars)."
                                }
                            },
                            "required": ["path", "value"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["path", "edits"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "write_save",
            "title": "Write staged save changes",
            "description": "Write the staged changes of a loaded direct save file back to disk in \
                            the file's original format, keeping the previous file as `<name>.bak`. \
                            Requires `confirm: true` and at least one pending change. Refuses if the \
                            file changed on disk since it was loaded. Review pending_changes with \
                            the user and get their confirmation before calling this tool.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": path_prop,
                    "confirm": {
                        "type": "boolean",
                        "description": "Must be true. Set only after the user confirms the listed \
                                        save changes should be written to disk."
                    }
                },
                "required": ["path", "confirm"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": true,
                "idempotentHint": false,
                "openWorldHint": false
            }
        }),
        json!({
            "name": "discard_save_changes",
            "title": "Discard staged save changes",
            "description": "Throw away unsaved in-memory staged edits for a direct save file and \
                            reload its current contents from disk. Never modifies the file on disk.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": path_prop },
                "required": ["path"],
                "additionalProperties": false
            },
            "annotations": {
                "readOnlyHint": false,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }),
    ]
}

/// Dispatch Save Editor tools. Returns `None` when `name` is not a save tool.
pub fn call(name: &str, args: &Value) -> Option<Result<Value, String>> {
    Some(match name {
        "load_save" => load_save(args),
        "get_save_info" => get_save_info(args),
        "list_save_fields" => list_save_fields(args),
        "get_save_field" => get_save_field(args),
        "set_save_values" => set_save_values(args),
        "write_save" => write_save(args),
        "discard_save_changes" => discard_save_changes(args),
        _ => return None,
    })
}

// ─── Argument helpers ─────────────────────────────────────────────────────

fn required_str(args: &Value, key: &str) -> Result<String, String> {
    match args.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.clone()),
        Some(Value::String(_)) | None | Some(Value::Null) => {
            Err(format!("`{key}` is required and must be a non-empty string"))
        }
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

fn optional_str(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("`{key}` must be a string")),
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

// ─── Path / session helpers ────────────────────────────────────────────────

fn resolve_direct_save_path(raw: &str) -> Result<PathBuf, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("`path` is required and must be a file path".into());
    }
    let path = PathBuf::from(raw);
    let meta = std::fs::metadata(&path)
        .map_err(|e| format!("cannot access save path `{raw}`: {e}"))?;
    if meta.is_dir() {
        return Err(format!(
            "`{raw}` is a directory; save tools only accept a direct save file path, not a folder"
        ));
    }
    if !meta.is_file() {
        return Err(format!("`{raw}` is not a regular save file"));
    }
    std::fs::canonicalize(&path)
        .map_err(|e| format!("cannot resolve save path `{raw}`: {e}"))
}

fn disk_stamp(path: &Path) -> Result<DiskStamp, String> {
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("cannot stat save file `{}`: {e}", path.display()))?;
    let bytes = std::fs::read(path)
        .map_err(|e| format!("cannot read save file `{}`: {e}", path.display()))?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    Ok(DiskStamp {
        len: meta.len(),
        modified: meta.modified().ok(),
        hash: hasher.finish(),
    })
}

fn load_fresh(path: &Path) -> Result<SaveSession, String> {
    let loaded = load_save_path(path)
        .map_err(|e| format!("cannot load save file `{}`: {e}", path.display()))?;
    let stamp = disk_stamp(path)?;
    Ok(SaveSession {
        loaded,
        pending: Vec::new(),
        stamp,
    })
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-mcp-save-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn call_ok(name: &str, args: Value) -> Value {
        call(name, &args)
            .unwrap_or_else(|| panic!("unknown save tool {name}"))
            .unwrap_or_else(|e| panic!("{name} failed: {e}"))
    }

    fn call_err(name: &str, args: Value) -> String {
        call(name, &args)
            .unwrap_or_else(|| panic!("unknown save tool {name}"))
            .err()
            .unwrap_or_else(|| panic!("{name} unexpectedly succeeded"))
    }

    #[test]
    fn save_tools_reject_directories() {
        let dir = temp_dir("dir-reject");
        let path = dir.to_string_lossy().into_owned();
        let err = call_err("load_save", json!({"path": path}));
        assert!(err.contains("directory"), "{err}");
        assert!(err.contains("direct save file"), "{err}");
        let err = call_err("get_save_info", json!({"path": path}));
        assert!(err.contains("direct save file"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_tools_view_stage_confirm_write_and_discard() {
        let dir = temp_dir("json-flow");
        let path = dir.join("save.json");
        let original = r#"{"gold":10,"name":"A","ratio":0.0,"alive":true,"items":[{"id":1},{"id":2}]}"#;
        std::fs::write(&path, original).unwrap();
        let path_str = path.to_string_lossy().into_owned();

        let loaded = call_ok("load_save", json!({"path": path_str}));
        assert_eq!(loaded["status"], "loaded");
        assert_eq!(loaded["format"], "JSON save");
        assert_eq!(loaded["field_count"], 6);
        assert_eq!(loaded["top_level_keys"], json!(["gold", "name", "ratio", "alive", "items"]));
        assert_eq!(loaded["dirty"], false);

        let info = call_ok("get_save_info", json!({"path": path_str}));
        assert_eq!(info["field_count"], 6);
        assert_eq!(info["kinds"]["int"], 3);
        assert_eq!(info["kinds"]["string"], 1);
        assert_eq!(info["kinds"]["float"], 1);
        assert_eq!(info["kinds"]["bool"], 1);

        let all = call_ok("list_save_fields", json!({"path": path_str, "limit": 3}));
        assert_eq!(all["total_fields"], 6);
        assert_eq!(all["returned"], 3);
        assert_eq!(all["has_more"], true);
        assert_eq!(all["next_offset"], 3);
        assert_eq!(all["fields"][0]["path"], "gold");
        assert_eq!(all["fields"][0]["kind"], "int");
        assert_eq!(all["fields"][0]["value"], 10);

        let filtered = call_ok(
            "list_save_fields",
            json!({"path": path_str, "query": "ITEMS", "kind": "int"}),
        );
        assert_eq!(filtered["filtered_fields"], 2);
        assert_eq!(filtered["fields"][0]["path"], "items[0].id");
        assert_eq!(filtered["fields"][1]["value"], 2);

        let field = call_ok(
            "get_save_field",
            json!({"path": path_str, "field": "items[1].id"}),
        );
        assert_eq!(field["value"], 2);
        assert_eq!(field["template"], "items[].id");

        // Stage changes in memory; disk file stays untouched.
        let staged = call_ok(
            "set_save_values",
            json!({
                "path": path_str,
                "edits": [
                    {"path": "gold", "value": 99},
                    {"path": "name", "value": "B"},
                    {"path": "ratio", "value": "1.5"},
                    {"path": "alive", "value": false},
                    {"path": "items[1].id", "value": 22}
                ]
            }),
        );
        assert_eq!(staged["written"], false);
        assert_eq!(staged["dirty"], true);
        assert_eq!(staged["pending_count"], 5);
        assert_eq!(staged["pending_changes"][0]["old"], 10);
        assert_eq!(staged["pending_changes"][0]["new"], 99);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

        // A staged view reflects the new values and original values.
        let view = call_ok("list_save_fields", json!({"path": path_str, "query": "gold"}));
        assert_eq!(view["fields"][0]["value"], 99);
        let field = call_ok("get_save_field", json!({"path": path_str, "field": "gold"}));
        assert_eq!(field["value"], 99);
        assert_eq!(field["original_value"], 10);
        assert_eq!(field["pending"], true);

        // Writing requires explicit confirmation.
        let refused = call_err("write_save", json!({"path": path_str, "confirm": false}));
        assert!(refused.contains("confirm"), "{refused}");
        let refused = call_err("write_save", json!({"path": path_str}));
        assert!(refused.contains("confirm"), "{refused}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);

        let written = call_ok("write_save", json!({"path": path_str, "confirm": true}));
        assert_eq!(written["written"], true);
        assert_eq!(written["changed_fields"], 5);
        assert_eq!(written["backup_created"], true);
        assert_eq!(written["dirty"], false);
        assert_eq!(std::fs::read_to_string(dir.join("save.json.bak")).unwrap(), original);
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert!(on_disk.contains("\"gold\":99"), "{on_disk}");
        assert!(on_disk.contains("\"name\":\"B\""), "{on_disk}");
        assert!(on_disk.contains("\"ratio\":1.5"), "{on_disk}");
        assert!(on_disk.contains("\"alive\":false"), "{on_disk}");
        assert!(on_disk.contains("\"id\":22"), "{on_disk}");
        let reloaded = call_ok("get_save_info", json!({"path": path_str}));
        assert_eq!(reloaded["dirty"], false);
        assert_eq!(reloaded["pending_count"], 0);

        // Stage then discard: disk file and session stay at the written value.
        call_ok(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "gold", "value": 5}]}),
        );
        let discarded = call_ok("discard_save_changes", json!({"path": path_str}));
        assert_eq!(discarded["discarded_changes"], 1);
        assert_eq!(discarded["dirty"], false);
        let view = call_ok("list_save_fields", json!({"path": path_str, "query": "gold"}));
        assert_eq!(view["fields"][0]["value"], 99);

        // Editing back to the original baseline clears the pending change.
        call_ok(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "gold", "value": 1}]}),
        );
        let staged = call_ok(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "gold", "value": 99}]}),
        );
        assert_eq!(staged["pending_count"], 0);
        assert_eq!(staged["dirty"], false);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_tools_validate_edits_and_disk_staleness() {
        let dir = temp_dir("validation");
        let path = dir.join("save.json");
        std::fs::write(&path, r#"{"gold":1,"name":"x","f":1.0,"b":true}"#).unwrap();
        let path_str = path.to_string_lossy().into_owned();
        call_ok("load_save", json!({"path": path_str}));

        // Unknown field.
        let err = call_err(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "missing", "value": 2}]}),
        );
        assert!(err.contains("not found"), "{err}");
        // Wrong value type.
        let err = call_err(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "gold", "value": "nope"}]}),
        );
        assert!(err.contains("invalid integer"), "{err}");
        let err = call_err(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "name", "value": 3}]}),
        );
        assert!(err.contains("string"), "{err}");
        // No partial application after a failing edit.
        let err = call_err(
            "set_save_values",
            json!({"path": path_str, "edits": [
                {"path": "gold", "value": 5},
                {"path": "name", "value": 4}
            ]}),
        );
        assert!(err.contains("string"), "{err}");
        let view = call_ok("list_save_fields", json!({"path": path_str, "query": "gold"}));
        assert_eq!(view["fields"][0]["value"], 1);

        call_ok(
            "set_save_values",
            json!({"path": path_str, "edits": [{"path": "gold", "value": 5}]}),
        );
        // External change invalidates the write.
        std::fs::write(&path, r#"{"gold":2,"name":"x","f":1.0,"b":true}"#).unwrap();
        let err = call_err("write_save", json!({"path": path_str, "confirm": true}));
        assert!(err.contains("changed on disk"), "{err}");
        assert!(std::fs::read_to_string(&path).unwrap().contains("\"gold\":2"));

        let reloaded = call_ok("load_save", json!({"path": path_str}));
        assert_eq!(reloaded["discarded_pending_changes"], 1);
        let view = call_ok("list_save_fields", json!({"path": path_str, "query": "gold"}));
        assert_eq!(view["fields"][0]["value"], 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_tools_load_direct_es3_txt_file_read_only() {
        let path = PathBuf::from(
            "/home/lynnux/Games/umu/xlibrary/drive_c/users/lynnux/AppData/LocalLow/KeganiLab/NtrHouse/Save/Save1.txt",
        );
        if !path.is_file() {
            return;
        }
        let before = std::fs::read(&path).unwrap();
        let path_str = path.to_string_lossy().into_owned();
        let loaded = call_ok("load_save", json!({"path": path_str}));
        assert_eq!(loaded["format"], "Easy Save 3 save");
        assert_eq!(loaded["dirty"], false);
        let fields = call_ok(
            "list_save_fields",
            json!({"path": path_str, "query": "CurrentGold"}),
        );
        assert!(fields["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "CurrentGold.value"));
        // No metadata wrappers are advertised as editable fields.
        let meta = call_ok(
            "list_save_fields",
            json!({"path": path_str, "query": "__type", "limit": 1}),
        );
        assert_eq!(meta["filtered_fields"], 0);
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn save_tools_edit_es3_fixture_and_keep_encryption() {
        let dir = temp_dir("es3");
        let path = dir.join("slot.es3");
        let fixture = include_bytes!("../../mima-core/tests/fixtures/es3_sample.es3");
        std::fs::write(&path, fixture).unwrap();
        let path_str = path.to_string_lossy().into_owned();
        let loaded = call_ok("load_save", json!({"path": path_str}));
        assert_eq!(loaded["format"], "Easy Save 3 save");
        let fields = call_ok(
            "list_save_fields",
            json!({"path": path_str, "query": "gold.value"}),
        );
        assert_eq!(fields["fields"][0]["value"], 0);
        let staged = call_ok(
            "set_save_values",
            json!({"path": path_str, "edits": [
                {"path": "gold.value", "value": 4321},
                {"path": "dict.value.-7.value", "value": false}
            ]}),
        );
        assert_eq!(staged["pending_count"], 2);
        call_ok("write_save", json!({"path": path_str, "confirm": true}));
        assert_eq!(std::fs::read(dir.join("slot.es3.bak")).unwrap(), fixture);
        let written = std::fs::read(&path).unwrap();
        assert_ne!(written, fixture);
        assert!(mima_core::nrbf::looks_like_nrbf_save(&written) == false);
        let loaded = mima_core::load_save_path(&path).unwrap();
        assert!(matches!(loaded.format, SaveFormat::Es3(_)));
        assert_eq!(loaded.root["gold"]["value"], 4321);
        assert_eq!(loaded.root["dict"]["value"]["-7"]["value"], false);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_tool_definitions_are_distinct_and_dispatchable() {
        let defs = definitions();
        let names: Vec<&str> = defs
            .iter()
            .filter_map(|d| d.get("name").and_then(Value::as_str))
            .collect();
        for expected in [
            "load_save",
            "get_save_info",
            "list_save_fields",
            "get_save_field",
            "set_save_values",
            "write_save",
            "discard_save_changes",
        ] {
            assert!(names.contains(&expected), "missing {expected}");
            assert!(call(expected, &json!({})).is_some());
        }
        assert_eq!(
            names.len(),
            names.iter().collect::<std::collections::HashSet<_>>().len()
        );
        assert!(call("not_a_tool", &json!({})).is_none());
        let all = crate::tools::definitions();
        let all_names: Vec<&str> = all
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|d| d.get("name").and_then(Value::as_str))
            .collect();
        assert!(all_names.contains(&"load_save"));
        assert!(all_names.contains(&"list_projects"));
    }
}
