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

    let mut tyrano_restores: Vec<(String, Vec<u8>, PathBuf)> = Vec::new();
    let mut artemis_restores: Vec<(String, Vec<u8>, PathBuf)> = Vec::new();
    for rel in &manifest.files {
        if let Some(extra) = rel.strip_prefix("root:") {
            if crate::tyrano::split_tyrano_path(extra).is_some() {
                let extra_path = Path::new(extra);
                if extra_path
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_)))
                {
                    anyhow::bail!("backup manifest contains an unsafe path: {rel}");
                }
                let src = backup_dir.join("embedded").join(extra);
                if !src.is_file() {
                    anyhow::bail!("backup file is missing: {}", src.display());
                }
                tyrano_restores.push((extra.to_string(), std::fs::read(&src)?, src));
                continue;
            }
            if crate::artemis::split_artemis_path(extra).is_some() {
                let extra_path = Path::new(extra);
                if extra_path
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_)))
                {
                    anyhow::bail!("backup manifest contains an unsafe path: {rel}");
                }
                let src = backup_dir.join("embedded").join(extra);
                if !src.is_file() {
                    anyhow::bail!("backup file is missing: {}", src.display());
                }
                artemis_restores.push((extra.to_string(), std::fs::read(&src)?, src));
                continue;
            }
        }
        restore_manifest_file(root, data.as_deref(), backup_dir, rel)?;
    }
    restore_embedded_batch(root, "TyranoScript", &tyrano_restores, |root, batch| {
        crate::tyrano::replace_archive_entries_batch(root, batch)
    })?;
    restore_embedded_batch(root, "Artemis", &artemis_restores, |root, batch| {
        crate::artemis::replace_archive_entries_batch(root, batch)
    })?;
    let mut restored = manifest.files.len();
    for rel in &manifest.created {
        if remove_created_path(root, rel)? {
            restored += 1;
        }
    }

    clear_backup_dir(backup_dir)?;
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
            clear_backup_dir(backup_dir)?;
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
        clear_backup_dir(backup_dir)?;
    } else {
        write_manifest(backup_dir, &manifest)?;
    }

    Ok(UndoFileReport {
        file: file.to_string(),
        remaining: manifest.files.len() + manifest.created.len(),
    })
}

