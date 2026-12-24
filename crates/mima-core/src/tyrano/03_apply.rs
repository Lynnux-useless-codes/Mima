#[derive(Default, Clone, Debug)]
struct TyranoLineUpdate {
    whole: Option<String>,
    attrs: BTreeMap<(String, usize), String>,
    exprs: BTreeMap<(usize, usize), String>,
    js: BTreeMap<usize, String>,
}

#[derive(Clone, Debug)]
enum TyranoSlot {
    Whole,
    Attr(String, usize),
    Expr(usize, usize),
    Js(usize),
}

fn parse_tyrano_slot(rest: &str) -> Option<(usize, TyranoSlot)> {
    let tail = rest.strip_prefix('L')?;
    let mut parts = tail.split(':');
    let line: usize = parts.next()?.parse().ok()?;
    let Some(kind) = parts.next() else {
        return Some((line, TyranoSlot::Whole));
    };
    match kind {
        "text" | "jname" | "val" => {
            let ordinal: usize = parts.next()?.parse().ok()?;
            Some((line, TyranoSlot::Attr(kind.to_string(), ordinal)))
        }
        "expr" => {
            let tag: usize = parts.next()?.parse().ok()?;
            let lit: usize = parts.next()?.parse().ok()?;
            Some((line, TyranoSlot::Expr(tag, lit)))
        }
        "js" => {
            let lit: usize = parts.next()?.parse().ok()?;
            Some((line, TyranoSlot::Js(lit)))
        }
        _ => None,
    }
}

fn replace_attr_named(
    line: &str,
    attr_name: &str,
    ordinal: usize,
    replacement: &str,
) -> Option<String> {
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos < line.len() {
        let ch = line[pos..].chars().next().unwrap();
        if ch == '[' {
            if let Some(end) = crate::kirikiri::tag_end(line, pos) {
                let tag = &line[pos..end];
                for attr in crate::kirikiri::parse_tag_attrs(tag) {
                    if attr.name == attr_name && attr.literal {
                        if count == ordinal {
                            let safe = crate::kirikiri::sanitize_attr_translation(
                                replacement,
                                attr.quote,
                            )
                            // Tyrano's scenario parser finds `]` without
                            // quote awareness; brackets in a value would end
                            // the tag early and corrupt the line.
                            .replace('[', "［")
                            .replace(']', "］");
                            let mut out = String::with_capacity(line.len() + safe.len());
                            out.push_str(&line[..pos + attr.value_start]);
                            out.push_str(&safe);
                            out.push_str(&line[pos + attr.value_end..]);
                            return Some(out);
                        }
                        count += 1;
                    }
                }
                pos = end;
                continue;
            }
        }
        pos += ch.len_utf8();
    }
    None
}

fn replace_js_literal(line: &str, ordinal: usize, replacement: &str) -> Option<String> {
    let code = strip_js_line_comment(line);
    let literals = crate::kirikiri::scan_tjs_literals(code);
    let lit = literals.get(ordinal)?;
    let safe = crate::kirikiri::sanitize_expr_translation(replacement, lit.quote);
    let mut out = String::with_capacity(line.len() + safe.len());
    out.push_str(&line[..lit.content_start]);
    out.push_str(&safe);
    out.push_str(&line[lit.content_end..]);
    Some(out)
}

fn apply_tyrano_line_updates(
    bytes: &[u8],
    updates: &BTreeMap<usize, TyranoLineUpdate>,
) -> Result<Vec<u8>> {
    let (text, encoding, bom) = crate::kirikiri::decode_script(bytes);
    let pieces: Vec<&str> = text.split_inclusive('\n').collect();
    if pieces.is_empty() {
        return Ok(bytes.to_vec());
    }
    let mut out_text = String::with_capacity(text.len() + 1024);
    let mut changed = false;
    for (idx, piece) in pieces.iter().enumerate() {
        let (content, ending) = crate::kirikiri::split_line_piece(piece);
        if let Some(update) = updates.get(&idx) {
            let mut new_content = content.to_string();
            if let Some(whole) = &update.whole {
                let start = crate::kirikiri::message_start(content).unwrap_or(0);
                let safe = crate::kirikiri::sanitize_line_translation(whole);
                let raw_content = format!("{}{}", &content[..start], safe);
                let (fixed, _) = crate::kirikiri::repair_kag_tags(content, &raw_content);
                new_content = fixed;
                changed = true;
            } else {
                for ((attr_name, ordinal), value) in &update.attrs {
                    if let Some(next) =
                        replace_attr_named(&new_content, attr_name, *ordinal, value)
                    {
                        new_content = next;
                        changed = true;
                    }
                }
                for ((tag_ordinal, lit_ordinal), value) in &update.exprs {
                    let safe = value.replace('[', "［").replace(']', "］");
                    if let Some(next) = crate::kirikiri::replace_eval_string(
                        &new_content,
                        *tag_ordinal,
                        *lit_ordinal,
                        &safe,
                    ) {
                        new_content = next;
                        changed = true;
                    }
                }
                for (lit_ordinal, value) in &update.js {
                    if let Some(next) = replace_js_literal(&new_content, *lit_ordinal, value) {
                        new_content = next;
                        changed = true;
                    }
                }
            }
            out_text.push_str(&new_content);
        } else {
            out_text.push_str(content);
        }
        out_text.push_str(ending);
    }
    if !changed {
        return Ok(bytes.to_vec());
    }
    Ok(crate::kirikiri::encode_script(&out_text, encoding, &bom))
}

