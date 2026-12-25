// Applying LiveMaker translations back into LSB scripts inside VFF archives.

#[derive(Default)]
struct LmFileUpdates {
    text: BTreeMap<(usize, usize), String>,
    lit: BTreeMap<(usize, usize), String>,
    list: BTreeMap<(usize, usize), BTreeMap<usize, String>>,
}

enum LmUpdateKey {
    Text(usize, usize),
    Lit(usize, usize),
    List(usize, usize, usize),
}

fn parse_update_key(rest: &str) -> Option<LmUpdateKey> {
    let mut parts = rest.split(':');
    match parts.next()? {
        "text" => Some(LmUpdateKey::Text(
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        )),
        "lit" => Some(LmUpdateKey::Lit(
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        )),
        "list" => Some(LmUpdateKey::List(
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        )),
        _ => None,
    }
}

fn literal_replacement(kind: LmLitKind, text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    match kind {
        LmLitKind::PrText | LmLitKind::CalcChoice => normalized.replace('\n', " "),
        _ => normalized.replace('\n', "\r\n"),
    }
}

fn apply_file_updates(bytes: &[u8], updates: &LmFileUpdates) -> Result<(Vec<u8>, usize)> {
    let parsed = parse_lsb(bytes)?;
    let mut replacements: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    let mut applied = 0usize;

    for tp in &parsed.tp_words {
        let block_count = tp_text_blocks(&tp.tp).len();
        let mut block_updates: BTreeMap<usize, String> = BTreeMap::new();
        for ((textins, block), text) in &updates.text {
            if *textins == tp.textins_index
                && *block < block_count
                && !text.trim().is_empty()
            {
                block_updates.insert(*block, text.clone());
            }
        }
        if block_updates.is_empty() {
            continue;
        }
        applied += block_updates.len();
        let mut tp_new = tp.tp.clone();
        replace_tp_text(&mut tp_new, &block_updates)?;
        let new_raw = serialize_tpword(&tp_new);
        let mut replacement = Vec::with_capacity(4 + new_raw.len());
        replacement.extend_from_slice(&(new_raw.len() as u32).to_le_bytes());
        replacement.extend_from_slice(&new_raw);
        replacements.push((tp.offset - 4, tp.offset + tp.len, replacement));
    }

    for slot in &parsed.lit_slots {
        let key = (slot.cmd_index, slot.slot_index);
        match slot.kind {
            LmLitKind::CalcCrlfList => {
                let Some(items) = updates.list.get(&key) else {
                    continue;
                };
                let mut pieces: Vec<String> = slot.text.split("\r\n").map(str::to_string).collect();
                let mut changed = false;
                for (idx, text) in items {
                    if *idx >= pieces.len() || text.trim().is_empty() {
                        continue;
                    }
                    pieces[*idx] = literal_replacement(slot.kind, text);
                    changed = true;
                    applied += 1;
                }
                if !changed {
                    continue;
                }
                let joined = pieces.join("\r\n");
                let encoded = encode_cp932_lossy(&joined);
                let mut replacement = Vec::with_capacity(4 + encoded.len());
                replacement.extend_from_slice(&(encoded.len() as u32).to_le_bytes());
                replacement.extend_from_slice(&encoded);
                replacements.push((slot.prefix_start, slot.byte_end, replacement));
            }
            _ => {
                let Some(text) = updates.lit.get(&key) else {
                    continue;
                };
                if text.trim().is_empty() {
                    continue;
                }
                let value = literal_replacement(slot.kind, text);
                let encoded = encode_cp932_lossy(&value);
                let mut replacement = Vec::with_capacity(4 + encoded.len());
                replacement.extend_from_slice(&(encoded.len() as u32).to_le_bytes());
                replacement.extend_from_slice(&encoded);
                replacements.push((slot.prefix_start, slot.byte_end, replacement));
                applied += 1;
            }
        }
    }

    if replacements.is_empty() {
        return Ok((bytes.to_vec(), 0));
    }
    replacements.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = bytes.to_vec();
    let mut next_start = out.len();
    for (start, end, replacement) in replacements {
        if end > next_start || start > end || end > out.len() {
            bail!("overlapping LiveMaker script edits");
        }
        out.splice(start..end, replacement);
        next_start = start;
    }
    if out == bytes {
        return Ok((out, 0));
    }
    Ok((out, applied))
}

/// Write LiveMaker translations into the game's VFF archive, backing up the
/// original archive parts first so Undo restores them byte-exactly.
pub fn apply_livemaker(
    root: &Path,
    translations: &[(String, String)],
    backup_dir: &Path,
) -> Result<crate::apply::ApplyReport> {
    let archive_path = find_archive(root)
        .ok_or_else(|| anyhow!("no LiveMaker archive found in {}", root.display()))?;
    let archive = LmArchive::open(&archive_path)?;
    let archive_rel = archive_label(root, &archive_path);
    let mut by_file: BTreeMap<String, LmFileUpdates> = BTreeMap::new();
    for (key, text) in translations {
        if text.trim().is_empty() {
            continue;
        }
        let Some((label, rest)) = key.split_once('#') else {
            continue;
        };
        let Some(internal) = split_label(&archive_rel, label) else {
            continue;
        };
        let Some(update_key) = parse_update_key(rest) else {
            continue;
        };
        let entry = by_file.entry(internal.to_string()).or_default();
        match update_key {
            LmUpdateKey::Text(t, b) => {
                entry.text.insert((t, b), text.clone());
            }
            LmUpdateKey::Lit(c, s) => {
                entry.lit.insert((c, s), text.clone());
            }
            LmUpdateKey::List(c, s, i) => {
                entry.list.entry((c, s)).or_default().insert(i, text.clone());
            }
        }
    }
    if by_file.is_empty() {
        return Ok(crate::apply::ApplyReport { applied: 0, files: 0 });
    }

    let mut replacements: HashMap<String, Vec<u8>> = HashMap::new();
    let mut applied = 0usize;
    for (internal, updates) in &by_file {
        let Some(entry) = archive.find(internal) else {
            continue;
        };
        let Ok(bytes) = archive.read_entry(entry) else {
            continue;
        };
        match apply_file_updates(&bytes, updates) {
            Ok((new_bytes, count)) if new_bytes != bytes => {
                replacements.insert(entry.norm_name.clone(), new_bytes);
                applied += count;
            }
            Ok(_) => {}
            Err(e) => eprintln!("[mima] livemaker apply: skip {}: {e}", entry.name),
        }
    }
    if replacements.is_empty() {
        return Ok(crate::apply::ApplyReport { applied: 0, files: 0 });
    }

    let mut touched = Vec::new();
    for part in &archive.parts {
        crate::apply::backup_root_file_link_or_copy(root, part, backup_dir)?;
    }
    // The split archive parts are restored together as one applied file, so
    // per-file Undo cannot leave the header and continuation parts out of sync.
    touched.push(format!("root:{archive_rel}"));
    let outcome = rewrite_archive(&archive, &replacements)?;
    let mut created = Vec::new();
    for path in &outcome.created {
        if let Ok(rel) = path.strip_prefix(root) {
            created.push(format!("root:{}", rel.to_string_lossy().replace('\\', "/")));
        }
    }
    crate::apply::save_manifest(backup_dir, &touched)?;
    if !created.is_empty() {
        crate::apply::record_created_files(backup_dir, &created)?;
    }
    Ok(crate::apply::ApplyReport {
        applied,
        files: touched.len(),
    })
}
