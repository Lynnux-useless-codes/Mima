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
    if crate::unreal_save::is_unreal_save(bytes) {
        return crate::unreal_save::load_save(bytes);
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
        SaveFormat::Unreal(meta) => crate::unreal_save::serialize(root, meta),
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
    write_bytes_with_backup(path, &bytes)?;
    if matches!(format, SaveFormat::Unreal(_)) {
        crate::unreal_save::write_hash_file(path, &bytes)?;
    }
    Ok(())
}

/// Write a JSON save back to disk, keeping a `.bak` copy of the previous file.
pub fn write_save_file(path: &Path, root: &Value, style: &SaveStyle) -> Result<(), String> {
    let text = serialize_save(root, style)?;
    write_bytes_with_backup(path, text.as_bytes())
}

