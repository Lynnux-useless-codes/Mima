//! JSON save-file editing (Save Editor).
//!
//! Flattens a parsed JSON save into editable scalar leaves (bool / int /
//! float / string), applies edits back into the tree, and serializes with
//! the file's original formatting style: key order is preserved, compact
//! single-line files stay compact, pretty files keep their indent width
//! and trailing-newline convention.

use crate::es3_save::Es3SaveMeta;
use crate::ksd::{self, KiriKiriStyle};
use crate::nrbf::NrbfSaveMeta;
use crate::openbor_save::OpenBorSaveMeta;
use crate::renpy_save::RenPySaveMeta;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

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

/// Detect compact-vs-pretty formatting (and indent width) from save text.
pub fn detect_style(text: &str) -> SaveStyle {
    let bom = text.starts_with('\u{feff}');
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let crlf = body.contains("\r\n");
    let trailing_newline = body.ends_with('\n');
    let nonempty_lines = body.lines().filter(|line| !line.trim().is_empty()).count();
    // One content line is compact JSON, even if the file ends with a newline.
    let indent = if nonempty_lines <= 1 {
        None
    } else {
        Some(
            body.lines()
                .find_map(|line| {
                    let trimmed = line.trim_start_matches([' ', '\t']);
                    let width = line.len() - trimmed.len();
                    if width > 0 && !trimmed.is_empty() {
                        Some(line[..width].as_bytes().to_vec())
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| b"  ".to_vec()),
        )
    };
    SaveStyle {
        indent,
        trailing_newline,
        crlf,
        bom,
    }
}

/// Parse save text into a tree, its style, and its editable entries.
pub fn load_save_text(text: &str) -> Result<LoadedSave, String> {
    let style = detect_style(text);
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let root: Value = serde_json::from_str(body).map_err(|e| format!("not valid JSON: {e}"))?;
    let entries = flatten_save(&root);
    Ok(LoadedSave {
        root,
        entries,
        style,
        format: SaveFormat::Json,
    })
}

/// Read and parse a save file (JSON, KiriKiri `.ksd`/`.kdt`, RPG Maker MV
/// `.rpgsave`).
pub fn load_save_path(path: &Path) -> Result<LoadedSave, String> {
    let is_rpgsave = path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("rpgsave"))
        .unwrap_or(false);
    let is_es3 = path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("es3"))
        .unwrap_or(false);
    let bytes = std::fs::read(path).map_err(|e| format!("read failed: {e}"))?;
    load_save_bytes_impl(&bytes, is_rpgsave, is_es3)
}

/// Parse save bytes, auto-detecting JSON, KiriKiri `.ksd`/`.kdt`, or an RPG
/// Maker `.rpgsave` LZString payload.
pub fn load_save_bytes(bytes: &[u8]) -> Result<LoadedSave, String> {
    load_save_bytes_impl(bytes, false, false)
}

fn load_save_bytes_impl(
    bytes: &[u8],
    rpg_hint: bool,
    es3_hint: bool,
) -> Result<LoadedSave, String> {
    if ksd::is_kirikiri_save(bytes) || (bytes.len() >= 2 && bytes[0] == 0xfe && bytes[1] == 0xfe) {
        let (root, kstyle) = ksd::decode(bytes)?;
        let entries = flatten_save(&root);
        let style = SaveStyle {
            indent: Some(vec![b' '; kstyle.indent]),
            trailing_newline: kstyle.trailing_newline,
            crlf: kstyle.crlf,
            bom: false,
        };
        return Ok(LoadedSave {
            root,
            entries,
            style,
            format: SaveFormat::KiriKiri(kstyle),
        });
    }
    if crate::renpy_save::is_renpy_save(bytes) {
        return crate::renpy_save::load_save(bytes);
    }
    if crate::renpy_save::is_renpy_persistent(bytes) {
        return crate::renpy_save::load_save_persistent(bytes);
    }
    if let Some(kind) = crate::openbor_save::detect(bytes) {
        return crate::openbor_save::load_save(bytes, kind);
    }
    if crate::nrbf::looks_like_nrbf_save(bytes) {
        return crate::nrbf::load_save(bytes);
    }
    if es3_hint || crate::es3_save::looks_like_es3_bytes(bytes) {
        return crate::es3_save::load_save(bytes);
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|e| format!("not valid UTF-8 JSON: {e}"))?;
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let trimmed = body.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let root: Value = serde_json::from_str(body)
            .map_err(|e| format!("not valid JSON: {e}"))?;
        let format = if rpg_hint {
            SaveFormat::RpgMakerMv
        } else {
            SaveFormat::Json
        };
        let entries = flatten_save_for_format(&root, &format);
        let style = if rpg_hint {
            SaveStyle {
                indent: None,
                trailing_newline: false,
                crlf: false,
                bom: false,
            }
        } else {
            detect_style(text)
        };
        return Ok(LoadedSave {
            root,
            entries,
            style,
            format,
        });
    }
    // RPG Maker MV saves are LZString-compressed Base64 JSON.
    let json = crate::lzstring::decompress_from_base64(body)
        .map_err(|_| "not valid JSON".to_string())?;
    let root: Value = serde_json::from_str(&json)
        .map_err(|e| format!("not valid RPG Maker save JSON: {e}"))?;
    let format = SaveFormat::RpgMakerMv;
    let entries = flatten_save_for_format(&root, &format);
    Ok(LoadedSave {
        root,
        entries,
        style: SaveStyle {
            indent: None,
            trailing_newline: false,
            crlf: false,
            bom: false,
        },
        format,
    })
}

