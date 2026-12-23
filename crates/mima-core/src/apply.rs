//! Write translations back into an RPGM MV/MZ game, and restore the
//! originals afterwards.
//!
//! Applying is explicit: the cache always keeps the original `source` text,
//! and every data file touched by an apply is copied to a per-project backup
//! folder *before* it is rewritten. Undo copies those backups back, so the
//! game returns to its exact original text.

use crate::extract::name_pop_tags;
use crate::wrap::{ApplyOptions, MessageLayout};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

/// Result of writing translations into the game.
pub struct ApplyReport {
    /// Number of string entries that were written.
    pub applied: usize,
    /// Number of data files that changed.
    pub files: usize,
}

/// Result of restoring the original game files.
pub struct UndoReport {
    /// Number of data files restored.
    pub files: usize,
}

#[derive(Default, Serialize, Deserialize)]
struct Manifest {
    version: u32,
    #[serde(default)]
    files: Vec<String>,
    /// Files that did not exist before Apply and should be deleted on Undo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    created: Vec<String>,
}

/// True if translations were applied and originals are still backed up.
pub fn is_applied(backup_dir: &Path) -> bool {
    backup_dir.join("manifest.json").is_file()
}

/// Locate the folder that holds `System.json`.
pub fn data_dir(root: &Path) -> anyhow::Result<PathBuf> {
    for rel in ["data", "www/data"] {
        let dir = root.join(rel);
        if dir.join("System.json").is_file() {
            return Ok(dir);
        }
    }
    anyhow::bail!("no data/ folder found at {}", root.display())
}

/// Apply `(key, translation)` pairs to the game's data files.
///
/// Originals are copied into `backup_dir` the first time each file is
/// modified, so [`undo_rpgm`] can restore them later.
pub fn apply_rpgm(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
) -> anyhow::Result<ApplyReport> {
    apply_rpgm_opts(root, translations, backup_dir, &ApplyOptions::default())
}

/// Apply with explicit options (e.g. disable dialogue wrapping).
pub fn apply_rpgm_opts(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
    options: &ApplyOptions,
) -> anyhow::Result<ApplyReport> {
    let data = data_dir(root)?;
    let layout = if options.wrap_dialogue {
        let chars: HashSet<char> = translations
            .iter()
            .flat_map(|(_, text)| text.chars())
            .collect();
        Some(MessageLayout::load(&data, &chars, true))
    } else {
        None
    };
    // Plugin literals are addressed by byte offset in the original file.
    // Once a plugin script is backed up it has already been rewritten, so
    // skip it until the user restores that file from Applied files.
    let already_backed_up: Vec<String> = read_manifest(backup_dir)
        .map(|m| m.files)
        .unwrap_or_default();

    // The cache stores the original source beside each translation. After
    // wrapping inserts commands, those original line counts are the only
    // reliable way to map old command indices back onto the game file.
    let sources = backup_dir
        .parent()
        .map(|cache_dir| load_sources(&cache_dir.join("strings.jsonl")))
        .unwrap_or_default();

    let mut by_file: BTreeMap<String, Vec<(&str, &str)>> = BTreeMap::new();
    for (key, text) in translations {
        let Some((file, rest)) = key.split_once('#') else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        by_file
            .entry(file.to_string())
            .or_default()
            .push((rest, text.as_str()));
    }

    let mut applied = 0usize;
    let mut touched: Vec<String> = Vec::new();

    for (file, entries) in by_file {
        // js/plugins.js is JSON inside JS: values are addressed by plugin
        // index, parameter name and an optional JSON pointer.
        if file == "js/plugins.js" {
            let path = root.join("js").join("plugins.js");
            if path.is_file() {
                match render_plugins_js(&path, &entries) {
                    Ok(Some((new_text, changed))) => {
                        // Back up the original before overwriting.
                        backup_root_file(root, &path, backup_dir)?;
                        write_text(&path, &new_text)?;
                        touched.push("root:js/plugins.js".to_string());
                        applied += changed;
                    }
                    Ok(None) => {}
                    Err(e) => eprintln!("[mima] apply: skip js/plugins.js: {e}"),
                }
            }
            continue;
        }

        // Plugin script literals: keys carry the byte offset of the quote.
        // Plugins may live in subfolders (`js/plugins/option/GameOptions.js`).
        if let Some(rel) = file.strip_prefix("js/plugins/") {
            let safe_rel = rel.ends_with(".js")
                && rel
                    .split('/')
                    .all(|part| !part.is_empty() && part != "." && part != "..");
            if safe_rel
                && !already_backed_up
                    .iter()
                    .any(|f| f == &format!("root:{file}"))
            {
                let path = root.join("js").join("plugins").join(rel);
                if path.is_file() {
                    match render_plugin_literal(&path, &entries) {
                        Ok(Some((new_text, changed))) => {
                            backup_root_file(root, &path, backup_dir)?;
                            write_text(&path, &new_text)?;
                            touched.push(format!("root:{file}"));
                            applied += changed;
                        }
                        Ok(None) => {}
                        Err(e) => eprintln!("[mima] apply: skip {file}: {e}"),
                    }
                }
            }
            continue;
        }

        // Data files live under data/; extra files (bookshelf/*.txt) are
        // addressed relative to the game root.
        let in_data = data.join(&file);
        let (path, is_extra) = if in_data.is_file() {
            (in_data, false)
        } else if root.join(&file).is_file() {
            (root.join(&file), true)
        } else {
            continue;
        };

        let mut changed = 0usize;
        if is_extra {
            changed = apply_text_file(&path, &entries)?;
            if changed == 0 {
                continue;
            }
            backup_root_file(root, &path, backup_dir)?;
            touched.push(format!("root:{}", file));
        } else {
            let raw = match std::fs::read_to_string(&path) {
                Ok(raw) => raw,
                Err(e) => {
                    eprintln!("[mima] apply: skip {file}: {e}");
                    continue;
                }
            };
            let mut json: Value = match serde_json::from_str(&raw) {
                Ok(json) => json,
                Err(e) => {
                    eprintln!("[mima] apply: skip {file}: {e}");
                    continue;
                }
            };

            // Wrapping can turn one source line into several. Plan against the
            // backed-up original (when present) so re-applying uses the same
            // command indices, then shift later keys to the current layout.
            let original = backup_dir
                .join("data")
                .join(&file)
                .is_file()
                .then(|| {
                    std::fs::read_to_string(backup_dir.join("data").join(&file))
                        .ok()
                        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                })
                .flatten();
            let mut inserts = plan_wrap_inserts(
                original.as_ref().unwrap_or(&json),
                &file,
                &entries,
                layout.as_ref(),
                &sources,
            );
            for ((event_id, page), positions) in inserts.iter_mut() {
                insert_dialogue_lines(&mut json, *event_id, *page, positions);
            }

            for (rest, text) in entries {
                let shifted = shifted_rest(rest, &inserts);
                if set_value(&mut json, &shifted, text, layout.as_ref()) {
                    changed += 1;
                }
            }
            if changed == 0 {
                continue;
            }

            backup_file(&data, &path, backup_dir)?;
            write_json(&path, &json)?;
            touched.push(file);
        }
        applied += changed;
    }

    if !touched.is_empty() {
        save_manifest(backup_dir, &touched)?;
    }

    Ok(ApplyReport {
        applied,
        files: touched.len(),
    })
}

/// Restore every data/archive file recorded in the backup manifest.
pub fn undo_rpgm(root: &Path, backup_dir: &Path) -> anyhow::Result<UndoReport> {
    let manifest = read_manifest(backup_dir)
        .ok_or_else(|| anyhow::anyhow!("no applied translations to undo"))?;
    let needs_data = manifest.files.iter().any(|f| !f.starts_with("root:"));
    let data = if needs_data {
        Some(data_dir(root)?)
    } else {
        None
    };

    for rel in &manifest.files {
        restore_manifest_file(root, data.as_deref(), backup_dir, rel)?;
    }
    let mut restored = manifest.files.len();
    for rel in &manifest.created {
        if remove_created_path(root, rel)? {
            restored += 1;
        }
    }

    std::fs::remove_dir_all(backup_dir)?;
    Ok(UndoReport { files: restored })
}

/// Remove a file that was created by Apply, along with any compiled Ren'Py
/// bytecode sitting beside it and now-empty parent folders.
fn remove_created_path(root: &Path, rel: &str) -> anyhow::Result<bool> {
    let Some(extra) = rel.strip_prefix("root:") else {
        anyhow::bail!("invalid created-file entry: {rel}");
    };
    let extra_path = Path::new(extra);
    if extra_path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        anyhow::bail!("unsafe created-file entry: {rel}");
    }
    let path = root.join(extra_path);
    let mut removed = false;
    if path.is_file() {
        std::fs::remove_file(&path)?;
        removed = true;
    }
    if path.extension().map(|e| e == "rpy").unwrap_or(false) {
        let compiled = path.with_extension("rpyc");
        if compiled.is_file() {
            std::fs::remove_file(&compiled)?;
            removed = true;
        }
    }
    let mut dir = path.parent().map(|p| p.to_path_buf());
    while let Some(d) = dir {
        if d == root || !d.starts_with(root) {
            break;
        }
        if std::fs::remove_dir(&d).is_err() {
            break;
        }
        dir = d.parent().map(|p| p.to_path_buf());
    }
    Ok(removed)
}

/// Result of restoring one backed-up file.
pub struct UndoFileReport {
    /// The restored manifest entry (`Map001.json` or `root:js/plugins/x.js`).
    pub file: String,
    /// Files still backed up after this restore.
    pub remaining: usize,
}

