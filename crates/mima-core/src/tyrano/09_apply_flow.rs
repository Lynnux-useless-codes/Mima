/// Apply text updates plus pre-rendered archive entries (translated images)
/// in one rewrite per archive. Default TyranoScript mode uses the engine's
/// `[lang_set name="mima"]` pack (`data/others/lang/mima.json`) when supported;
/// `force_tyrano_replace` uses legacy direct scenario replacement.
pub(crate) fn apply_tyrano_with_entries(
    root: &Path,
    translations: &[(String, String)],
    extra_entries: &[(String, Vec<u8>)],
    extra_touched: &[String],
    wrap_dialogue: bool,
    force_tyrano_replace: bool,
    backup_dir: &Path,
) -> Result<crate::apply::ApplyReport> {
    let protected = protect_tyrano_legacy_spaces(root, translations);
    let translations = protected.as_slice();
    let plan = if !force_tyrano_replace && tyrano_supports_lang_pack(root) {
        Some(build_tyrano_lang_pack(root, translations, backup_dir)?)
    } else {
        None
    };
    let (lang_mode, lang_applied, lang_target, lang_json, effective) = match plan {
        Some(plan) if plan.has_entries => (
            true,
            plan.applied,
            plan.target,
            plan.json,
            plan.direct_translations,
        ),
        Some(plan) => (false, 0, None, Vec::new(), plan.direct_translations),
        None => (false, 0, None, Vec::new(), translations.to_vec()),
    };
    let fit = TyranoFit::load(root, &effective, wrap_dialogue && !lang_mode);

    let mut by_file: BTreeMap<String, BTreeMap<usize, TyranoLineUpdate>> = BTreeMap::new();
    let mut lang_by_file: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (key, text) in &effective {
        if text.trim().is_empty() {
            continue;
        }
        let Some((file, rest)) = key.split_once('#') else {
            continue;
        };
        if let Some(path) = rest.strip_prefix("lang:") {
            lang_by_file
                .entry(file.to_string())
                .or_default()
                .insert(path.to_string(), text.clone());
            continue;
        }
        let Some((line, slot)) = parse_tyrano_slot(rest) else {
            continue;
        };
        let entry = by_file
            .entry(file.to_string())
            .or_default()
            .entry(line)
            .or_default();
        match slot {
            TyranoSlot::Whole => entry.whole = Some(text.clone()),
            TyranoSlot::Attr(name, ordinal) => {
                entry.attrs.insert((name, ordinal), text.clone());
            }
            TyranoSlot::Expr(tag, lit) => {
                entry.exprs.insert((tag, lit), text.clone());
            }
            TyranoSlot::Js(lit) => {
                entry.js.insert(lit, text.clone());
            }
        }
    }

    let mut archives: BTreeMap<String, BTreeMap<String, BTreeMap<usize, TyranoLineUpdate>>> =
        BTreeMap::new();
    let mut loose: BTreeMap<String, BTreeMap<usize, TyranoLineUpdate>> = BTreeMap::new();
    for (label, updates) in by_file {
        if let Some((archive, internal)) = split_tyrano_path(&label) {
            archives
                .entry(archive.to_string())
                .or_default()
                .insert(internal.to_string(), updates);
        } else {
            loose.insert(label, updates);
        }
    }
    let mut lang_archives: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>> =
        BTreeMap::new();
    let mut lang_loose: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (label, updates) in lang_by_file {
        if let Some((archive, internal)) = split_tyrano_path(&label) {
            lang_archives
                .entry(archive.to_string())
                .or_default()
                .insert(internal.to_string(), updates);
        } else {
            lang_loose.insert(label, updates);
        }
    }
    let mut extra_archives: BTreeMap<String, HashMap<String, Vec<u8>>> = BTreeMap::new();
    for (rel_path, data) in extra_entries {
        if let Some((archive_rel, internal)) = split_tyrano_path(rel_path) {
            extra_archives
                .entry(archive_rel.to_string())
                .or_default()
                .insert(internal.to_string(), data.clone());
        }
    }

    let mut loose_lang_file: Option<(String, Vec<u8>)> = None;
    match lang_target {
        Some(TyranoLangTarget::Asar {
            archive_rel,
            internal,
        }) if lang_mode => {
            extra_archives
                .entry(archive_rel)
                .or_default()
                .insert(internal, lang_json);
        }
        Some(TyranoLangTarget::Loose { rel }) if lang_mode => {
            loose_lang_file = Some((rel, lang_json));
        }
        _ => {}
    }

    let bootstrap = tyrano_entry_scenario_label(root);
    let mut bootstrap_archive: Option<(String, String)> = None;
    if let Some(label) = &bootstrap {
        if let Some((archive, internal)) = split_tyrano_path(label) {
            bootstrap_archive = Some((archive.to_string(), internal.to_string()));
        } else {
            loose.entry(label.clone()).or_default();
        }
    }
    let has_jname_translation = effective.iter().any(|(key, _)| key.contains(":jname:"));
    let (speaker_aliases, alias_labels) = if !lang_mode && has_jname_translation {
        collect_tyrano_chara_aliases(root, backup_dir)
    } else {
        (HashMap::new(), Vec::new())
    };
    if !speaker_aliases.is_empty() {
        for label in &alias_labels {
            if let Some((archive, internal)) = split_tyrano_path(label) {
                archives
                    .entry(archive.to_string())
                    .or_default()
                    .entry(internal.to_string())
                    .or_default();
            } else {
                loose.entry(label.clone()).or_default();
            }
        }
    }

    let mut archive_rels: Vec<String> = archives
        .keys()
        .chain(lang_archives.keys())
        .chain(extra_archives.keys())
        .cloned()
        .collect();
    if let Some((archive, _)) = &bootstrap_archive {
        archive_rels.push(archive.clone());
    }
    archive_rels.sort();
    archive_rels.dedup();

    let mut direct_applied = 0usize;
    let mut touched: Vec<String> = Vec::new();
    let const_lang_internal: &str = "data/others/lang/mima.json";

    for archive_rel in archive_rels {
        let path = root.join(&archive_rel);
        let Ok(info) = read_asar_info(&path) else {
            continue;
        };
        let old_files: HashMap<String, AsarFile> = list_asar_files(&info.header)
            .into_iter()
            .map(|f| (f.path.clone(), f))
            .collect();
        let mut replacements: HashMap<String, Vec<u8>> = HashMap::new();
        if let Some(files) = archives.get(&archive_rel) {
            for (internal, updates) in files {
                let Some(entry) = old_files.get(internal) else {
                    continue;
                };
                if entry.unpacked {
                    continue;
                }
                let Ok(raw) = read_asar_entry(&path, info.data_base, entry) else {
                    continue;
                };
                let bytes = if lang_mode {
                    raw
                } else {
                    strip_tyrano_lang_set(&raw)?.unwrap_or(raw)
                };
                let updated = match apply_tyrano_line_updates(&bytes, updates, &fit) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        eprintln!("[mima] apply: skip {archive_rel}/{internal}: {e}");
                        continue;
                    }
                };
                let new_bytes = if speaker_aliases.is_empty() {
                    updated
                } else {
                    rewrite_tyrano_speaker_aliases(&updated, &speaker_aliases)?
                };
                let new_bytes = rewrite_tyrano_button_sizes(&new_bytes, &fit)?;
                if new_bytes != bytes {
                    direct_applied += tyrano_update_count(updates);
                    replacements.insert(internal.clone(), new_bytes);
                }
            }
        }
        if let Some(files) = lang_archives.get(&archive_rel) {
            for (internal, updates) in files {
                let Some(entry) = old_files.get(internal) else {
                    continue;
                };
                if entry.unpacked {
                    continue;
                }
                let Ok(bytes) = read_asar_entry(&path, info.data_base, entry) else {
                    continue;
                };
                match apply_tyrano_lang(&bytes, updates) {
                    Ok((new_bytes, count)) if new_bytes != bytes => {
                        direct_applied += count;
                        replacements.insert(internal.clone(), new_bytes);
                    }
                    Ok(_) => {}
                    Err(e) => eprintln!("[mima] apply: skip {archive_rel}/{internal}: {e}"),
                }
            }
        }
        if let Some(extra) = extra_archives.get(&archive_rel) {
            for (internal, data) in extra {
                let mut unchanged = false;
                if internal == const_lang_internal {
                    if let Some(old) = old_files.get(internal) {
                        if !old.unpacked && old.size == data.len() as u64 {
                            if let Ok(old_bytes) = read_asar_entry(&path, info.data_base, old) {
                                unchanged = old_bytes == *data;
                            }
                        }
                    }
                }
                if !unchanged {
                    replacements.insert(internal.clone(), data.clone());
                }
            }
        }
        if let Some((boot_archive, internal)) = &bootstrap_archive {
            if boot_archive == &archive_rel {
                if let Some(old) = old_files.get(internal) {
                    if !old.unpacked {
                        let base = match replacements.get(internal) {
                            Some(bytes) => bytes.clone(),
                            None => read_asar_entry(&path, info.data_base, old)
                                .unwrap_or_default(),
                        };
                        let transformed = if lang_mode {
                            inject_tyrano_lang_set(&base)?
                        } else {
                            strip_tyrano_lang_set(&base)?.unwrap_or_else(|| base.clone())
                        };
                        if transformed != base {
                            replacements.insert(internal.clone(), transformed);
                        }
                    }
                }
            }
        }
        if replacements.is_empty() {
            continue;
        }
        crate::apply::backup_root_file_link_or_copy(root, &path, backup_dir)?;
        replace_asar_entries(&path, &replacements)?;
        touched.push(format!("root:{archive_rel}"));
    }

    for (file_rel, updates) in loose {
        let path = root.join(&file_rel);
        let Ok(raw) = std::fs::read(&path) else {
            continue;
        };
        let bytes = if lang_mode {
            raw.clone()
        } else {
            strip_tyrano_lang_set(&raw)?.unwrap_or_else(|| raw.clone())
        };
        let mut new_bytes = match apply_tyrano_line_updates(&bytes, &updates, &fit) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("[mima] apply: skip {file_rel}: {e}");
                continue;
            }
        };
        if !speaker_aliases.is_empty() {
            new_bytes = rewrite_tyrano_speaker_aliases(&new_bytes, &speaker_aliases)?;
        }
        new_bytes = rewrite_tyrano_button_sizes(&new_bytes, &fit)?;
        if lang_mode && bootstrap.as_deref() == Some(file_rel.as_str()) {
            new_bytes = inject_tyrano_lang_set(&new_bytes)?;
        }
        if new_bytes != raw {
            crate::apply::backup_root_file(root, &path, backup_dir)?;
            write_tyrano_atomic(&path, &new_bytes)?;
            direct_applied += tyrano_update_count(&updates);
            touched.push(format!("root:{file_rel}"));
        }
    }
    for (file_rel, updates) in lang_loose {
        let path = root.join(&file_rel);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        match apply_tyrano_lang(&bytes, &updates) {
            Ok((new_bytes, count)) if new_bytes != bytes => {
                crate::apply::backup_root_file(root, &path, backup_dir)?;
                write_tyrano_atomic(&path, &new_bytes)?;
                direct_applied += count;
                touched.push(format!("root:{file_rel}"));
            }
            Ok(_) => {}
            Err(e) => eprintln!("[mima] apply: skip {file_rel}: {e}"),
        }
    }

    let mut created: Vec<String> = Vec::new();
    if let Some((rel, data)) = loose_lang_file {
        let path = root.join(&rel);
        let same = path
            .is_file()
            .then(|| std::fs::read(&path).ok().map(|old| old == data))
            .flatten()
            .unwrap_or(false);
        if !same {
            let manifest_key = format!("root:{rel}");
            let existing = crate::apply::applied_files(backup_dir);
            if path.exists() && !existing.iter().any(|f| f == &manifest_key) {
                crate::apply::backup_root_file(root, &path, backup_dir)?;
                touched.push(manifest_key);
            } else if !path.exists() {
                created.push(manifest_key);
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            write_tyrano_atomic(&path, &data)?;
        }
    }

    let mut manifest_touched = touched.clone();
    manifest_touched.extend(extra_touched.iter().cloned());
    if !manifest_touched.is_empty() {
        crate::apply::save_manifest(backup_dir, &manifest_touched)?;
    }
    if !created.is_empty() {
        crate::apply::record_created_files(backup_dir, &created)?;
    }
    let changed = !touched.is_empty() || !created.is_empty();
    Ok(crate::apply::ApplyReport {
        applied: if changed {
            lang_applied + direct_applied
        } else {
            0
        },
        files: touched.len() + created.len(),
    })
}