fn tyrano_update_count(updates: &BTreeMap<usize, TyranoLineUpdate>) -> usize {
    updates
        .values()
        .map(|u| {
            if u.whole.is_some() {
                1
            } else {
                u.attrs.len() + u.exprs.len() + u.js.len()
            }
        })
        .sum()
}

fn write_tyrano_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_file_name(format!(
        "{}.mima-tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into())
    ));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Write TyranoScript translations into `.ks` scripts and `tyrano/lang.js`
/// (loose or inside `resources/app.asar`), backing up each touched
/// file/archive first.
pub fn apply_tyrano(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
) -> Result<crate::apply::ApplyReport> {
    apply_tyrano_with_entries(root, translations, &[], &[], backup_dir)
}

/// Apply text updates plus pre-rendered archive entries (translated images)
/// in one rewrite per archive.
pub(crate) fn apply_tyrano_with_entries(
    root: &Path,
    translations: &[(String, String)],
    extra_entries: &[(String, Vec<u8>)],
    extra_touched: &[String],
    backup_dir: &Path,
) -> Result<crate::apply::ApplyReport> {
    let mut by_file: BTreeMap<String, BTreeMap<usize, TyranoLineUpdate>> = BTreeMap::new();
    let mut lang_by_file: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (key, text) in translations {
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

    let mut applied = 0usize;
    let mut touched: Vec<String> = Vec::new();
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
    let mut extra_archives: BTreeMap<String, HashMap<String, Vec<u8>>> =
        BTreeMap::new();
    for (rel_path, data) in extra_entries {
        if let Some((archive_rel, internal)) = split_tyrano_path(rel_path) {
            extra_archives
                .entry(archive_rel.to_string())
                .or_default()
                .insert(internal.to_string(), data.clone());
        }
    }
    let mut archive_rels: Vec<String> = archives
        .keys()
        .chain(lang_archives.keys())
        .chain(extra_archives.keys())
        .cloned()
        .collect();
    archive_rels.sort();
    archive_rels.dedup();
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
                let Ok(bytes) = read_asar_entry(&path, info.data_base, entry) else {
                    continue;
                };
                match apply_tyrano_line_updates(&bytes, updates) {
                    Ok(new_bytes) if new_bytes != bytes => {
                        applied += tyrano_update_count(updates);
                        replacements.insert(internal.clone(), new_bytes);
                    }
                    Ok(_) => {}
                    Err(e) => eprintln!("[mima] apply: skip {archive_rel}/{internal}: {e}"),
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
                        applied += count;
                        replacements.insert(internal.clone(), new_bytes);
                    }
                    Ok(_) => {}
                    Err(e) => eprintln!("[mima] apply: skip {archive_rel}/{internal}: {e}"),
                }
            }
        }
        if let Some(extra) = extra_archives.get(&archive_rel) {
            for (internal, data) in extra {
                replacements.insert(internal.clone(), data.clone());
            }
        }
        if replacements.is_empty() {
            continue;
        }
        if let Err(e) =
            crate::apply::backup_root_file_link_or_copy(root, &path, backup_dir)
        {
            anyhow::bail!("failed to back up {archive_rel}: {e}");
        }
        if let Err(e) = replace_asar_entries(&path, &replacements) {
            anyhow::bail!("failed to rewrite {archive_rel}: {e}");
        }
        touched.push(format!("root:{archive_rel}"));
    }

    for (file_rel, updates) in loose {
        let path = root.join(&file_rel);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        match apply_tyrano_line_updates(&bytes, &updates) {
            Ok(new_bytes) if new_bytes != bytes => {
                crate::apply::backup_root_file(root, &path, backup_dir)?;
                write_tyrano_atomic(&path, &new_bytes)?;
                applied += tyrano_update_count(&updates);
                touched.push(format!("root:{file_rel}"));
            }
            Ok(_) => {}
            Err(e) => eprintln!("[mima] apply: skip {file_rel}: {e}"),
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
                applied += count;
                touched.push(format!("root:{file_rel}"));
            }
            Ok(_) => {}
            Err(e) => eprintln!("[mima] apply: skip {file_rel}: {e}"),
        }
    }

    let files = touched.len();
    let mut manifest_touched = touched;
    manifest_touched.extend(extra_touched.iter().cloned());
    if !manifest_touched.is_empty() {
        crate::apply::save_manifest(backup_dir, &manifest_touched)?;
    }
    Ok(crate::apply::ApplyReport { applied, files })
}
