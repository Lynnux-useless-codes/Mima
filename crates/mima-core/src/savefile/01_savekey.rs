/// One step in a save entry's path: an object key or an array index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveKey {
    Key(String),
    Index(usize),
}

/// The scalar kind of an editable save entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveKind {
    Bool,
    Int,
    Float,
    Str,
}

/// One editable leaf value in a save file.
#[derive(Clone, Debug)]
pub struct SaveEntry {
    pub path: Vec<SaveKey>,
    pub display: String,
    pub kind: SaveKind,
}

/// A replacement value for a save entry.
#[derive(Clone, Debug)]
pub enum SaveEdit {
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    Str(String),
}

/// Formatting style detected from the original save text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveStyle {
    /// `None` = compact single-line, `Some(indent)` = pretty with that indent.
    pub indent: Option<Vec<u8>>,
    pub trailing_newline: bool,
    /// Original file used CRLF line endings.
    pub crlf: bool,
    /// Original file started with a UTF-8 BOM.
    pub bom: bool,
}

/// On-disk format of a loaded save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveFormat {
    Json,
    KiriKiri(KiriKiriStyle),
    /// RPG Maker MV `.rpgsave` / `.rmmzsave`-style JsonEx JSON, LZString
    /// compressed and Base64 encoded.
    RpgMakerMv,
    /// Ren'Py `.save` ZIP containing a pickled store/rollback log.
    RenPy(RenPySaveMeta),
    /// Ren'Py `persistent` file: zlib-compressed signed pickle.
    RenPyPersistent(RenPySaveMeta),
    /// OpenBOR native save/script/config/high-score data.
    OpenBor(OpenBorSaveMeta),
    /// .NET BinaryFormatter (NRBF) serialized save, used by some Unity games.
    DotNet(NrbfSaveMeta),
    /// Easy Save 3 (`.es3`) JSON / GZip / AES save.
    Es3(Es3SaveMeta),
    /// Unreal Engine EasyMultiSave compressed `.sav` property stream.
    Unreal(UnrealSaveMeta),
}

/// A parsed save file: the JSON-like tree plus its flattened editable entries.
#[derive(Clone, Debug)]
pub struct LoadedSave {
    pub root: Value,
    pub entries: Vec<SaveEntry>,
    pub style: SaveStyle,
    pub format: SaveFormat,
}

fn display_path(path: &[SaveKey]) -> String {
    let mut out = String::new();
    for seg in path {
        match seg {
            SaveKey::Key(k) => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(k);
            }
            SaveKey::Index(i) => out.push_str(&format!("[{i}]")),
        }
    }
    out
}

fn walk(value: &Value, path: &mut Vec<SaveKey>, out: &mut Vec<SaveEntry>) {
    match value {
        Value::Bool(_) => out.push(SaveEntry {
            display: display_path(path),
            path: path.clone(),
            kind: SaveKind::Bool,
        }),
        Value::Number(n) => {
            let kind = if n.as_i64().is_some() || n.as_u64().is_some() {
                SaveKind::Int
            } else {
                SaveKind::Float
            };
            out.push(SaveEntry {
                display: display_path(path),
                path: path.clone(),
                kind,
            });
        }
        Value::String(_) => out.push(SaveEntry {
            display: display_path(path),
            path: path.clone(),
            kind: SaveKind::Str,
        }),
        // Nulls and containers are not editable leaves.
        Value::Null => {}
        Value::Object(map) => {
            for (k, v) in map {
                path.push(SaveKey::Key(k.clone()));
                walk(v, path, out);
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                path.push(SaveKey::Index(i));
                walk(v, path, out);
                path.pop();
            }
        }
    }
}

/// Flatten a parsed save tree into its editable entries, in document order.
pub fn flatten_save(root: &Value) -> Vec<SaveEntry> {
    let mut out = Vec::new();
    walk(root, &mut Vec::new(), &mut out);
    out
}

/// RPG Maker JsonEx wraps arrays as `{"@c": id, "@a": [...]}` and adds `@c`
/// / `@` / `@r` metadata keys to objects.
fn rmm_array_items(v: &Value) -> Option<&Value> {
    let map = v.as_object()?;
    if !map.contains_key("@c") {
        return None;
    }
    let items = map.get("@a")?;
    if items.is_array() {
        Some(items)
    } else {
        None
    }
}

