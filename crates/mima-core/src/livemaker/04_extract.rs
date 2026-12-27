// Extraction of LiveMaker dialogue, choices, and visible UI literals.

/// Find the root VFF archive that contains LiveMaker scripts.
pub(crate) fn find_archive(root: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    candidates.sort_by_key(|p| {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if name == "game.dat" {
            0
        } else if name.ends_with(".dat") {
            1
        } else if name.ends_with(".ext") {
            2
        } else if name.ends_with(".exe") {
            3
        } else {
            9
        }
    });
    for path in candidates {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "dat" | "ext" | "exe") {
            continue;
        }
        if !looks_like_vff(&path) {
            continue;
        }
        let Ok(archive) = LmArchive::open(&path) else {
            continue;
        };
        let has_scripts = archive.entries.iter().any(|e| {
            let n = e.norm_name.to_ascii_lowercase();
            n.ends_with(".lsb") || n.ends_with(".lpb")
        });
        if has_scripts {
            return Some(path);
        }
    }
    None
}

fn looks_like_vff(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut head = [0u8; 2];
    if f.read_exact(&mut head).is_err() {
        return false;
    }
    if &head == b"vf" {
        return true;
    }
    if &head != b"MZ" {
        return false;
    }
    let Ok(len) = f.metadata().map(|m| m.len()) else {
        return false;
    };
    if len < 6 || f.seek(SeekFrom::End(-2)).is_err() {
        return false;
    }
    let mut tail = [0u8; 2];
    f.read_exact(&mut tail).is_ok() && &tail == b"lv"
}

pub(crate) fn detect(root: &Path) -> bool {
    find_archive(root).is_some()
}

pub(crate) fn archive_source_paths(root: &Path) -> Option<Vec<PathBuf>> {
    let path = find_archive(root)?;
    LmArchive::open(&path).ok().map(|a| a.parts)
}

pub(crate) fn archive_label(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

pub(crate) fn split_label<'a>(archive_rel: &str, label: &'a str) -> Option<&'a str> {
    let prefix = format!("{archive_rel}/");
    label.strip_prefix(&prefix)
}

fn has_japanese(text: &str) -> bool {
    crate::kirikiri::has_japanese_letters(text)
}

fn looks_like_resource_path(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    [
        ".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".gal", ".ogg", ".mp3",
        ".wav", ".mid", ".mp4", ".webm", ".lsb", ".lsc", ".lpm", ".lpb", ".ttf",
        ".otf", ".woff", ".ini", ".txt",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
        || (value.contains('\\') && lower.contains('\\'))
}

fn push_string(out: &mut Vec<GameString>, key: String, source: String) {
    out.push(GameString {
        key,
        source,
        translation: None,
        origin: Origin::None,
        keep: Vec::new(),
        problems: Vec::new(),
        speaker: None,
    });
}

fn extract_lsb_strings(
    label: &str,
    bytes: &[u8],
    out: &mut Vec<GameString>,
) -> Result<usize> {
    let parsed = parse_lsb(bytes)?;
    let before = out.len();
    let mut items: Vec<(usize, usize, String, String)> = Vec::new();
    for tp in &parsed.tp_words {
        let blocks = tp_text_blocks(&tp.tp);
        for (idx, block) in blocks.iter().enumerate() {
            if block.text.trim().is_empty() || !has_japanese(&block.text) {
                continue;
            }
            let key = format!("{label}#text:{}:{}", tp.textins_index, idx);
            let source = block.text.clone();
            items.push((tp.cmd_index, idx, key, source));
        }
    }
    for slot in &parsed.lit_slots {
        if slot.kind == LmLitKind::CalcCrlfList {
            for (idx, item) in slot.text.split("\r\n").enumerate() {
                if item.trim().is_empty() || !has_japanese(item) {
                    continue;
                }
                if looks_like_resource_path(item) {
                    continue;
                }
                let key = format!(
                    "{label}#list:{}:{}:{}",
                    slot.cmd_index, slot.slot_index, idx
                );
                items.push((slot.cmd_index, 100_000 + slot.slot_index, key, item.to_string()));
            }
            continue;
        }
        if slot.text.trim().is_empty() || !has_japanese(&slot.text) {
            continue;
        }
        if looks_like_resource_path(&slot.text) {
            continue;
        }
        let source = slot.text.replace("\r\n", "\n").replace('\r', "\n");
        let key = format!("{label}#lit:{}:{}", slot.cmd_index, slot.slot_index);
        items.push((
            slot.cmd_index,
            100_000 + slot.slot_index,
            key,
            source,
        ));
    }
    items.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    for (_, _, key, source) in items {
        push_string(out, key, source);
    }
    Ok(out.len() - before)
}

/// Extract translatable LiveMaker 3 strings from the VFF archive's `.lsb`
/// scripts.
pub fn extract_livemaker(root: &Path) -> Result<StringTable> {
    let archive_path = find_archive(root)
        .ok_or_else(|| anyhow!("no LiveMaker archive with .lsb scripts found in {}", root.display()))?;
    let archive = LmArchive::open(&archive_path)?;
    let archive_rel = archive_label(root, &archive_path);
    let mut lsb_indices: Vec<usize> = archive
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.norm_name.to_ascii_lowercase().ends_with(".lsb"))
        .map(|(i, _)| i)
        .collect();
    lsb_indices.sort_by(|&a, &b| archive.entries[a].norm_name.cmp(&archive.entries[b].norm_name));

    let mut strings = Vec::new();
    let mut found = 0usize;
    for idx in lsb_indices {
        let entry = &archive.entries[idx];
        let bytes = match archive.read_entry(entry) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("[mima] livemaker: skip {}: {e}", entry.name);
                continue;
            }
        };
        let label = format!("{archive_rel}/{}", entry.norm_name);
        match extract_lsb_strings(&label, &bytes, &mut strings) {
            Ok(_) => found += 1,
            Err(e) => eprintln!("[mima] livemaker: skip {}: {e}", entry.name),
        }
    }
    if found == 0 {
        bail!("no readable LiveMaker .lsb scripts found in {}", archive_path.display());
    }
    Ok(StringTable {
        game_name: root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        engine: "LiveMaker".into(),
        language: "ja".into(),
        encryption: None,
        strings,
    })
}