/// Restore one file from the backup manifest, leaving the others applied.
pub fn undo_file_rpgm(
    root: &Path,
    backup_dir: &Path,
    file: &str,
) -> anyhow::Result<UndoFileReport> {
    let mut manifest = read_manifest(backup_dir)
        .ok_or_else(|| anyhow::anyhow!("no applied translations to undo"))?;
    if manifest.created.iter().any(|f| f == file) {
        remove_created_path(root, file)?;
        manifest.created.retain(|f| f != file);
        if manifest.files.is_empty() && manifest.created.is_empty() {
            std::fs::remove_dir_all(backup_dir)?;
        } else {
            write_manifest(backup_dir, &manifest)?;
        }
        return Ok(UndoFileReport {
            file: file.to_string(),
            remaining: manifest.files.len() + manifest.created.len(),
        });
    }
    if !manifest.files.iter().any(|f| f == file) {
        anyhow::bail!("file is not backed up: {file}");
    }
    let data = if file.starts_with("root:") {
        None
    } else {
        Some(data_dir(root)?)
    };
    restore_manifest_file(root, data.as_deref(), backup_dir, file)?;
    manifest.files.retain(|f| f != file);

    if manifest.files.is_empty() && manifest.created.is_empty() {
        std::fs::remove_dir_all(backup_dir)?;
    } else {
        write_manifest(backup_dir, &manifest)?;
    }

    Ok(UndoFileReport {
        file: file.to_string(),
        remaining: manifest.files.len() + manifest.created.len(),
    })
}

/// Files that currently have an original backed up, sorted.
pub fn applied_files(backup_dir: &Path) -> Vec<String> {
    read_manifest(backup_dir)
        .map(|m| {
            let mut all = m.files;
            for f in m.created {
                if !all.contains(&f) {
                    all.push(f);
                }
            }
            all
        })
        .unwrap_or_default()
}

/// Copy one manifest entry's backup over the live file.
fn restore_manifest_file(
    root: &Path,
    data: Option<&Path>,
    backup_dir: &Path,
    rel: &str,
) -> anyhow::Result<()> {
    let rel_path = Path::new(rel);
    // Only plain relative paths written by us are allowed.
    if rel_path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        anyhow::bail!("backup manifest contains an unsafe path: {rel}");
    }
    let (src, dst) = if let Some(extra) = rel.strip_prefix("root:") {
        let extra_path = Path::new(extra);
        if extra_path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            anyhow::bail!("backup manifest contains an unsafe path: {rel}");
        }
        // Images inside engines' archives are backed up individually;
        // restoring one rebuilds/updates the archive with its original bytes.
        if crate::kirikiri::split_xp3_path(extra).is_some() {
            let src = backup_dir.join("embedded").join(extra);
            if !src.is_file() {
                anyhow::bail!("backup file is missing: {}", src.display());
            }
            let bytes = std::fs::read(&src)?;
            crate::kirikiri::replace_archive_entry_bytes(root, extra, &bytes)?;
            let _ = std::fs::remove_file(&src);
            return Ok(());
        }
        if crate::renpy::split_archive_path(extra).is_some() {
            let src = backup_dir.join("embedded").join(extra);
            if !src.is_file() {
                anyhow::bail!("backup file is missing: {}", src.display());
            }
            let bytes = std::fs::read(&src)?;
            crate::renpy::replace_archive_entry_bytes(root, extra, &bytes)?;
            let _ = std::fs::remove_file(&src);
            return Ok(());
        }
        (
            backup_dir.join("files").join(extra_path),
            root.join(extra_path),
        )
    } else {
        let data = data.ok_or_else(|| anyhow::anyhow!("no data/ folder found at {}", root.display()))?;
        (
            backup_dir.join("data").join(rel_path),
            data.join(rel_path),
        )
    };

    if !src.is_file() {
        anyhow::bail!("backup file is missing: {}", src.display());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = dst.with_file_name(format!(
        "{}.mima-restore",
        dst.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "data".into())
    ));
    std::fs::copy(&src, &tmp)?;
    std::fs::rename(&tmp, &dst)?;
    Ok(())
}

fn manifest_path(backup_dir: &Path) -> PathBuf {
    backup_dir.join("manifest.json")
}

fn read_manifest(backup_dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(manifest_path(backup_dir)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Merge newly touched files into the manifest, preserving earlier backups.
pub(crate) fn save_manifest(backup_dir: &Path, touched: &[String]) -> anyhow::Result<()> {
    let mut manifest = read_manifest(backup_dir).unwrap_or(Manifest {
        version: 1,
        files: Vec::new(),
        created: Vec::new(),
    });
    manifest.version = 1;
    for file in touched {
        if !manifest.files.contains(file) {
            manifest.files.push(file.clone());
        }
    }
    manifest.files.sort();

    write_manifest(backup_dir, &manifest)
}

/// Persist a manifest as-is.
fn write_manifest(backup_dir: &Path, manifest: &Manifest) -> anyhow::Result<()> {
    std::fs::create_dir_all(backup_dir)?;
    let mut out = Manifest {
        version: if manifest.version == 0 { 1 } else { manifest.version },
        files: manifest.files.clone(),
        created: manifest.created.clone(),
    };
    out.created.sort();
    out.created.dedup();
    let text = serde_json::to_string_pretty(&out)?;
    std::fs::write(manifest_path(backup_dir), text)?;
    Ok(())
}

/// Record files created by Apply that did not exist before; Undo deletes them.
pub(crate) fn record_created_files(
    backup_dir: &Path,
    created: &[String],
) -> anyhow::Result<()> {
    let mut manifest = read_manifest(backup_dir).unwrap_or(Manifest {
        version: 1,
        files: Vec::new(),
        created: Vec::new(),
    });
    manifest.version = 1;
    for file in created {
        if !manifest.created.contains(file) && !manifest.files.contains(file) {
            manifest.created.push(file.clone());
        }
    }
    write_manifest(backup_dir, &manifest)
}

/// Copy a data file to the backup folder unless it was saved before.
fn backup_file(data: &Path, file: &Path, backup_dir: &Path) -> anyhow::Result<()> {
    let rel = file.strip_prefix(data)?;
    let dst = backup_dir.join("data").join(rel);
    if dst.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(file, &dst)?;
    Ok(())
}

/// Back up a file outside data/ (e.g. bookshelf text) by root-relative path.
pub(crate) fn backup_root_file(root: &Path, file: &Path, backup_dir: &Path) -> anyhow::Result<()> {
    let rel = file.strip_prefix(root)?;
    let dst = backup_dir.join("files").join(rel);
    if dst.exists() {
        return Ok(());
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(file, &dst)?;
    Ok(())
}

/// Replace line `L<n>` (0-based) in a text document, preserving the rest.
fn apply_text_file(path: &Path, entries: &[(&str, &str)]) -> anyhow::Result<usize> {
    let raw = std::fs::read_to_string(path)?;
    let trailing_newline = raw.ends_with('\n');
    let mut lines: Vec<String> = raw.split('\n').map(|s| s.to_string()).collect();
    if trailing_newline {
        lines.pop();
    }

    let mut changed = 0usize;
    for (rest, text) in entries {
        let Some(idx) = rest.strip_prefix('L').and_then(|v| v.parse::<usize>().ok()) else {
            continue;
        };
        if let Some(line) = lines.get_mut(idx) {
            let trimmed = line.trim_end_matches('\r');
            let cr = trimmed.len() != line.len();
            *line = if cr { format!("{text}\r") } else { text.to_string() };
            changed += 1;
        }
    }
    if changed == 0 {
        return Ok(0);
    }

    let mut out = lines.join("\n");
    if trailing_newline {
        out.push('\n');
    }
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into())
    ));
    std::fs::write(&tmp, out)?;
    std::fs::rename(&tmp, path)?;
    Ok(changed)
}