fn rmm_array_items_mut(v: &mut Value) -> Option<&mut Value> {
    match v {
        Value::Object(map) => {
            if !map.contains_key("@c") {
                return None;
            }
            let items = map.get_mut("@a")?;
            if items.is_array() {
                Some(items)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn push_scalar_entry(value: &Value, path: &[SaveKey], out: &mut Vec<SaveEntry>) {
    match value {
        Value::Bool(_) => out.push(SaveEntry {
            display: display_path(path),
            path: path.to_vec(),
            kind: SaveKind::Bool,
        }),
        Value::Number(n) => {
            let kind = if n.as_i64().is_some() || n.as_u64().is_some() {
                SaveKind::Int
            } else {
                SaveKind::Float
            };
            out.push(SaveEntry {
                display: display_path(path),
                path: path.to_vec(),
                kind,
            });
        }
        Value::String(_) => out.push(SaveEntry {
            display: display_path(path),
            path: path.to_vec(),
            kind: SaveKind::Str,
        }),
        _ => {}
    }
}

fn walk_rmm(value: &Value, path: &mut Vec<SaveKey>, out: &mut Vec<SaveEntry>) {
    if let Some(Value::Array(items)) = rmm_array_items(value) {
        for (i, item) in items.iter().enumerate() {
            path.push(SaveKey::Index(i));
            walk_rmm(item, path, out);
            path.pop();
        }
        return;
    }
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if k.starts_with('@') {
                    continue;
                }
                path.push(SaveKey::Key(k.clone()));
                walk_rmm(v, path, out);
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                path.push(SaveKey::Index(i));
                walk_rmm(item, path, out);
                path.pop();
            }
        }
        Value::Null => {}
        other => push_scalar_entry(other, path, out),
    }
}

fn walk_es3(value: &Value, path: &mut Vec<SaveKey>, out: &mut Vec<SaveEntry>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if k == "__type" {
                    continue;
                }
                path.push(SaveKey::Key(k.clone()));
                walk_es3(v, path, out);
                path.pop();
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                path.push(SaveKey::Index(i));
                walk_es3(v, path, out);
                path.pop();
            }
        }
        Value::Null => {}
        other => push_scalar_entry(other, path, out),
    }
}

/// Flatten a save tree using format-specific rules (RPG Maker hides JsonEx
/// metadata and transparently unwraps `@a` array wrappers; ES3 hides `__type`
/// wrapper metadata).
pub fn flatten_save_for_format(root: &Value, format: &SaveFormat) -> Vec<SaveEntry> {
    match format {
        SaveFormat::RpgMakerMv => {
            let mut out = Vec::new();
            walk_rmm(root, &mut Vec::new(), &mut out);
            out
        }
        SaveFormat::Es3(_) => {
            let mut out = Vec::new();
            walk_es3(root, &mut Vec::new(), &mut out);
            out
        }
        _ => flatten_save(root),
    }
}

/// Look up a JSON value by path. RPG Maker array wrappers are transparent.
pub fn save_value_at<'a>(root: &'a Value, path: &[SaveKey]) -> Option<&'a Value> {
    value_at(root, path)
}

fn value_at<'a>(mut cur: &'a Value, path: &[SaveKey]) -> Option<&'a Value> {
    for seg in path {
        if let Some(items) = rmm_array_items(cur) {
            cur = items;
        }
        cur = match (cur, seg) {
            (Value::Object(map), SaveKey::Key(k)) => map.get(k)?,
            (Value::Array(items), SaveKey::Index(i)) => items.get(*i)?,
            _ => return None,
        };
    }
    if let Some(items) = rmm_array_items(cur) {
        cur = items;
    }
    Some(cur)
}

fn value_mut<'a>(mut cur: &'a mut Value, path: &[SaveKey]) -> Option<&'a mut Value> {
    for seg in path {
        if rmm_array_items(cur).is_some() {
            cur = rmm_array_items_mut(cur)?;
        }
        cur = match (cur, seg) {
            (Value::Object(map), SaveKey::Key(k)) => map.get_mut(k)?,
            (Value::Array(items), SaveKey::Index(i)) => items.get_mut(*i)?,
            _ => return None,
        };
    }
    if rmm_array_items(cur).is_some() {
        cur = rmm_array_items_mut(cur)?;
    }
    Some(cur)
}

/// Current value of an entry as editable text (numbers keep their JSON
/// spelling, so `0.0` stays `0.0`).
pub fn save_entry_text(root: &Value, entry: &SaveEntry) -> String {
    match value_at(root, &entry.path) {
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

/// Current boolean value of an entry, if it is a bool.
pub fn save_entry_bool(root: &Value, entry: &SaveEntry) -> Option<bool> {
    match value_at(root, &entry.path) {
        Some(Value::Bool(b)) => Some(*b),
        _ => None,
    }
}

