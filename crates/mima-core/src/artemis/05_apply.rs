// Applying Artemis translations back into `.ast`, `.tbl`, and `.lua` entries
// inside PF8 archives, with backup/undo through Mima's standard manifest.

pub fn apply_artemis(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
) -> Result<crate::apply::ApplyReport> {
    let archives = find_archives(root);
    if archives.is_empty() {
        bail!("no Artemis PF8 archives found in {}", root.display());
    }
    let mut token_edits: HashMap<String, BTreeMap<usize, String>> = HashMap::new();
    let mut name_keys: HashMap<(String, usize), String> = HashMap::new();
    for (key, text) in translations {
        if text.trim().is_empty() {
            continue;
        }
        let Some((label, rest)) = key.split_once('#') else {
            continue;
        };
        if let Some(ord_s) = rest.strip_prefix("s:") {
            if let Ok(ord) = ord_s.parse::<usize>() {
                token_edits
                    .entry(label.to_string())
                    .or_default()
                    .insert(ord, text.clone());
            }
        } else if let Some(ord_s) = rest.strip_prefix("name:") {
            if let Ok(ord) = ord_s.parse::<usize>() {
                name_keys.insert((label.to_string(), ord), text.clone());
            }
        }
    }
    if token_edits.is_empty() && name_keys.is_empty() {
        return Ok(crate::apply::ApplyReport { applied: 0, files: 0 });
    }

    // Resolve global speaker-name translations against the current value of
    // each canonical name token. This also works after a previous Apply when
    // the canonical token currently holds the old translation.
    let canonical_labels: HashSet<String> =
        name_keys.keys().map(|(label, _)| label.clone()).collect();
    let mut by_label: HashMap<&str, HashMap<usize, &str>> = HashMap::new();
    for ((label, ord), text) in &name_keys {
        by_label
            .entry(label.as_str())
            .or_default()
            .insert(*ord, text.as_str());
    }
    let mut name_values: HashMap<String, String> = HashMap::new();
    if !name_keys.is_empty() {
        for archive in &archives {
            let archive_rel = archive_label(root, &archive.path);
            for entry in &archive.entries {
                let label = format!("{archive_rel}/{}", entry.norm_name);
                if !canonical_labels.contains(&label) {
                    continue;
                }
                let Some(ord_map) = by_label.get(label.as_str()) else {
                    continue;
                };
                let Ok(bytes) = archive.read_entry(entry) else {
                    continue;
                };
                let Ok(src) = String::from_utf8(bytes) else {
                    continue;
                };
                let Ok(scan) = scan_ast(&src) else {
                    continue;
                };
                let lex = lex_lua(&src);
                for ord in scan.names {
                    let Some(new_text) = ord_map.get(&ord) else {
                        continue;
                    };
                    let Some(s) = lex.strings.get(ord) else {
                        continue;
                    };
                    if s.value != **new_text {
                        name_values.insert(s.value.clone(), (*new_text).to_string());
                    }
                }
            }
        }
    }

    let mut applied = 0usize;
    let mut applied_names: HashSet<String> = HashSet::new();
    let mut touched: Vec<String> = Vec::new();
    for archive in &archives {
        let archive_rel = archive_label(root, &archive.path);
        let mut replacements: HashMap<String, Vec<u8>> = HashMap::new();
        for entry in &archive.entries {
            let label = format!("{archive_rel}/{}", entry.norm_name);
            let edits = token_edits.get(&label);
            let is_ast = entry.norm_name.to_ascii_lowercase().ends_with(".ast");
            if edits.is_none() && !(is_ast && !name_values.is_empty()) {
                continue;
            }
            let Ok(bytes) = archive.read_entry(entry) else {
                continue;
            };
            let Ok(src) = String::from_utf8(bytes) else {
                continue;
            };
            let lex = lex_lua(&src);
            let mut combined: BTreeMap<usize, String> = edits.cloned().unwrap_or_default();
            if is_ast && !name_values.is_empty() {
                if let Ok(scan) = scan_ast(&src) {
                    for ord in scan.names {
                        if let Some(s) = lex.strings.get(ord) {
                            if let Some(new_text) = name_values.get(&s.value) {
                                if s.value != *new_text {
                                    applied_names.insert(s.value.clone());
                                    combined
                                        .entry(ord)
                                        .or_insert_with(|| new_text.clone());
                                }
                            }
                        }
                    }
                }
            }
            if combined.is_empty() {
                continue;
            }
            let (new_src, changed) = apply_lua_string_edits(&src, &combined);
            if changed > 0 && new_src != src {
                if let Some(edits) = edits {
                    applied += edits
                        .iter()
                        .filter(|(ord, text)| {
                            lex.strings
                                .get(**ord)
                                .map(|s| s.value != **text)
                                .unwrap_or(false)
                        })
                        .count();
                }
                replacements.insert(entry.norm_name.clone(), new_src.into_bytes());
            }
        }
        if replacements.is_empty() {
            continue;
        }
        crate::apply::backup_root_file_link_or_copy(root, &archive.path, backup_dir)?;
        rewrite_pf8(archive, &replacements)?;
        touched.push(format!("root:{archive_rel}"));
        crate::apply::save_manifest(backup_dir, &touched)?;
    }
    applied += applied_names.len();
    Ok(crate::apply::ApplyReport {
        applied,
        files: touched.len(),
    })
}