fn write_text(path: &Path, text: &str) -> anyhow::Result<()> {
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into())
    ));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn write_json(path: &Path, json: &Value) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec(json)?;
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "data".into())
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Set one extracted key (the part after `#`) to `text`.
fn set_value(
    json: &mut Value,
    key: &str,
    text: &str,
    layout: Option<&MessageLayout>,
) -> bool {
    // Generic harvest keys are JSON pointers: "/events/3/pages/0/...".
    if let Some(pointer) = key.strip_prefix('/') {
        let segs: Vec<&str> = pointer.split('/').collect();
        return set_json_pointer(json, &segs, text);
    }

    // Map display name / game title.
    if key == "displayName" || key == "gameTitle" {
        let Some(slot) = json.get_mut(key) else {
            return false;
        };
        *slot = Value::String(text.to_string());
        return true;
    }

    // System.json terms: "terms/<group>/<index>" or
    // "terms/<group>/<key>" for object groups such as `messages`.
    if let Some(rest) = key.strip_prefix("terms/") {
        let mut parts = rest.splitn(2, '/');
        let (Some(group), Some(idx)) = (parts.next(), parts.next()) else {
            return false;
        };
        let Some(slot) = json.get_mut("terms").and_then(|t| t.get_mut(group)) else {
            return false;
        };
        if let Ok(index) = idx.parse::<usize>() {
            let Some(slot) = slot.as_array_mut().and_then(|a| a.get_mut(index)) else {
                return false;
            };
            *slot = Value::String(text.to_string());
            return true;
        }
        let Some(slot) = slot.as_object_mut().and_then(|m| m.get_mut(idx)) else {
            return false;
        };
        *slot = Value::String(text.to_string());
        return true;
    }

    // System.json type-name groups: "elements/<i>", "skillTypes/<i>", ...
    if let Some((group, idx)) = key.split_once('/') {
        if matches!(
            group,
            "elements" | "skillTypes" | "weaponTypes" | "armorTypes" | "equipTypes"
        ) {
            if let Ok(index) = idx.parse::<usize>() {
                let Some(slot) = json
                    .get_mut(group)
                    .and_then(|v| v.as_array_mut())
                    .and_then(|a| a.get_mut(index))
                else {
                    return false;
                };
                *slot = Value::String(text.to_string());
                return true;
            }
        }
    }

    // Event dialogue / choice: "e<id>/p<page>/i<start>" or ".../c<cmd>".
    // Runtime plugin tags are also stored in event notes and annotations.
    if let Some(rest) = key.strip_prefix('e') {
        let parts: Vec<&str> = rest.split('/').collect();
        let Ok(id) = parts.first().copied().unwrap_or("").parse::<u64>() else {
            return false;
        };
        let is_common = json.is_array();

        if parts.len() == 2 {
            let Some(index) = name_pop_index(parts[1]) else {
                return false;
            };
            let Some(ev) = find_event(json, id) else {
                return false;
            };
            let Some(Value::String(note)) = ev.get_mut("note") else {
                return false;
            };
            return replace_name_pop(note, index, text);
        }

        if parts.len() == 4 {
            let Some(index_text) = parts[2].strip_prefix('t') else {
                return false;
            };
            let (Ok(command), Some(index)) =
                (index_text.parse::<usize>(), name_pop_index(parts[3]))
            else {
                return false;
            };
            let Some(ev) = find_event(json, id) else {
                return false;
            };
            let Some(list) = event_list(ev, is_common, parts[1]) else {
                return false;
            };
            let Some(Value::String(annotation)) = list
                .get_mut(command)
                .and_then(|cmd| cmd.get_mut("parameters"))
                .and_then(|p| p.as_array_mut())
                .and_then(|p| p.first_mut())
            else {
                return false;
            };
            return replace_name_pop(annotation, index, text);
        }

        if parts.len() != 3 {
            return false;
        }
        let command = parts[2];
        let Some(ev) = find_event(json, id) else {
            return false;
        };
        let Some(list) = event_list(ev, is_common, parts[1]) else {
            return false;
        };
        return set_command(list, command, text, layout);
    }

    // CommonEvents choice: "<id>/c<cmd>" (no event/page prefix).
    {
        let mut parts = key.splitn(2, '/');
        let (Some(id), Some(command)) = (parts.next(), parts.next()) else {
            return false;
        };
        if command.starts_with('c') {
            if let Ok(id) = id.parse::<u64>() {
                if json.is_array() {
                    let list = json
                        .as_array_mut()
                        .and_then(|events| {
                            events.iter_mut().find(|e| {
                                e.get("id").and_then(|v| v.as_u64()) == Some(id)
                            })
                        })
                        .and_then(|ev| ev.get_mut("list"))
                        .and_then(|l| l.as_array_mut());
                    if let Some(list) = list {
                        return set_command(list, command, text, layout);
                    }
                }
            }
        }
    }

    // Named record field: "<id>/<field>" (Actors, Items, States, ...).
    let mut parts = key.splitn(2, '/');
    let (Some(id), Some(field)) = (parts.next(), parts.next()) else {
        return false;
    };
    let Ok(id) = id.parse::<u64>() else {
        return false;
    };
    if field.contains('/') || field.is_empty() {
        return false;
    }
    let Some(record) = json.as_array_mut().and_then(|records| {
        records
            .iter_mut()
            .find(|r| r.get("id").and_then(|v| v.as_u64()) == Some(id))
    }) else {
        return false;
    };
    let Some(slot) = record.get_mut(field) else {
        return false;
    };
    *slot = Value::String(text.to_string());
    true
}

fn name_pop_index(key: &str) -> Option<usize> {
    let rest = key.strip_prefix("namePop")?;
    if rest.is_empty() {
        Some(0)
    } else {
        rest.parse::<usize>().ok()
    }
}

/// Replace the floating-label token of the `index`-th `<namePop:...>` tag.
///
/// TMNamePop splits the tag value on ASCII spaces and reads only the first
/// token as the label. English labels normally contain spaces, so convert
/// them to ideographic spaces (already used by Japanese labels) to keep the
/// numeric/color arguments in their original positions.
fn replace_name_pop(text: &mut String, index: usize, replacement: &str) -> bool {
    let Some(tag) = name_pop_tags(text).into_iter().nth(index) else {
        return false;
    };
    let safe: String = replacement
        .chars()
        .map(|c| match c {
            ' ' | '\t' | '\n' | '\r' => '\u{3000}',
            _ => c,
        })
        .collect();
    let mut out = String::with_capacity(
        text.len() + safe.len().saturating_sub(tag.name_end - tag.value_start),
    );
    out.push_str(&text[..tag.value_start]);
    out.push_str(&safe);
    out.push_str(&text[tag.name_end..]);
    *text = out;
    true
}

/// Find an event by id in either a map (`events`) or CommonEvents array.
fn find_event(json: &mut Value, id: u64) -> Option<&mut Value> {
    let events = if json.is_array() {
        json.as_array_mut()?
    } else {
        json.get_mut("events")?.as_array_mut()?
    };
    events
        .iter_mut()
        .find(|e| e.get("id").and_then(|v| v.as_u64()) == Some(id))
}

/// Command list of an event: the page list for maps, the event list for
/// CommonEvents (where the `p0` part is ignored).
fn event_list<'a>(ev: &'a mut Value, is_common: bool, page: &str) -> Option<&'a mut Vec<Value>> {
    if is_common {
        return ev.get_mut("list")?.as_array_mut();
    }
    let page = page.strip_prefix('p')?.parse::<usize>().ok()?;
    ev.get_mut("pages")?
        .as_array_mut()?
        .get_mut(page)?
        .get_mut("list")?
        .as_array_mut()
}

/// Original command lists are needed before any dialog lines are inserted.
fn event_list_ref<'a>(json: &'a Value, event_id: u64, page: usize) -> Option<&'a [Value]> {
    if json.is_array() {
        json.as_array()?
            .iter()
            .find(|ev| ev.get("id").and_then(Value::as_u64) == Some(event_id))
            .and_then(|ev| ev.get("list")?.as_array())
            .map(Vec::as_slice)
    } else {
        json.get("events")?
            .as_array()?
            .iter()
            .find(|ev| ev.get("id").and_then(Value::as_u64) == Some(event_id))
            .and_then(|ev| {
                ev.get("pages")?
                    .as_array()?
                    .get(page)?
                    .get("list")?
                    .as_array()
            })
            .map(Vec::as_slice)
    }
}

fn event_list_mut<'a>(
    json: &'a mut Value,
    event_id: u64,
    page: usize,
) -> Option<&'a mut Vec<Value>> {
    if json.is_array() {
        let event = json
            .as_array_mut()?
            .iter_mut()
            .find(|ev| ev.get("id").and_then(Value::as_u64) == Some(event_id))?;
        event.get_mut("list")?.as_array_mut()
    } else {
        let event = json
            .get_mut("events")?
            .as_array_mut()?
            .iter_mut()
            .find(|ev| ev.get("id").and_then(Value::as_u64) == Some(event_id))?;
        event
            .get_mut("pages")?
            .as_array_mut()?
            .get_mut(page)?
            .get_mut("list")?
            .as_array_mut()
    }
}

/// Original source text by cache key. Used to recover command indices after
/// wrapping has inserted extra `401` commands into a game file.
fn load_sources(path: &Path) -> HashMap<String, String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    text.lines()
        .filter_map(|line| {
            let value: Value = serde_json::from_str(line).ok()?;
            Some((
                value.get("key")?.as_str()?.to_string(),
                value.get("source")?.as_str()?.to_string(),
            ))
        })
        .collect()
}

/// Extra `401` commands needed for one message in an event/page.
#[derive(Clone, Copy)]
struct DialogueInsert {
    /// Original index of the first `401` command (from the cache key).
    start: usize,
    /// Original index just past the message run.
    end: usize,
    /// Original number of lines, from the cached source when available.
    original_run: usize,
    /// Number of message lines the file should have after applying.
    desired_run: usize,
    /// Final command-index shift after this insertion (filled in by apply).
    extra: usize,
}

type InsertPlan = BTreeMap<(u64, usize), Vec<DialogueInsert>>;

/// Count the consecutive `401` commands that make up one message.
fn dialogue_run_len(list: &[Value], start: usize) -> usize {
    list.iter()
        .skip(start)
        .take_while(|cmd| cmd.get("code").and_then(Value::as_i64) == Some(401))
        .count()
}

/// Parse the dialogue key `e<id>/p<page>/i<start>`.
fn dialogue_key(rest: &str) -> Option<(u64, usize, usize)> {
    let mut parts = rest.split('/');
    let id = parts.next()?.strip_prefix('e')?.parse::<u64>().ok()?;
    let page = parts.next()?.strip_prefix('p')?.parse::<usize>().ok()?;
    let start = parts.next()?.strip_prefix('i')?.parse::<usize>().ok()?;
    parts.next().is_none().then_some((id, page, start))
}