/// Parse one UI text value according to its kind. Error messages name the
/// expected scalar type; the caller adds the entry key.
pub fn parse_save_edit(kind: SaveKind, text: &str) -> Result<SaveEdit, String> {
    let trimmed = text.trim();
    match kind {
        SaveKind::Bool => match trimmed {
            "true" => Ok(SaveEdit::Bool(true)),
            "false" => Ok(SaveEdit::Bool(false)),
            _ => Err(format!("expected true or false, got '{trimmed}'")),
        },
        SaveKind::Int => {
            if let Ok(i) = trimmed.parse::<i64>() {
                Ok(SaveEdit::Int(i))
            } else if let Ok(u) = trimmed.parse::<u64>() {
                Ok(SaveEdit::UInt(u))
            } else {
                Err(format!("invalid integer '{trimmed}'"))
            }
        }
        SaveKind::Float => match trimmed.parse::<f64>() {
            Ok(v) if v.is_finite() => Ok(SaveEdit::Float(v)),
            _ => Err(format!("invalid number '{trimmed}'")),
        },
        SaveKind::Str => Ok(SaveEdit::Str(text.to_string())),
    }
}

/// Apply edits to the tree in place. Paths are applied in order.
pub fn apply_save_edits(
    root: &mut Value,
    edits: &[(Vec<SaveKey>, SaveEdit)],
) -> Result<(), String> {
    for (path, edit) in edits {
        let new_value = match edit {
            SaveEdit::Bool(b) => Value::Bool(*b),
            SaveEdit::Int(i) => Value::Number((*i).into()),
            SaveEdit::UInt(u) => Value::Number((*u).into()),
            SaveEdit::Float(f) => {
                if !f.is_finite() {
                    return Err(format!(
                        "non-finite number for {}",
                        display_path(path)
                    ));
                }
                Value::Number(
                    serde_json::Number::from_f64(*f)
                        .ok_or_else(|| format!("invalid number for {}", display_path(path)))?,
                )
            }
            SaveEdit::Str(s) => Value::String(s.clone()),
        };
        let slot = value_mut(root, path)
            .ok_or_else(|| format!("save entry {} not found", display_path(path)))?;
        *slot = new_value;
    }
    Ok(())
}

/// Insert a new field into an object or a new element into an array at
/// `path`. Object fields must not already exist. Array indices append when
/// `index == len`; smaller indices insert before the current element.
pub fn insert_save_value(
    root: &mut Value,
    path: &[SaveKey],
    value: Value,
) -> Result<(), String> {
    let Some((last, parent_path)) = path.split_last() else {
        return Err("cannot insert at the root".into());
    };
    let parent = value_mut(root, parent_path)
        .ok_or_else(|| format!("parent of {} not found", display_path(path)))?;
    match (parent, last) {
        (Value::Object(map), SaveKey::Key(key)) => {
            if map.contains_key(key) {
                return Err(format!("field {key:?} already exists"));
            }
            map.insert(key.clone(), value);
            Ok(())
        }
        (Value::Array(items), SaveKey::Index(index)) => {
            if *index > items.len() {
                return Err(format!(
                    "array index {index} out of range (len {})",
                    items.len()
                ));
            }
            if *index == items.len() {
                items.push(value);
            } else {
                items.insert(*index, value);
            }
            Ok(())
        }
        _ => Err(format!(
            "cannot insert at {}: wrong container type",
            display_path(path)
        )),
    }
}

