/// Rewrite one file entry inside an XP3 archive, leaving other entries
/// untouched. Used by the Images tab when applying a translated image.
pub fn replace_archive_entry_bytes(root: &Path, rel_path: &str, data: &[u8]) -> Result<()> {
    let (archive_rel, internal) = split_label(rel_path)
        .ok_or_else(|| anyhow!("not an archive path: {rel_path}"))?;
    let archive_path = root.join(archive_rel);
    let original = std::fs::read(&archive_path)
        .with_context(|| format!("missing archive {}", archive_path.display()))?;
    let len = original.len() as u64;
    let mut cursor = Cursor::new(original.as_slice());
    let index = parse_xp3(&mut cursor, len)?;
    if !index.entries.iter().any(|e| e.name == internal) {
        bail!("archive entry not found: {rel_path}");
    }
    let mut replacements = HashMap::new();
    replacements.insert(internal.to_string(), data.to_vec());
    let rebuilt = rebuild_xp3(&index, &original, &replacements, xp3_filter_enabled(root))?;
    write_atomic(&archive_path, &rebuilt)
}

/// Signed KiriKiri releases validate `data.xp3` with a public key stored in
/// `script/release.ks`; as soon as we rewrite the archive, the old `.sig`
/// fails and the game aborts on launch (black screen). Disable only that
/// archive's signature check in the script while keeping the rest intact.
fn disable_archive_signature_check(bytes: &[u8]) -> Option<Vec<u8>> {
    let (text, encoding, bom) = decode_script(bytes);
    if !text.contains("checkSignature(") || !text.contains("'data.xp3'") {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    for piece in text.split_inclusive('\n') {
        let (content, ending) = split_line_piece(piece);
        if content.trim_start().starts_with("'data.xp3'") {
            changed = true;
            continue;
        }
        out.push_str(content);
        out.push_str(ending);
    }
    changed.then(|| encode_script(&out, encoding, &bom))
}

/// Write translations into KiriKiri `.ks` scripts (inside XP3 archives or
/// loose files), backing up each touched archive/script first.
pub fn apply_kirikiri(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
) -> Result<crate::apply::ApplyReport> {
    let filtered = xp3_filter_enabled(root);
    let mut by_file: BTreeMap<String, BTreeMap<usize, LineUpdate>> = BTreeMap::new();
    for (key, text) in translations {
        let Some((file, rest)) = key.split_once('#') else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let Some((line, slot)) = parse_slot(rest) else {
            continue;
        };
        let entry = by_file
            .entry(file.to_string())
            .or_default()
            .entry(line)
            .or_default();
        match slot {
            Slot::Whole => entry.whole = Some(text.clone()),
            Slot::TextAttr(ordinal) => {
                entry.attrs.insert(ordinal, text.clone());
            }
            Slot::EvalStr(tag, lit) => {
                entry.exprs.insert((tag, lit), text.clone());
            }
        }
    }

    let mut applied = 0usize;
    let mut touched: Vec<String> = Vec::new();

    // Group archive-internal files by archive label.
    let mut archives: BTreeMap<String, BTreeMap<String, BTreeMap<usize, LineUpdate>>> =
        BTreeMap::new();
    let mut loose: BTreeMap<String, BTreeMap<usize, LineUpdate>> = BTreeMap::new();
    for (label, updates) in by_file {
        if let Some((archive, internal)) = split_label(&label) {
            archives
                .entry(archive.to_string())
                .or_default()
                .insert(internal.to_string(), updates);
        } else {
            loose.insert(label, updates);
        }
    }

    for (archive_rel, files) in archives {
        let path = root.join(&archive_rel);
        let Ok(original) = std::fs::read(&path) else {
            continue;
        };
        let len = original.len() as u64;
        let mut cursor = Cursor::new(original.as_slice());
        let Ok(index) = parse_xp3(&mut cursor, len) else {
            eprintln!("[mima] apply: skip unreadable archive {archive_rel}");
            continue;
        };
        let mut replacements: HashMap<String, Vec<u8>> = HashMap::new();
        if let Some(entry) = index
            .entries
            .iter()
            .find(|e| e.name == "script/release.ks")
        {
            if let Ok(bytes) = read_entry_data(&mut cursor, entry, filtered) {
                if let Some(patched) = disable_archive_signature_check(&bytes) {
                    replacements.insert("script/release.ks".to_string(), patched);
                }
            }
        }
        for (internal, updates) in files {
            let Some(entry) = index.entries.iter().find(|e| e.name == internal) else {
                continue;
            };
            let Ok(bytes) = read_entry_data(&mut cursor, entry, filtered) else {
                continue;
            };
            match apply_line_updates(&bytes, &updates) {
                Ok(new_bytes) => {
                    if new_bytes != bytes {
                        // Count translated slots that were actually found.
                        applied += updates
                            .values()
                            .map(|u| {
                                if u.whole.is_some() {
                                    1
                                } else {
                                    u.attrs.len() + u.exprs.len()
                                }
                            })
                            .sum::<usize>();
                        replacements.insert(internal, new_bytes);
                    }
                }
                Err(e) => eprintln!("[mima] apply: skip {archive_rel}/{internal}: {e}"),
            }
        }
        if replacements.is_empty() {
            continue;
        }
        match rebuild_xp3(&index, &original, &replacements, filtered) {
            Ok(new_archive) => {
                crate::apply::backup_root_file(root, &path, backup_dir)?;
                write_atomic(&path, &new_archive)?;
                touched.push(format!("root:{archive_rel}"));
            }
            Err(e) => eprintln!("[mima] apply: failed to rebuild {archive_rel}: {e}"),
        }
    }

    for (file_rel, updates) in loose {
        let path = root.join(&file_rel);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        match apply_line_updates(&bytes, &updates) {
            Ok(new_bytes) if new_bytes != bytes => {
                crate::apply::backup_root_file(root, &path, backup_dir)?;
                write_atomic(&path, &new_bytes)?;
                applied += updates
                    .values()
                    .map(|u| {
                        if u.whole.is_some() {
                            1
                        } else {
                            u.attrs.len() + u.exprs.len()
                        }
                    })
                    .sum::<usize>();
                touched.push(format!("root:{file_rel}"));
            }
            Ok(_) => {}
            Err(e) => eprintln!("[mima] apply: skip {file_rel}: {e}"),
        }
    }

    if !touched.is_empty() {
        crate::apply::save_manifest(backup_dir, &touched)?;
    }
    let files = touched.len();
    Ok(crate::apply::ApplyReport { applied, files })
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "archive".into())
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

