// Artemis image/font entries inside PF8 archives, exposed to the Images tab
// through virtual paths (`archive.pfs/path/inside/archive.png`).

/// Split a virtual Artemis archive path into `(archive_rel, internal_path)`.
pub fn split_artemis_path(rel_path: &str) -> Option<(&str, &str)> {
    let (archive_rel, internal) = rel_path.split_once('/')?;
    let lower = archive_rel.to_ascii_lowercase();
    if lower.ends_with(".pfs") || lower.contains(".pfs.") {
        Some((archive_rel, internal))
    } else {
        None
    }
}

fn is_artemis_image(norm_name: &str) -> bool {
    let lower = norm_name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tga" | "dds" | "ico" | "svg" | "tlg"
    )
}

fn is_artemis_font(norm_name: &str) -> bool {
    let lower = norm_name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    matches!(ext, "ttf" | "otf" | "ttc" | "woff")
}

/// List image entries across all root-level PF8 archives.
pub fn scan_pf8_image_entries(root: &Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for archive in find_archives(root) {
        let archive_name = archive
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        for entry in &archive.entries {
            if is_artemis_image(&entry.norm_name) {
                out.push((
                    format!("{archive_name}/{}", entry.norm_name),
                    entry.size as u64,
                ));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// List font entries inside PF8 archives for the image renderer.
pub fn scan_pf8_font_entries(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for archive in find_archives(root) {
        let archive_name = archive
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        for entry in &archive.entries {
            if is_artemis_font(&entry.norm_name) {
                out.push(format!("{archive_name}/{}", entry.norm_name));
            }
        }
    }
    out.sort();
    out
}

/// Read one decrypted PF8 entry addressed by its virtual path.
pub fn read_archive_entry_bytes(root: &Path, rel_path: &str) -> Result<Vec<u8>> {
    let (archive_rel, internal) =
        split_artemis_path(rel_path).ok_or_else(|| anyhow!("not a PF8 archive path: {rel_path}"))?;
    let archive_path = root.join(archive_rel);
    let archive = Pf8Archive::open(&archive_path)?;
    let entry = archive
        .entries
        .iter()
        .find(|e| e.norm_name == internal)
        .ok_or_else(|| anyhow!("PF8 archive entry not found: {rel_path}"))?;
    archive.read_entry(entry)
}

/// Replace one PF8 entry by its virtual path, rewriting the archive atomically.
pub fn replace_archive_entry_bytes(root: &Path, rel_path: &str, data: &[u8]) -> Result<()> {
    replace_archive_entries_batch(root, &[(rel_path.to_string(), data.to_vec())])
}

/// Replace several entries, grouping by archive so each archive is rewritten
/// at most once (important for multi-hundred-megabyte PF8 files). Entries whose
/// current bytes already equal the replacement are skipped, making Undo after
/// a whole-archive restore a cheap no-op.
pub fn replace_archive_entries_batch(root: &Path, entries: &[(String, Vec<u8>)]) -> Result<()> {
    let mut by_archive: BTreeMap<String, BTreeMap<String, &[u8]>> = BTreeMap::new();
    for (rel_path, data) in entries {
        let (archive_rel, internal) = split_artemis_path(rel_path)
            .ok_or_else(|| anyhow!("not a PF8 archive path: {rel_path}"))?;
        by_archive
            .entry(archive_rel.to_string())
            .or_default()
            .insert(internal.to_string(), data.as_slice());
    }
    for (archive_rel, files) in by_archive {
        let archive_path = root.join(&archive_rel);
        let archive = Pf8Archive::open(&archive_path)?;
        let mut replacements: HashMap<String, Vec<u8>> = HashMap::new();
        for (internal, data) in files {
            let entry = archive
                .entries
                .iter()
                .find(|e| e.norm_name == internal)
                .ok_or_else(|| anyhow!("PF8 archive entry not found: {archive_rel}/{internal}"))?;
            if entry.size as usize == data.len() {
                if let Ok(existing) = archive.read_entry(entry) {
                    if existing == data {
                        continue;
                    }
                }
            }
            replacements.insert(entry.norm_name.clone(), data.to_vec());
        }
        if !replacements.is_empty() {
            rewrite_pf8(&archive, &replacements)?;
        }
    }
    Ok(())
}
