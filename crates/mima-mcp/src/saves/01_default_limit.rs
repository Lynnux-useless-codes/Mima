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