fn plan_wrap_inserts(
    json: &Value,
    file: &str,
    entries: &[(&str, &str)],
    layout: Option<&MessageLayout>,
    sources: &HashMap<String, String>,
) -> InsertPlan {
    // Cache keys use original command indices. When a file has already been
    // wrapped, walk messages in that original order and keep a running offset
    // so later keys are not looked up at the wrong command.
    let mut candidates: Vec<_> = entries
        .iter()
        .filter_map(|(rest, text)| {
            dialogue_key(rest).map(|(event_id, page, start)| {
                (event_id, page, start, *rest, *text)
            })
        })
        .collect();
    candidates.sort_by_key(|(event_id, page, start, _, _)| (*event_id, *page, *start));

    // `json` is the original (unwrapped) page layout: cache keys use its
    // command indices. Do not add cumulative shift when locating entries
    // here — that shift only applies to the live file, after earlier
    // messages have already inserted commands. Looking up `start + shift`
    // in the unwrapped source skipped past later messages and corrupted
    // pages with more than one wrapped message.
    let mut plan = InsertPlan::new();
    for (event_id, page, start, rest, text) in candidates {
        let Some(list) = event_list_ref(json, event_id, page) else {
            continue;
        };
        if start > list.len() {
            continue;
        }
        let current_run = dialogue_run_len(list, start);
        if current_run == 0 {
            continue;
        }

        // Cached sources describe the original line count after wrapping.
        let source = sources
            .get(&format!("{file}#{rest}"))
            .filter(|source| !source.is_empty());
        let original_run = match source {
            Some(source) => source.split('\n').count().max(1),
            None => current_run,
        };
        let wrapped = match layout {
            Some(layout) => layout.wrap_dialogue(text, dialogue_has_face(list, start)),
            None => text.to_string(),
        };
        let lines = wrapped.split('\n').count();
        let desired_run = lines.max(current_run).max(original_run);
        let extra = desired_run.saturating_sub(original_run);
        if extra == 0 && current_run == original_run {
            continue;
        }
        plan.entry((event_id, page)).or_default().push(DialogueInsert {
            start,
            end: start + original_run,
            original_run,
            desired_run,
            extra,
        });
    }
    plan
}

/// Add only the message commands that are not already present. Messages are
/// processed in original order so each insertion is in place before the next
/// index is interpreted. Re-applying must not duplicate existing lines.
fn insert_dialogue_lines(
    json: &mut Value,
    event_id: u64,
    page: usize,
    positions: &mut [DialogueInsert],
) {
    let Some(list) = event_list_mut(json, event_id, page) else {
        return;
    };
    positions.sort_by_key(|item| item.start);

    let mut shift = 0usize;
    for item in positions.iter_mut() {
        let start = item.start + shift;
        let current = dialogue_run_len(list, start);
        if current == 0 || start == 0 {
            continue;
        }
        let existing_extra = current.saturating_sub(item.original_run);
        let missing = item.desired_run.saturating_sub(current);
        if missing > 0 {
            let insert_at = start + current;
            if insert_at <= list.len() {
                let mut line = list[insert_at - 1].clone();
                if let Some(slot) = line
                    .get_mut("parameters")
                    .and_then(|p| p.as_array_mut())
                    .and_then(|p| p.first_mut())
                {
                    *slot = Value::String(String::new());
                }
                for _ in 0..missing {
                    list.insert(insert_at, line.clone());
                }
            }
        }
        // `shifted_rest` sums these per-message shifts, so store only the
        // lines contributed by this message, not the running total.
        let message_shift = existing_extra + missing;
        shift += message_shift;
        item.extra = message_shift;
    }
}