/// Serialize the tree in the given style.
pub fn serialize_save(root: &Value, style: &SaveStyle) -> Result<String, String> {
    let mut out = match &style.indent {
        None => serde_json::to_string(root).map_err(|e| e.to_string())?,
        Some(indent) => {
            let mut buf = Vec::new();
            let formatter = serde_json::ser::PrettyFormatter::with_indent(indent);
            let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
            root.serialize(&mut ser).map_err(|e| e.to_string())?;
            String::from_utf8(buf).map_err(|e| e.to_string())?
        }
    };
    if style.crlf {
        out = out.replace('\n', "\r\n");
    }
    if style.trailing_newline {
        out.push_str(if style.crlf { "\r\n" } else { "\n" });
    }
    if style.bom {
        out.insert(0, '\u{feff}');
    }
    Ok(out)
}

/// Serialize a loaded save according to its on-disk format.
pub fn serialize_loaded_save(
    root: &Value,
    style: &SaveStyle,
    format: &SaveFormat,
) -> Result<Vec<u8>, String> {
    match format {
        SaveFormat::Json => serialize_save(root, style).map(String::into_bytes),
        SaveFormat::KiriKiri(kstyle) => ksd::encode(root, kstyle),
        SaveFormat::RpgMakerMv => {
            let json = serde_json::to_string(root).map_err(|e| e.to_string())?;
            Ok(crate::lzstring::compress_to_base64(&json).into_bytes())
        }
        SaveFormat::RenPy(meta) => crate::renpy_save::serialize(meta, root),
        SaveFormat::RenPyPersistent(meta) => crate::renpy_save::serialize_persistent(meta, root),
        SaveFormat::OpenBor(meta) => crate::openbor_save::serialize(meta, root),
        SaveFormat::DotNet(meta) => crate::nrbf::serialize(meta, root),
        SaveFormat::Es3(meta) => crate::es3_save::serialize(meta, root),
    }
}

fn write_bytes_with_backup(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path.exists() {
        let bak = path.with_file_name(format!(
            "{}.bak",
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "save".into())
        ));
        std::fs::copy(path, &bak).map_err(|e| format!("backup failed: {e}"))?;
    }
    let tmp = path.with_file_name(format!(
        ".{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "save".into())
    ));
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("write failed: {e}"));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("write failed: {e}"));
    }
    Ok(())
}

/// Write a loaded save back in its own format, keeping a `.bak` copy.
pub fn write_loaded_save_file(
    path: &Path,
    root: &Value,
    style: &SaveStyle,
    format: &SaveFormat,
) -> Result<(), String> {
    let bytes = serialize_loaded_save(root, style, format)?;
    write_bytes_with_backup(path, &bytes)
}

/// Write a JSON save back to disk, keeping a `.bak` copy of the previous file.
pub fn write_save_file(path: &Path, root: &Value, style: &SaveStyle) -> Result<(), String> {
    let text = serialize_save(root, style)?;
    write_bytes_with_backup(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flattens_flat_save_in_order() {
        // Unity-style flat save: compact, mixed ints/floats/strings.
        let text = r#"{"SaveSe":0.0,"Namae":"abc","start1":0,"SaveBgm":0.5}"#;
        let loaded = load_save_text(text).unwrap();
        let displays: Vec<&str> = loaded.entries.iter().map(|e| e.display.as_str()).collect();
        assert_eq!(displays, ["SaveSe", "Namae", "start1", "SaveBgm"]);
        assert_eq!(loaded.entries[0].kind, SaveKind::Float);
        assert_eq!(loaded.entries[1].kind, SaveKind::Str);
        assert_eq!(loaded.entries[2].kind, SaveKind::Int);
        assert_eq!(save_entry_text(&loaded.root, &loaded.entries[0]), "0.0");
        assert_eq!(style_indent(&loaded.style), None);
    }

    fn style_indent(style: &SaveStyle) -> Option<Vec<u8>> {
        style.indent.clone()
    }

    #[test]
    fn flattens_nested_and_arrays_skips_null() {
        let text = r#"{"player":{"gold":10,"alive":true,"bag":["sword",null,"shield"]}}"#;
        let loaded = load_save_text(text).unwrap();
        let displays: Vec<&str> = loaded.entries.iter().map(|e| e.display.as_str()).collect();
        assert_eq!(
            displays,
            ["player.gold", "player.alive", "player.bag[0]", "player.bag[2]"]
        );
        assert_eq!(loaded.entries[1].kind, SaveKind::Bool);
        assert_eq!(save_entry_bool(&loaded.root, &loaded.entries[1]), Some(true));
    }

    #[test]
    fn apply_edits_roundtrip_compact_preserves_order() {
        let text = r#"{"b":1,"a":2,"name":"x","v":0.0,"flag":false}"#;
        let mut loaded = load_save_text(text).unwrap();
        let by_display = |d: &str| {
            loaded
                .entries
                .iter()
                .find(|e| e.display == d)
                .unwrap()
                .clone()
        };
        apply_save_edits(
            &mut loaded.root,
            &[
                (by_display("b").path, SaveEdit::Int(99)),
                (by_display("name").path, SaveEdit::Str("héllo".into())),
                (by_display("v").path, SaveEdit::Float(0.75)),
                (by_display("flag").path, SaveEdit::Bool(true)),
            ],
        )
        .unwrap();
        let out = serialize_save(&loaded.root, &loaded.style).unwrap();
        assert_eq!(
            out,
            r#"{"b":99,"a":2,"name":"héllo","v":0.75,"flag":true}"#
        );
    }

    #[test]
    fn apply_edits_nested_array() {
        let mut loaded = load_save_text(r#"{"bag":[{"n":1},{"n":2}]}"#).unwrap();
        let entry = loaded.entries[1].clone();
        assert_eq!(entry.display, "bag[1].n");
        apply_save_edits(&mut loaded.root, &[(entry.path, SaveEdit::Int(7))]).unwrap();
        assert_eq!(
            serialize_save(&loaded.root, &loaded.style).unwrap(),
            r#"{"bag":[{"n":1},{"n":7}]}"#
        );
    }

    #[test]
    fn pretty_style_detects_indent_and_newline() {
        let text = "{\n    \"a\": 1,\n    \"b\": 2\n}\n";
        let mut loaded = load_save_text(text).unwrap();
        assert_eq!(loaded.style.indent.as_deref(), Some(b"    ".as_slice()));
        assert!(loaded.style.trailing_newline);
        let entry = loaded.entries[0].clone();
        apply_save_edits(&mut loaded.root, &[(entry.path, SaveEdit::Int(5))]).unwrap();
        let out = serialize_save(&loaded.root, &loaded.style).unwrap();
        assert_eq!(out, "{\n    \"a\": 5,\n    \"b\": 2\n}\n");
    }

    #[test]
    fn compact_with_trailing_newline_stays_compact() {
        let text = "{\"a\":1,\"b\":0.0}\n";
        let loaded = load_save_text(text).unwrap();
        assert_eq!(loaded.style.indent, None);
        assert!(loaded.style.trailing_newline);
        assert_eq!(serialize_save(&loaded.root, &loaded.style).unwrap(), text);
    }

    #[test]
    fn preserves_bom_crlf_and_float_spelling() {
        let text = "\u{feff}{\r\n\t\"a\": 1.5,\r\n\t\"b\": 0.0\r\n}\r\n";
        let mut loaded = load_save_text(text).unwrap();
        assert_eq!(loaded.style.indent.as_deref(), Some(b"\t".as_slice()));
        assert!(loaded.style.crlf);
        assert!(loaded.style.bom);
        assert_eq!(save_entry_text(&loaded.root, &loaded.entries[0]), "1.5");
        assert_eq!(save_entry_text(&loaded.root, &loaded.entries[1]), "0.0");
        // Untouched floats keep their exact JSON spelling.
        assert_eq!(serialize_save(&loaded.root, &loaded.style).unwrap(), text);
        let entry = loaded.entries[0].clone();
        apply_save_edits(&mut loaded.root, &[(entry.path, SaveEdit::Int(7))]).unwrap();
        let out = serialize_save(&loaded.root, &loaded.style).unwrap();
        assert!(out.starts_with("\u{feff}{\r\n\t\"a\": 7,\r\n\t\"b\": 0.0\r\n}\r\n"));
    }

    #[test]
    fn parses_and_applies_unsigned_and_validates_numbers() {
        let mut loaded = load_save_text(
            r#"{"u":18446744073709551615,"i":-9223372036854775808,"f":1.5}"#,
        )
        .unwrap();
        assert_eq!(loaded.entries[0].kind, SaveKind::Int);
        let u = parse_save_edit(SaveKind::Int, "18446744073709551615").unwrap();
        let i = parse_save_edit(SaveKind::Int, "-9223372036854775808").unwrap();
        assert!(parse_save_edit(SaveKind::Int, "12x").is_err());
        assert!(parse_save_edit(SaveKind::Float, "NaN").is_err());
        apply_save_edits(&mut loaded.root, &[(loaded.entries[0].path.clone(), u)]).unwrap();
        apply_save_edits(&mut loaded.root, &[(loaded.entries[1].path.clone(), i)]).unwrap();
        assert_eq!(
            serialize_save(&loaded.root, &loaded.style).unwrap(),
            r#"{"u":18446744073709551615,"i":-9223372036854775808,"f":1.5}"#
        );
    }

    #[test]
    fn rejects_invalid_json_and_nonfinite() {
        assert!(load_save_text("{not json").is_err());
        let mut loaded = load_save_text(r#"{"v":1.0}"#).unwrap();
        let path = loaded.entries[0].path.clone();
        assert!(apply_save_edits(&mut loaded.root, &[(path, SaveEdit::Float(f64::INFINITY))]).is_err());
    }

    #[test]
    fn write_backs_up_and_rewrites() {
        let dir = std::env::temp_dir().join("mima-savefile-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("savedata1.json");
        std::fs::write(&path, r#"{"gold":1}"#).unwrap();
        let mut loaded = load_save_text(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let entry = loaded.entries[0].clone();
        apply_save_edits(&mut loaded.root, &[(entry.path, SaveEdit::Int(42))]).unwrap();
        write_save_file(&path, &loaded.root, &loaded.style).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"gold":42}"#);
        assert_eq!(
            std::fs::read_to_string(dir.join("savedata1.json.bak")).unwrap(),
            r#"{"gold":1}"#
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inserts_object_fields_in_order_and_array_items() {
        let mut root: Value =
            serde_json::from_str(r#"{"a":1,"list":[{"id":"x"},{"id":"y"}]}"#).unwrap();
        insert_save_value(
            &mut root,
            &[SaveKey::Key("b".into())],
            Value::Bool(true),
        )
        .unwrap();
        insert_save_value(
            &mut root,
            &[
                SaveKey::Key("list".into()),
                SaveKey::Index(2),
            ],
            serde_json::json!({"id": "new"}),
        )
        .unwrap();
        let text = serde_json::to_string(&root).unwrap();
        assert_eq!(text, r#"{"a":1,"list":[{"id":"x"},{"id":"y"},{"id":"new"}],"b":true}"#);

        // Duplicate field and out-of-range index are rejected.
        assert!(insert_save_value(
            &mut root,
            &[SaveKey::Key("a".into())],
            serde_json::json!(2),
        )
        .is_err());
        assert!(insert_save_value(
            &mut root,
            &[SaveKey::Key("list".into()), SaveKey::Index(9)],
            serde_json::json!({}),
        )
        .is_err());
        // Nested path lookup.
        let list = save_value_at(
            &root,
            &[SaveKey::Key("list".into())],
        )
        .unwrap();
        assert_eq!(list.as_array().unwrap().len(), 3);
    }


    #[test]
    fn rpgmaker_mv_path_loads_plain_and_compressed_and_writes_backup() {
        let dir = std::env::temp_dir().join(format!(
            "mima-rmm-savefile-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();

        // Compressed character save.
        let original_root = serde_json::json!({
            "party": {
                "_gold": 50,
                "_actors": {"@c": 2, "@a": [1]},
                "@c": 1,
                "@": "Game_Party"
            }
        });
        let original_json = serde_json::to_string(&original_root).unwrap();
        let original_b64 = crate::lzstring::compress_to_base64(&original_json);
        let path = dir.join("file1.rpgsave");
        std::fs::write(&path, &original_b64).unwrap();
        let mut loaded = load_save_path(&path).unwrap();
        assert_eq!(loaded.format, SaveFormat::RpgMakerMv);
        assert_eq!(
            loaded
                .entries
                .iter()
                .map(|e| e.display.as_str())
                .collect::<Vec<_>>(),
            ["party._gold", "party._actors[0]"]
        );
        let gold = loaded.entries[0].clone();
        apply_save_edits(&mut loaded.root, &[(gold.path, SaveEdit::Int(51))]).unwrap();
        write_loaded_save_file(&path, &loaded.root, &loaded.style, &loaded.format).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("file1.rpgsave.bak")).unwrap(),
            original_b64
        );
        let saved = std::fs::read_to_string(&path).unwrap();
        let saved_json = crate::lzstring::decompress_from_base64(&saved).unwrap();
        assert!(saved_json.contains(r#""_gold":51"#));
        assert!(saved_json.contains(r#""@c":2"#));
        let reloaded = load_save_path(&path).unwrap();
        assert_eq!(reloaded.format, SaveFormat::RpgMakerMv);
        assert_eq!(save_entry_text(&reloaded.root, &reloaded.entries[0]), "51");

        // Plain JSON global/config saves also use `.rpgsave`.
        let global_path = dir.join("global.rpgsave");
        std::fs::write(&global_path, r#"[null,{"title":"Test","playtime":"01:00"}]"#).unwrap();
        let global = load_save_path(&global_path).unwrap();
        assert_eq!(global.format, SaveFormat::RpgMakerMv);
        assert_eq!(
            global
                .entries
                .iter()
                .map(|e| e.display.as_str())
                .collect::<Vec<_>>(),
            ["[1].title", "[1].playtime"]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rpgmaker_mv_lzjson_loads_hides_metadata_and_roundtrips() {
        let root = serde_json::json!({
            "party": {
                "_gold": 100,
                "_actors": {"@c": 2, "@a": [1, 2]},
                "@c": 1,
                "@": "Game_Party"
            },
            "system": {"_saveCount": 3, "@c": 3, "@": "Game_System"}
        });
        let json = serde_json::to_string(&root).unwrap();
        let b64 = crate::lzstring::compress_to_base64(&json);
        let mut loaded = load_save_bytes(b64.as_bytes()).unwrap();
        assert_eq!(loaded.format, SaveFormat::RpgMakerMv);
        let displays: Vec<&str> = loaded.entries.iter().map(|e| e.display.as_str()).collect();
        assert_eq!(
            displays,
            vec!["party._gold", "party._actors[0]", "party._actors[1]", "system._saveCount"]
        );
        let gold = loaded
            .entries
            .iter()
            .find(|e| e.display == "party._gold")
            .unwrap()
            .clone();
        assert_eq!(save_entry_text(&loaded.root, &gold), "100");
        apply_save_edits(&mut loaded.root, &[(gold.path.clone(), SaveEdit::Int(999))]).unwrap();
        // Array wrappers are transparent for inserts too.
        insert_save_value(
            &mut loaded.root,
            &[SaveKey::Key("party".into()), SaveKey::Key("_actors".into()), SaveKey::Index(2)],
            Value::from(3),
        )
        .unwrap();
        let bytes = serialize_loaded_save(&loaded.root, &loaded.style, &loaded.format).unwrap();
        let reloaded = load_save_bytes(&bytes).unwrap();
        let displays: Vec<&str> = reloaded.entries.iter().map(|e| e.display.as_str()).collect();
        assert_eq!(
            displays,
            vec![
                "party._gold",
                "party._actors[0]",
                "party._actors[1]",
                "party._actors[2]",
                "system._saveCount"
            ]
        );
        let gold = reloaded.entries.iter().find(|e| e.display == "party._gold").unwrap();
        assert_eq!(save_entry_text(&reloaded.root, gold), "999");
        let actors = save_value_at(&reloaded.root, &[SaveKey::Key("party".into()), SaveKey::Key("_actors".into())]).unwrap();
        assert_eq!(actors, &serde_json::json!([1, 2, 3]));
        // JsonEx metadata must be preserved in the raw tree.
        let party = reloaded.root.get("party").unwrap();
        assert_eq!(party.get("@c").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(party.get("@").and_then(|v| v.as_str()), Some("Game_Party"));
        assert_eq!(party.get("_actors").unwrap().get("@c").and_then(|v| v.as_u64()), Some(2));
    }

}