/// Rewrite a command-indexed key after dialog lines were inserted. Cache
/// keys still use the original indices, but the JSON has shifted.
fn shifted_rest(rest: &str, plan: &InsertPlan) -> String {
    let parts: Vec<&str> = rest.split('/').collect();
    let (event_id, page, tail_index) = if parts.len() >= 3
        && parts[0].starts_with('e')
        && parts[1].starts_with('p')
    {
        let Some(id) = parts[0][1..].parse::<u64>().ok() else {
            return rest.to_string();
        };
        let Some(page) = parts[1][1..].parse::<usize>().ok() else {
            return rest.to_string();
        };
        (id, page, 2)
    } else if parts.len() >= 2 {
        // Common-event choice keys are `<id>/c<cmd>`.
        let Some(id) = parts[0].parse::<u64>().ok() else {
            return rest.to_string();
        };
        (id, 0, 1)
    } else {
        return rest.to_string();
    };

    let tail = parts[tail_index];
    let digits_start = match tail.as_bytes().first() {
        Some(b'i' | b'c' | b'n' | b'a') => 1,
        _ => return rest.to_string(),
    };
    let digits_len = tail[digits_start..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    if digits_len == 0 {
        return rest.to_string();
    }
    let index = tail[digits_start..digits_start + digits_len]
        .parse::<usize>()
        .unwrap_or(0);
    let shift: usize = plan
        .get(&(event_id, page))
        .map(|positions| {
            positions
                .iter()
                .filter(|item| item.end <= index)
                .map(|item| item.extra)
                .sum()
        })
        .unwrap_or(0);
    if shift == 0 {
        return rest.to_string();
    }

    let new_tail = format!(
        "{}{}{}",
        &tail[..digits_start],
        index + shift,
        &tail[digits_start + digits_len..]
    );
    let mut out = parts;
    out[tail_index] = &new_tail;
    out.join("/")
}

fn set_command(
    list: &mut [Value],
    command: &str,
    text: &str,
    layout: Option<&MessageLayout>,
) -> bool {
    // Speaker name: "n<cmd>" -> parameters[4] of a Show Text command.
    if let Some(ci) = command.strip_prefix('n') {
        let Ok(ci) = ci.parse::<usize>() else {
            return false;
        };
        let Some(cmd) = list.get_mut(ci) else {
            return false;
        };
        return set_param(cmd, 4, text);
    }

    // Plugin-command argument: "a<cmd>~<arg>[~<pointer>...]".
    if let Some(rest) = command.strip_prefix('a') {
        let segs: Vec<&str> = rest.split('~').collect();
        let (Some(ci), Some(arg)) = (segs.first(), segs.get(1)) else {
            return false;
        };
        let Ok(ci) = ci.parse::<usize>() else {
            return false;
        };
        let Some(cmd) = list.get_mut(ci) else {
            return false;
        };
        let Some(params) = cmd.get_mut("parameters").and_then(|p| p.as_array_mut())
        else {
            return false;
        };
        let Some(args) = params.get_mut(3).and_then(|v| v.as_object_mut()) else {
            return false;
        };
        let arg = arg.replace("~0", "~").replace("~1", "/");
        let Some(slot) = args.get_mut(&arg) else {
            return false;
        };
        if segs.len() == 2 {
            *slot = Value::String(text.to_string());
            return true;
        }
        let Some(raw) = slot.as_str() else {
            return false;
        };
        let Ok(mut nested) = serde_json::from_str::<Value>(raw) else {
            return false;
        };
        if !set_json_pointer(&mut nested, &segs[2..], text) {
            return false;
        }
        if arg == "choices" {
            encode_choice_structs(&mut nested);
        }
        let Ok(serialized) = serde_json::to_string(&nested) else {
            return false;
        };
        *slot = Value::String(serialized);
        return true;
    }

    if let Some(start) = command.strip_prefix('i') {
        let Ok(start) = start.parse::<usize>() else {
            return false;
        };
        return set_dialogue(list, start, text, layout);
    }
    if let Some(ci) = command.strip_prefix('c') {
        let Ok(ci) = ci.parse::<usize>() else {
            return false;
        };
        if ci >= list.len() {
            return false;
        }
        let mut changed = false;
        // The text the game shows at runtime is the choices array of the
        // nearest preceding 102 command. Update that, and the 402 branch's
        // editor copy when present.
        if let Some(index) = list[ci]
            .get("parameters")
            .and_then(|p| p.as_array())
            .and_then(|p| p.first())
            .and_then(Value::as_u64)
        {
            let indent = list[ci].get("indent").and_then(Value::as_i64);
            let pos = {
                let find_show = |match_indent: bool| {
                    list[..ci]
                        .iter()
                        .enumerate()
                        .rev()
                        .find(|(_, c)| {
                            c.get("code").and_then(Value::as_i64) == Some(102)
                                && (!match_indent
                                    || match (
                                        c.get("indent").and_then(Value::as_i64),
                                        indent,
                                    ) {
                                        (Some(a), Some(b)) => a == b,
                                        _ => true,
                                    })
                        })
                        .map(|(index, _)| index)
                };
                find_show(true).or_else(|| find_show(false))
            };
            if let Some(pos) = pos {
                changed |= set_choice(&mut list[pos], index as usize, text);
            }
        }
        changed |= set_param(&mut list[ci], 1, text);
        return changed;
    }
    false
}

/// Set one entry of a Show Choices (102) command's choices array.
fn set_choice(cmd: &mut Value, index: usize, text: &str) -> bool {
    let Some(choices) = cmd
        .get_mut("parameters")
        .and_then(|p| p.as_array_mut())
        .and_then(|p| p.first_mut())
        .and_then(Value::as_array_mut)
    else {
        return false;
    };
    let Some(slot) = choices.get_mut(index) else {
        return false;
    };
    *slot = Value::String(text.to_string());
    true
}

/// Replace a run of consecutive `401` (dialogue) commands starting at `start`.
/// Whether the message that starts at `start` draws a face image, which
/// narrows the text area. The face name lives in the nearest preceding 101.
fn dialogue_has_face(list: &[Value], start: usize) -> bool {
    list.get(..start)
        .unwrap_or_default()
        .iter()
        .rev()
        .find(|cmd| cmd.get("code").and_then(Value::as_i64) == Some(101))
        .and_then(|cmd| cmd.get("parameters").and_then(Value::as_array))
        .and_then(|params| params.first())
        .and_then(Value::as_str)
        .map(|name| !name.trim().is_empty())
        .unwrap_or(false)
}

fn set_dialogue(
    list: &mut [Value],
    start: usize,
    text: &str,
    layout: Option<&MessageLayout>,
) -> bool {
    let mut run: Vec<usize> = Vec::new();
    for (i, cmd) in list.iter().enumerate().skip(start) {
        if cmd.get("code").and_then(|v| v.as_i64()) == Some(401) {
            run.push(i);
        } else {
            break;
        }
    }
    if run.is_empty() {
        return false;
    }

    let wrapped;
    let text = if let Some(layout) = layout {
        wrapped = layout.wrap_dialogue(text, dialogue_has_face(list, start));
        wrapped.as_str()
    } else {
        text
    };

    let lines: Vec<&str> = text.split('\n').collect();
    let n = run.len();
    if lines.len() <= n {
        for (k, &ci) in run.iter().enumerate() {
            let line = lines.get(k).copied().unwrap_or("");
            if !set_param(&mut list[ci], 0, line) {
                return false;
            }
        }
    } else {
        // Normally `plan_wrap_inserts` has already added enough commands.
        // This fallback keeps direct calls (and unusual data) safe by joining
        // the overflow into the last line instead of dropping text.
        for k in 0..n.saturating_sub(1) {
            if !set_param(&mut list[run[k]], 0, lines[k]) {
                return false;
            }
        }
        let rest = lines[n - 1..].join("\n");
        if !set_param(&mut list[run[n - 1]], 0, &rest) {
            return false;
        }
    }
    true
}

fn set_param(cmd: &mut Value, index: usize, text: &str) -> bool {
    let Some(params) = cmd.get_mut("parameters").and_then(|p| p.as_array_mut()) else {
        return false;
    };
    if index >= params.len() {
        return false;
    }
    params[index] = Value::String(text.to_string());
    true
}

/// Set a string at a `~`-separated, JSON-pointer-escaped path.
/// Follow a pointer segment, decoding nested JSON stored inside a string and
/// storing it back as a string afterwards. Plugins such as `choices` parse
/// each array item themselves, so the encoded shape must be preserved.
fn set_json_pointer(value: &mut Value, segs: &[&str], text: &str) -> bool {
    let Some((seg, rest)) = segs.split_first() else {
        return false;
    };
    let seg = seg.replace("~0", "~").replace("~1", "/");

    match value {
        Value::Object(map) => {
            let Some(slot) = map.get_mut(&seg) else {
                return false;
            };
            if rest.is_empty() {
                *slot = Value::String(text.to_string());
                true
            } else {
                set_json_pointer(slot, rest, text)
            }
        }
        Value::Array(items) => {
            let Ok(index) = seg.parse::<usize>() else {
                return false;
            };
            let Some(slot) = items.get_mut(index) else {
                return false;
            };
            if rest.is_empty() {
                *slot = Value::String(text.to_string());
                true
            } else {
                set_json_pointer(slot, rest, text)
            }
        }
        Value::String(raw) => {
            let Ok(mut nested) = serde_json::from_str::<Value>(raw) else {
                return false;
            };
            if !set_json_pointer(&mut nested, segs, text) {
                return false;
            }
            let Ok(serialized) = serde_json::to_string(&nested) else {
                return false;
            };
            *value = Value::String(serialized);
            true
        }
        _ => false,
    }
}

/// `struct<choices>[]` plugin arguments store each item as a JSON string.
/// Re-encode object items so an already-rewritten choice array keeps working
/// with plugins that call `JSON.parse` on every item.
fn encode_choice_structs(value: &mut Value) {
    if let Value::Array(items) = value {
        for item in items.iter_mut() {
            if item.is_object() {
                if let Ok(serialized) = serde_json::to_string(&*item) {
                    *item = Value::String(serialized);
                }
            }
        }
    }
}

/// Build the new `js/plugins.js` text with plugin-parameter translations.
fn render_plugins_js(
    path: &Path,
    entries: &[(&str, &str)],
) -> anyhow::Result<Option<(String, usize)>> {
    let text = std::fs::read_to_string(path)?;
    let Some(start) = text.find('[') else {
        anyhow::bail!("no plugin array");
    };
    let Some(end) = text.rfind(']') else {
        anyhow::bail!("no plugin array");
    };
    if end <= start {
        anyhow::bail!("malformed plugin array");
    }
    let mut array: Value = serde_json::from_str(&text[start..=end])?;

    let mut changed = 0usize;
    for (rest, translated) in entries {
        if set_plugin_param(&mut array, rest, translated) {
            changed += 1;
        }
    }
    if changed == 0 {
        return Ok(None);
    }

    let plugins = array.as_array().cloned().unwrap_or_default();
    let body: Vec<String> = plugins
        .iter()
        .map(|p| serde_json::to_string(p).unwrap_or_default())
        .collect();
    let mut out = String::with_capacity(text.len() + 1024);
    out.push_str(&text[..start]);
    out.push_str("[\n");
    out.push_str(&body.join(",\n"));
    out.push_str("\n]");
    out.push_str(&text[end + 1..]);

    Ok(Some((out, changed)))
}

/// Replace translated string literals inside one plugin script.
///
/// Each entry key is a byte offset of the opening quote. Literals are
/// parsed again before editing so a changed file is never corrupted; edits
/// are applied back-to-front so offsets stay valid.
fn render_plugin_literal(
    path: &Path,
    entries: &[(&str, &str)],
) -> anyhow::Result<Option<(String, usize)>> {
    let text = std::fs::read_to_string(path)?;
    let bytes = text.as_bytes();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();

    for (rest, translated) in entries {
        let Ok(offset) = rest.parse::<usize>() else {
            continue;
        };
        if offset >= bytes.len()
            || !matches!(bytes[offset], b'"' | b'\'' | b'`')
        {
            continue;
        }
        let Some((_, end)) = crate::jsstr::parse(bytes, offset) else {
            continue;
        };
        let quote = bytes[offset] as char;
        let replacement = format!("{quote}{}{quote}", crate::jsstr::escape(translated, quote));
        edits.push((offset, end, replacement));
    }

    if edits.is_empty() {
        return Ok(None);
    }
    let changed = edits.len();
    edits.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = text;
    for (start, end, replacement) in edits {
        out.replace_range(start..end, &replacement);
    }
    Ok(Some((out, changed)))
}

/// Set one `p<index>/<param>[/<pointer>]` key inside the plugin array.
fn set_plugin_param(array: &mut Value, rest: &str, text: &str) -> bool {
    let Some(rest) = rest.strip_prefix('p') else {
        return false;
    };
    let (pi, tail) = match rest.split_once('/') {
        Some(parts) => parts,
        None => return false,
    };
    let Ok(pi) = pi.parse::<usize>() else {
        return false;
    };
    let Some(plugin) = array
        .as_array_mut()
        .and_then(|plugins| plugins.get_mut(pi))
    else {
        return false;
    };
    let Some(params) = plugin
        .get_mut("parameters")
        .and_then(|p| p.as_object_mut())
    else {
        return false;
    };
    let (param, pointer) = match tail.split_once('/') {
        Some((p, ptr)) => (p, Some(ptr)),
        None => (tail, None),
    };
    // Never rewrite resource filenames (imageName, fileName, ...). A stale
    // cache from an older build may still contain these keys; drop them here
    // so applying cannot point plugins at missing pictures or audio.
    if crate::extract::is_resource_param_field(param)
        || pointer
            .map(|ptr| {
                ptr.split('/')
                    .filter(|s| !s.is_empty())
                    .any(crate::extract::is_resource_param_field)
            })
            .unwrap_or(false)
    {
        return false;
    }
    let Some(slot) = params.get_mut(param) else {
        return false;
    };
    match pointer {
        None => {
            *slot = Value::String(text.to_string());
            true
        }
        Some(ptr) => {
            let Some(raw) = slot.as_str() else {
                return false;
            };
            let Ok(mut nested) = serde_json::from_str::<Value>(raw) else {
                return false;
            };
            let segs: Vec<&str> = ptr.split('/').filter(|s| !s.is_empty()).collect();
            if !set_json_pointer(&mut nested, &segs, text) {
                return false;
            }
            let Ok(serialized) = serde_json::to_string(&nested) else {
                return false;
            };
            *slot = Value::String(serialized);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "mima-apply-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn write(path: &Path, value: &Value) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
    }

    #[test]
    fn apply_names_args_and_plugin_params() {
        let root = temp_dir("extras");
        let data = root.join("data");
        let backup = temp_dir("extras-backup");

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        let map = serde_json::json!({
            "events": [{
                "id": 1,
                "pages": [{"list": [
                    {"code": 101, "parameters": ["", 0, 0, 2, "女神"]},
                    {"code": 357, "parameters": [
                        "Plugin", "makeShop", "ショップ作成",
                        {"title": "VIPトランクルーム", "data": "{\"name\":\"薬草\"}"}
                    ]},
                    {"code": 0, "parameters": []}
                ]}]
            }]
        });
        write(&data.join("Map001.json"), &map);

        let plugins_js = "// Generated by RPG Maker.\nvar $plugins =\n[\n{\"name\":\"Shop\",\"status\":true,\"description\":\"\",\"parameters\":{\"Terms\":\"{\\\"Buy\\\":\\\"購入\\\"}\"}}\n];\n";
        std::fs::create_dir_all(root.join("js")).unwrap();
        std::fs::write(root.join("js").join("plugins.js"), plugins_js).unwrap();

        let pairs = vec![
            ("Map001.json#e1/p0/n0".to_string(), "Goddess".to_string()),
            (
                "Map001.json#e1/p0/a1~title".to_string(),
                "VIP Storage".to_string(),
            ),
            (
                "Map001.json#e1/p0/a1~data~name".to_string(),
                "Herb".to_string(),
            ),
            (
                "js/plugins.js#p0/Terms/Buy".to_string(),
                "Purchase".to_string(),
            ),
        ];

        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());

        let map_now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let list = map_now["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list[0]["parameters"][4], "Goddess");
        assert_eq!(list[1]["parameters"][3]["title"], "VIP Storage");
        let data_arg: Value = serde_json::from_str(
            list[1]["parameters"][3]["data"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(data_arg["name"], "Herb");

        let js = std::fs::read_to_string(root.join("js").join("plugins.js")).unwrap();
        let start = js.find('[').unwrap();
        let end = js.rfind(']').unwrap();
        let plugins: Value = serde_json::from_str(&js[start..=end]).unwrap();
        let terms: Value = serde_json::from_str(
            plugins[0]["parameters"]["Terms"].as_str().unwrap(),
        )
        .unwrap();
        assert_eq!(terms["Buy"], "Purchase");

        let undo = undo_rpgm(&root, &backup).unwrap();
        assert_eq!(undo.files, 2);
        let js_after = std::fs::read_to_string(root.join("js").join("plugins.js")).unwrap();
        assert_eq!(js_after, plugins_js);
    }

    #[test]
    fn apply_never_rewrites_resource_fields() {
        let root = temp_dir("resource-fields");
        let data = root.join("data");
        let backup = temp_dir("resource-fields-backup");
        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        std::fs::create_dir_all(root.join("js")).unwrap();
        let plugins_js = r#"var $plugins = [
{"name":"Standing","status":true,"description":"","parameters":{"sPictures":"[{\"imageName\":\"魔王姉　立ち絵6\"}]"}}
];
"#;
        std::fs::write(root.join("js").join("plugins.js"), plugins_js).unwrap();

        let pairs = vec![(
            "js/plugins.js#p0/sPictures/0/imageName".to_string(),
            "Demon King Sister Standing Sprite 6".to_string(),
        )];
        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, 0);
        let js = std::fs::read_to_string(root.join("js").join("plugins.js")).unwrap();
        assert_eq!(js, plugins_js);
    }

    #[test]
    fn apply_generic_json_pointer_keys() {
        let root = temp_dir("pointer");
        let data = root.join("data");
        let backup = temp_dir("pointer-backup");

        let map = serde_json::json!({
            "events": [null, {
                "id": 1,
                "name": "宿屋",
                "pages": [{"list": [
                    {"code": 102, "parameters": [["はい", "いいえ"], 0, 0, 2, 0]},
                    {"code": 320, "parameters": ["アリス"]},
                    {"code": 0, "parameters": []}
                ]}]
            }]
        });
        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "Game"}));
        write(&data.join("Map001.json"), &map);

        let pairs = vec![
            (
                "Map001.json#/events/1/name".to_string(),
                "Inn".to_string(),
            ),
            (
                "Map001.json#/events/1/pages/0/list/0/parameters/0/1".to_string(),
                "No".to_string(),
            ),
            (
                "Map001.json#/events/1/pages/0/list/1/parameters/0".to_string(),
                "Alice".to_string(),
            ),
        ];

        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        assert_eq!(now["events"][1]["name"], "Inn");
        assert_eq!(now["events"][1]["pages"][0]["list"][0]["parameters"][0][1], "No");
        assert_eq!(now["events"][1]["pages"][0]["list"][1]["parameters"][0], "Alice");
    }

    #[test]
    fn apply_object_terms_messages() {
        let root = temp_dir("terms-object");
        let data = root.join("data");
        let backup = temp_dir("terms-object-backup");

        write(
            &data.join("System.json"),
            &serde_json::json!({
                "elements": ["物理", "炎"],
                "terms": {
                    "basic": ["攻撃"],
                    "messages": {"victory": "勝利", "defeat": "敗北"}
                }
            }),
        );

        let pairs = vec![
            (
                "System.json#terms/messages/victory".to_string(),
                "Victory".to_string(),
            ),
            (
                "System.json#terms/basic/0".to_string(),
                "Attack".to_string(),
            ),
            (
                "System.json#elements/1".to_string(),
                "Fire".to_string(),
            ),
        ];
        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("System.json")).unwrap())
                .unwrap();
        assert_eq!(now["terms"]["messages"]["victory"], "Victory");
        assert_eq!(now["terms"]["messages"]["defeat"], "敗北");
        assert_eq!(now["terms"]["basic"][0], "Attack");
        assert_eq!(now["elements"][1], "Fire");
    }

    #[test]
    fn choice_translation_updates_102_array() {
        let mut list = vec![
            serde_json::json!({"code": 102, "parameters": [["はい", "いいえ"], 0, 0, 2, 0]}),
            serde_json::json!({"code": 402, "parameters": [0, "はい"]}),
            serde_json::json!({"code": 402, "parameters": [1, "いいえ"]}),
        ];
        assert!(set_command(&mut list, "c1", "Yes", None));
        assert!(set_command(&mut list, "c2", "No", None));
        assert_eq!(list[0]["parameters"][0][0], "Yes");
        assert_eq!(list[0]["parameters"][0][1], "No");
        assert_eq!(list[1]["parameters"][1], "Yes");
        assert_eq!(list[2]["parameters"][1], "No");
    }

    #[test]
    fn plugin_literals_apply_and_undo_per_file() {
        let root = temp_dir("plugin-apply");
        let data = root.join("data");
        let backup = temp_dir("plugin-apply-backup");

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        let plugin_rel = root.join("js").join("plugins").join("UI.js");
        let original = "var a = \"はい\";\nvar b = 'いいえ';\n";
        std::fs::create_dir_all(plugin_rel.parent().unwrap()).unwrap();
        std::fs::write(&plugin_rel, original).unwrap();

        let offset = original.find('"').unwrap();
        let pairs = vec![(
            format!("js/plugins/UI.js#{offset}"),
            "Yes".to_string(),
        )];
        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, 1);
        assert_eq!(
            std::fs::read_to_string(&plugin_rel).unwrap(),
            "var a = \"Yes\";\nvar b = 'いいえ';\n"
        );
        assert_eq!(
            applied_files(&backup),
            vec!["root:js/plugins/UI.js".to_string()]
        );

        // Re-applying must not shift offsets or corrupt the script.
        let again = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(again.applied, 0);
        assert_eq!(
            std::fs::read_to_string(&plugin_rel).unwrap(),
            "var a = \"Yes\";\nvar b = 'いいえ';\n"
        );

        let undo = undo_file_rpgm(&root, &backup, "root:js/plugins/UI.js").unwrap();
        assert_eq!(undo.remaining, 0);
        assert_eq!(std::fs::read_to_string(&plugin_rel).unwrap(), original);
        assert!(!is_applied(&backup));
    }

    #[test]
    fn nested_plugin_literals_apply_and_undo() {
        let root = temp_dir("plugin-nested-apply");
        let data = root.join("data");
        let backup = temp_dir("plugin-nested-backup");
        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        let plugin_path = root
            .join("js")
            .join("plugins")
            .join("option")
            .join("GameOptions.js");
        std::fs::create_dir_all(plugin_path.parent().unwrap()).unwrap();
        let original = "this.addCommand('タイトルへ', 'goto_title');\nthis.addCommand('やめる', 'close_options');\nconst msg = `習得した${this._tab.name}スキルはありません`;\n";
        std::fs::write(&plugin_path, original).unwrap();
        let title_offset = original.find("'タイトルへ'").unwrap();
        let quit_offset = original.find("'やめる'").unwrap();
        let template_offset = original.find('`').unwrap();
        let pairs = vec![
            (
                format!("js/plugins/option/GameOptions.js#{title_offset}"),
                "To Title".to_string(),
            ),
            (
                format!("js/plugins/option/GameOptions.js#{quit_offset}"),
                "Quit".to_string(),
            ),
            (
                format!("js/plugins/option/GameOptions.js#{template_offset}"),
                "No learned ${this._tab.name} skills".to_string(),
            ),
        ];
        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, 3);
        let applied = std::fs::read_to_string(&plugin_path).unwrap();
        assert!(applied.contains("'To Title'"));
        assert!(applied.contains("'Quit'"));
        assert!(applied.contains("`No learned ${this._tab.name} skills`"));
        assert_eq!(
            applied_files(&backup),
            vec!["root:js/plugins/option/GameOptions.js".to_string()]
        );
        let undo = undo_file_rpgm(&root, &backup, "root:js/plugins/option/GameOptions.js").unwrap();
        assert_eq!(undo.remaining, 0);
        assert_eq!(std::fs::read_to_string(&plugin_path).unwrap(), original);
    }

    #[test]
    fn apply_then_undo_restores_originals() {
        let root = temp_dir("rpgm");
        let data = root.join("data");
        let backup = temp_dir("backup");

        let system = serde_json::json!({
            "gameTitle": "Original",
            "terms": {"basic": ["Attack", "Guard"]}
        });
        let map = serde_json::json!({
            "displayName": "Town",
            "events": [{
                "id": 1,
                "pages": [{"list": [
                    {"code": 401, "parameters": ["Hello"]},
                    {"code": 401, "parameters": ["there"]},
                    {"code": 402, "parameters": ["Yes", "No"]},
                    {"code": 0, "parameters": []}
                ]}]
            }]
        });
        let actors = serde_json::json!([{"id": 1, "name": "Hero"}]);
        let common = serde_json::json!([{
            "id": 1,
            "list": [
                {"code": 401, "parameters": ["Hi"]},
                {"code": 402, "parameters": ["Ok", "Cancel"]}
            ]
        }]);

        write(&data.join("System.json"), &system);
        write(&data.join("Map001.json"), &map);
        write(&data.join("Actors.json"), &actors);
        write(&data.join("CommonEvents.json"), &common);
        let original_map = std::fs::read_to_string(data.join("Map001.json")).unwrap();

        let pairs = vec![
            ("System.json#gameTitle".into(), "Translated".into()),
            ("System.json#terms/basic/0".into(), "Strike".into()),
            ("Map001.json#displayName".into(), "Ville".into()),
            ("Map001.json#e1/p0/i0".into(), "Bonjour\nmonde".into()),
            ("Map001.json#e1/p0/c2".into(), "Oui".into()),
            ("Actors.json#1/name".into(), "Héros".into()),
            ("CommonEvents.json#e1/p0/i0".into(), "Salut".into()),
            ("CommonEvents.json#1/c1".into(), "Annuler".into()),
        ];

        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());
        assert_eq!(report.files, 4);
        assert!(is_applied(&backup));

        let system_now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("System.json")).unwrap())
                .unwrap();
        assert_eq!(system_now["gameTitle"], "Translated");
        assert_eq!(system_now["terms"]["basic"][0], "Strike");

        let map_now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        assert_eq!(map_now["displayName"], "Ville");
        let list = map_now["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list[0]["parameters"][0], "Bonjour");
        assert_eq!(list[1]["parameters"][0], "monde");
        assert_eq!(list[2]["parameters"][1], "Oui");

        let actors_now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Actors.json")).unwrap())
                .unwrap();
        assert_eq!(actors_now[0]["name"], "Héros");

        let common_now: Value = serde_json::from_str(
            &std::fs::read_to_string(data.join("CommonEvents.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(common_now[0]["list"][0]["parameters"][0], "Salut");
        assert_eq!(common_now[0]["list"][1]["parameters"][1], "Annuler");

        let undo = undo_rpgm(&root, &backup).unwrap();
        assert_eq!(undo.files, 4);
        assert!(!is_applied(&backup));
        assert_eq!(
            std::fs::read_to_string(data.join("Map001.json")).unwrap(),
            original_map
        );
        let system_back: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("System.json")).unwrap())
                .unwrap();
        assert_eq!(system_back["gameTitle"], "Original");
        assert_eq!(system_back["terms"]["basic"][0], "Attack");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn wrapping_multiple_messages_does_not_shift_source_lookups() {
        let root = temp_dir("wrap-multi");
        let data = root.join("data");
        let backup = temp_dir("wrap-multi-backup");
        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        let map = serde_json::json!({
            "events": [{
                "id": 1,
                "pages": [{"list": [
                    {"code": 101, "parameters": ["", 0, 0, 2, "まお"]},
                    {"code": 401, "parameters": ["一行目"]},
                    {"code": 101, "parameters": ["", 0, 0, 2, "ファナ"]},
                    {"code": 401, "parameters": ["二行目"]},
                    {"code": 101, "parameters": ["", 0, 0, 2, "まお"]},
                    {"code": 401, "parameters": ["三行目"]},
                    {"code": 0, "parameters": []}
                ]}]
            }]
        });
        write(&data.join("Map001.json"), &map);
        let long = "This is a deliberately long English line that has to wrap across several message commands inside the game window.";
        let pairs = vec![
            ("Map001.json#e1/p0/n0".to_string(), "Mao".to_string()),
            ("Map001.json#e1/p0/i1".to_string(), long.to_string()),
            ("Map001.json#e1/p0/n2".to_string(), "Fana".to_string()),
            ("Map001.json#e1/p0/i3".to_string(), long.replace("deliberately", "very").to_string()),
            ("Map001.json#e1/p0/n4".to_string(), "Mao".to_string()),
            ("Map001.json#e1/p0/i5".to_string(), long.replace("long", "short").to_string()),
        ];
        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());
        let now: Value = serde_json::from_str(
            &std::fs::read_to_string(data.join("Map001.json")).unwrap(),
        )
        .unwrap();
        let list = now["events"][0]["pages"][0]["list"].as_array().unwrap();
        let names: Vec<&str> = list
            .iter()
            .filter(|c| c["code"].as_i64() == Some(101))
            .map(|c| c["parameters"][4].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["Mao", "Fana", "Mao"]);
        // Three 101 message groups, each with wrapped text and no gaps/holes.
        let mut got = Vec::new();
        let mut current = Vec::new();
        for cmd in list {
            match cmd["code"].as_i64() {
                Some(101) => {
                    if !current.is_empty() {
                        got.push(current.join(" "));
                        current.clear();
                    }
                }
                Some(401) => current.push(cmd["parameters"][0].as_str().unwrap().to_string()),
                _ => {}
            }
        }
        if !current.is_empty() {
            got.push(current.join(" "));
        }
        assert_eq!(got.len(), 3, "{got:?}");
        assert!(got[0].contains("deliberately long"));
        assert!(got[1].contains("very long"));
        assert!(got[2].contains("short"));
        // Every 401 belongs to its own speaker group, not another group's leftover.
        assert_eq!(list.iter().filter(|c| c["code"].as_i64() == Some(101)).count(), 3);
    }

    #[test]
    fn set_dialogue_fills_available_commands() {
        let mut list = vec![
            serde_json::json!({"code": 401, "parameters": ["one"]}),
            serde_json::json!({"code": 401, "parameters": ["two"]}),
            serde_json::json!({"code": 0, "parameters": []}),
        ];
        assert!(set_dialogue(&mut list, 0, "a\nb\nc", None));
        assert_eq!(list[0]["parameters"][0], "a");
        assert_eq!(list[1]["parameters"][0], "b\nc");

        assert!(set_dialogue(&mut list, 0, "only", None));
        assert_eq!(list[0]["parameters"][0], "only");
        assert_eq!(list[1]["parameters"][0], "");
    }

    #[test]
    fn wrapping_inserts_message_commands_and_shifts_later_keys() {
        let root = temp_dir("wrap-insert");
        let data = root.join("data");
        let backup = temp_dir("wrap-insert-backup");

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        let map = serde_json::json!({
            "events": [{
                "id": 1,
                "pages": [{"list": [
                    {"code": 101, "parameters": ["", 0, 0, 2, ""]},
                    {"code": 401, "parameters": ["短い"]},
                    {"code": 357, "parameters": [
                        "Shop", "open", "", {"label": "Label"}
                    ]},
                    {"code": 0, "parameters": []}
                ]}]
            }]
        });
        write(&data.join("Map001.json"), &map);

        let long = "This single Japanese source line becomes a much longer English sentence that must be split across several message commands before it can be shown inside the small RPG Maker message window without overflowing the edge.";
        let pairs = vec![
            ("Map001.json#e1/p0/i1".to_string(), long.to_string()),
            (
                "Map001.json#e1/p0/a2~label".to_string(),
                "Treasure".to_string(),
            ),
        ];

        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let list = now["events"][0]["pages"][0]["list"].as_array().unwrap();
        let lines: Vec<&str> = list
            .iter()
            .filter(|cmd| cmd["code"].as_i64() == Some(401))
            .filter_map(|cmd| cmd["parameters"][0].as_str())
            .collect();
        assert!(lines.len() > 1, "expected wrapped lines, got {lines:?}");
        assert!(
            lines.iter().all(|line| !line.contains('\n')),
            "embedded newlines must not be written into a 401 command: {lines:?}"
        );
        let rebuilt = lines
            .iter()
            .flat_map(|line| line.split_whitespace())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(rebuilt, long);

        // The plugin command was originally after the dialogue; its key had
        // to follow the inserted commands to the new index.
        let plugin = list
            .iter()
            .find(|cmd| cmd["code"].as_i64() == Some(357))
            .unwrap();
        assert_eq!(plugin["parameters"][3]["label"], "Treasure");

        // Re-applying the same cache must be idempotent: no duplicate lines,
        // and later command keys still land on the shifted command.
        let again = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(again.applied, pairs.len());
        let again_json: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let again_list = again_json["events"][0]["pages"][0]["list"]
            .as_array()
            .unwrap();
        assert_eq!(again_list.len(), list.len());
        let again_plugin = again_list
            .iter()
            .find(|cmd| cmd["code"].as_i64() == Some(357))
            .unwrap();
        assert_eq!(again_plugin["parameters"][3]["label"], "Treasure");

        // Undo restores the original file, removing every inserted command.
        let undone = undo_file_rpgm(&root, &backup, "Map001.json").unwrap();
        assert_eq!(undone.remaining, 0);
        let restored: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let restored_list = restored["events"][0]["pages"][0]["list"]
            .as_array()
            .unwrap();
        assert_eq!(restored_list.len(), 4);
        assert_eq!(restored_list[1]["parameters"][0], "短い");
        assert_eq!(restored_list[2]["parameters"][3]["label"], "Label");
        assert!(applied_files(&backup).is_empty());

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn already_wrapped_file_without_backup_still_shifts_choice_keys() {
        let root = temp_dir("wrapped-no-backup");
        let data = root.join("data");
        let cache = temp_dir("wrapped-no-backup-cache");
        let backup = cache.join("backup");

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));

        // The game file has already been wrapped: six 401 commands where the
        // original source had three. There is no backup to recover from.
        let mut list = vec![serde_json::json!({"code": 101, "parameters": ["", 0, 0, 2, ""]})];
        for i in 0..6 {
            list.push(serde_json::json!({"code": 401, "parameters": [format!("wrapped {i}")]}));
        }
        for _ in 0..16 {
            list.push(serde_json::json!({"code": 0, "parameters": []}));
        }
        list.push(serde_json::json!({
            "code": 102,
            "parameters": [["スキップ！", "普通にゲームをする"], 0, 0, 2, 0]
        }));
        list.push(serde_json::json!({"code": 402, "parameters": [0, "スキップ！"]}));
        list.push(serde_json::json!({"code": 0, "parameters": []}));
        assert_eq!(list.len(), 26);
        write(
            &data.join("Map005.json"),
            &serde_json::json!({"events": [{"id": 1, "pages": [{"list": list}]}]}),
        );

        let dialogue_key = "Map005.json#e1/p0/i1";
        let choice_key = "Map005.json#e1/p0/c21";
        let source = "one\ntwo\nthree";
        let long = "This single Japanese source line becomes a much longer English sentence that must be split across several message commands before it can be shown inside the small RPG Maker message window without overflowing the edge.";
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(
            cache.join("strings.jsonl"),
            format!(
                "{}\n{}\n",
                serde_json::json!({"key": dialogue_key, "source": source, "translation": long}),
                serde_json::json!({"key": choice_key, "source": "スキップ！", "translation": "Skip!"})
            ),
        )
        .unwrap();

        let pairs = vec![
            (dialogue_key.to_string(), long.to_string()),
            (choice_key.to_string(), "Skip!".to_string()),
        ];
        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map005.json")).unwrap())
                .unwrap();
        let list = now["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list.len(), 26, "no duplicate message commands");
        assert_eq!(list[23]["code"].as_i64(), Some(102));
        assert_eq!(list[23]["parameters"][0][0], "Skip!");
        assert_eq!(list[24]["code"].as_i64(), Some(402));
        assert_eq!(list[24]["parameters"][1], "Skip!");

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn multiple_wrapped_messages_shift_choices_once() {
        let root = temp_dir("multi-wrap-shift");
        let data = root.join("data");
        let cache = temp_dir("multi-wrap-shift-cache");
        let backup = cache.join("backup");

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        let list = vec![
            serde_json::json!({"code": 101, "parameters": ["", 0, 0, 2, ""]}),
            serde_json::json!({"code": 401, "parameters": ["一"]}),
            serde_json::json!({"code": 401, "parameters": ["二"]}),
            serde_json::json!({"code": 401, "parameters": ["三"]}),
            serde_json::json!({"code": 101, "parameters": ["", 0, 0, 2, ""]}),
            serde_json::json!({"code": 401, "parameters": ["四"]}),
            serde_json::json!({"code": 401, "parameters": ["五"]}),
            serde_json::json!({"code": 401, "parameters": ["六"]}),
            serde_json::json!({
                "code": 102,
                "parameters": [["スキップ！"], 0, 0, 2, 0]
            }),
            serde_json::json!({"code": 402, "parameters": [0, "スキップ！"]}),
            serde_json::json!({"code": 0, "parameters": []}),
        ];
        write(
            &data.join("Map001.json"),
            &serde_json::json!({"events": [{"id": 1, "pages": [{"list": list}]}]}),
        );

        let first = "Map001.json#e1/p0/i1";
        let second = "Map001.json#e1/p0/i5";
        let choice = "Map001.json#e1/p0/c9";
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(
            cache.join("strings.jsonl"),
            format!(
                "{}\n{}\n{}\n",
                serde_json::json!({"key": first, "source": "一\n二\n三"}),
                serde_json::json!({"key": second, "source": "四\n五\n六"}),
                serde_json::json!({"key": choice, "source": "スキップ！"})
            ),
        )
        .unwrap();

        let pairs = vec![
            (first.to_string(), "a\nb\nc\nd\ne\nf".to_string()),
            (second.to_string(), "g\nh\ni\nj".to_string()),
            (choice.to_string(), "Skip!".to_string()),
        ];
        apply_rpgm(&root, &pairs, &backup).unwrap();

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let list = now["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list[12]["code"].as_i64(), Some(102));
        assert_eq!(list[12]["parameters"][0][0], "Skip!");
        assert_eq!(list[13]["code"].as_i64(), Some(402));
        assert_eq!(list[13]["parameters"][1], "Skip!");

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn name_pop_tags_apply_and_undo_without_touching_arguments() {
        let root = temp_dir("namepop-apply");
        let data = root.join("data");
        let backup = temp_dir("namepop-apply-backup");

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        write(
            &data.join("Map001.json"),
            &serde_json::json!({
                "events": [{
                    "id": 1,
                    "note": "<namePop:ウィドウ　敗北フェラ 12>",
                    "pages": [{
                        "list": [
                            {"code": 108, "parameters": ["<namePop:レミィ　乱交 -48 blue>"]},
                            {"code": 0, "parameters": []}
                        ]
                    }]
                }]
            }),
        );

        let pairs = vec![
            (
                "Map001.json#e1/namePop0".to_string(),
                "Widow defeat".to_string(),
            ),
            (
                "Map001.json#e1/p0/t0/namePop0".to_string(),
                "Remy orgy".to_string(),
            ),
        ];
        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let ev = &now["events"][0];
        assert_eq!(ev["note"], "<namePop:Widow　defeat 12>");
        assert_eq!(
            ev["pages"][0]["list"][0]["parameters"][0],
            "<namePop:Remy　orgy -48 blue>"
        );
        // TMNamePop still sees one label token followed by shift/color.
        let note = ev["note"].as_str().unwrap();
        assert_eq!(note.split(' ').next(), Some("<namePop:Widow　defeat"));
        assert_eq!(note.split(' ').nth(1), Some("12>"));

        undo_file_rpgm(&root, &backup, "Map001.json").unwrap();
        let restored: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        assert_eq!(restored["events"][0]["note"], "<namePop:ウィドウ　敗北フェラ 12>");

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn plugin_choices_nested_json_strings_apply_and_undo() {
        let root = temp_dir("plugin-choices");
        let data = root.join("data");
        let backup = temp_dir("plugin-choices-backup");
        let original = r#"[{"label":"次のフェーズに進む","switchId":"","resultNumber":"0"}]"#;

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        write(
            &data.join("Map001.json"),
            &serde_json::json!({
                "events": [{
                    "id": 1,
                    "pages": [{"list": [
                        {"code": 357, "parameters": [
                            "LL_GalgeChoiceWindow", "showChoice", "選択肢の表示",
                            {"choices": original, "maxCols": "1"}
                        ]},
                        {"code": 0, "parameters": []}
                    ]}]
                }]
            }),
        );

        let pairs = vec![(
            "Map001.json#e1/p0/a0~choices~0~label".to_string(),
            "Proceed to the next phase".to_string(),
        )];
        apply_rpgm(&root, &pairs, &backup).unwrap();

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let raw = now["events"][0]["pages"][0]["list"][0]["parameters"][3]["choices"]
            .as_str()
            .unwrap();
        let choices: Value = serde_json::from_str(raw).unwrap();
        assert!(choices[0].is_string(), "struct<choices>[] items stay JSON strings");
        let item: Value = serde_json::from_str(choices[0].as_str().unwrap()).unwrap();
        assert_eq!(item["label"], "Proceed to the next phase");
        assert_eq!(item["switchId"], "");
        assert_eq!(item["resultNumber"], "0");

        undo_file_rpgm(&root, &backup, "Map001.json").unwrap();
        let restored: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        assert_eq!(
            restored["events"][0]["pages"][0]["list"][0]["parameters"][3]["choices"],
            original
        );

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn plugin_choice_after_wrapped_dialogue_applies_without_backup() {
        let root = temp_dir("plugin-choice-shift");
        let data = root.join("data");
        let cache = temp_dir("plugin-choice-shift-cache");
        let backup = cache.join("backup");
        let original = r#"[{"label":"次のフェーズに進む","switchId":"","resultNumber":"0"}]"#;

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        // Already wrapped: three message commands where the cache source had
        // one, so the plugin command moved from index 2 to index 4.
        write(
            &data.join("Map001.json"),
            &serde_json::json!({
                "events": [{
                    "id": 1,
                    "pages": [{"list": [
                        {"code": 101, "parameters": ["", 0, 0, 2, ""]},
                        {"code": 401, "parameters": ["wrapped 1"]},
                        {"code": 401, "parameters": ["wrapped 2"]},
                        {"code": 401, "parameters": ["wrapped 3"]},
                        {"code": 357, "parameters": [
                            "LL_GalgeChoiceWindow", "showChoice", "選択肢の表示",
                            {"choices": original}
                        ]},
                        {"code": 0, "parameters": []}
                    ]}]
                }]
            }),
        );

        let dialogue_key = "Map001.json#e1/p0/i1";
        let choice_key = "Map001.json#e1/p0/a2~choices~0~label";
        let translation = "one\ntwo\nthree\nfour\nfive";
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(
            cache.join("strings.jsonl"),
            format!(
                "{}\n{}\n",
                serde_json::json!({"key": dialogue_key, "source": "one", "translation": translation}),
                serde_json::json!({"key": choice_key, "source": "次のフェーズに進む", "translation": "Proceed"})
            ),
        )
        .unwrap();

        let pairs = vec![
            (dialogue_key.to_string(), translation.to_string()),
            (choice_key.to_string(), "Proceed".to_string()),
        ];
        apply_rpgm(&root, &pairs, &backup).unwrap();

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let list = now["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list[6]["code"].as_i64(), Some(357));
        let raw = list[6]["parameters"][3]["choices"].as_str().unwrap();
        let choices: Value = serde_json::from_str(raw).unwrap();
        assert!(choices[0].is_string());
        let item: Value = serde_json::from_str(choices[0].as_str().unwrap()).unwrap();
        assert_eq!(item["label"], "Proceed");

        undo_file_rpgm(&root, &backup, "Map001.json").unwrap();
        let restored: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let list = restored["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list[4]["code"].as_i64(), Some(357));
        assert_eq!(list[4]["parameters"][3]["choices"], original);

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache);
    }

}
