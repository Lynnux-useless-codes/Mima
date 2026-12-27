/// Keep tokens for one engine's source string. RPG Maker uses backslash
/// control codes; KiriKiri uses KAG `[...]` tags.
pub fn keep_tokens_for(engine: &str, source: &str) -> Vec<String> {
    keep_tokens_for_key(engine, "", source)
}

/// Keep tokens for one extracted string. The key matters for RPG Maker:
/// choice conditions and plugin `<...>` tags depend on where the string
/// lives (MPP_ChoiceEX choice vs. plugin script literal).
pub fn keep_tokens_for_key(engine: &str, key: &str, source: &str) -> Vec<String> {
    let lower = engine.to_ascii_lowercase();
    if lower.contains("ren'py") || lower.contains("renpy") {
        crate::renpy::keep_tokens(source)
    } else if lower.contains("tyrano") {
        crate::kirikiri::keep_tokens(source)
    } else if lower.contains("kirikiri") {
        crate::kirikiri::keep_tokens(source)
    } else if lower.contains("artemis") {
        crate::artemis::keep_tokens(source)
    } else if lower.contains("livemaker") || lower.contains("live maker") {
        Vec::new()
    } else {
        crate::guard::rpgm_keep_tokens(key, source)
    }
}

/// Bumped whenever extraction gains coverage, so older caches that only
/// contain the previous string set are treated as stale.
// v15: TyranoScript `tyrano/lang.js` engine/UI messages are extracted.
// v16: LiveMaker 3 VFF/LSB dialogue, choices, and UI literals are extracted.
// v17: Artemis PF8 `.ast`/`.tbl`/`.lua` dialogue, choices, names and UI text.
// v18: GameString speaker metadata (Artemis `.ast` speakers, Tyrano `#` lines).
const CACHE_VERSION: u32 = 18;

/// Header line of a cache file.
#[derive(serde::Serialize, serde::Deserialize)]
struct Header {
    version: u32,
    game_name: String,
    engine: String,
    language: String,
    count: usize,
    /// Whether the cache includes plugin script literals.
    #[serde(default)]
    plugins: bool,
    /// Detected archive protection, e.g. `Protected XP3`.
    #[serde(default)]
    encryption: Option<String>,
}

/// Stable, filename-safe cache key for a game root: FNV-1a over the path.
pub fn cache_key(root: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in root.to_string_lossy().as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    format!("{h:016x}-{safe}.jsonl")
}

/// True if the cache exists, matches the requested extraction options, and
/// is at least as new as every `data/*.json`.
pub fn cache_fresh(cache: &Path, data_dir: &Path, translate_plugins: bool) -> bool {
    let Ok(cache_time) = std::fs::metadata(cache).and_then(|m| m.modified()) else {
        return false;
    };
    // Caches written by an older extractor or with different options miss
    // strings; re-extract.
    let Ok(file) = std::fs::File::open(cache) else {
        return false;
    };
    let mut first = String::new();
    if BufReader::new(file).read_line(&mut first).unwrap_or(0) == 0 {
        return false;
    }
    match serde_json::from_str::<Header>(&first) {
        Ok(header) if header.version == CACHE_VERSION && header.plugins == translate_plugins => {}
        _ => return false,
    }
    let Ok(entries) = std::fs::read_dir(data_dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().map(|x| x == "json").unwrap_or(false) {
            if let Ok(t) = entry.metadata().and_then(|m| m.modified()) {
                if t > cache_time {
                    return false;
                }
            }
        }
    }

    // Plugin literals are addressed by byte offset, so a changed script
    // invalidates the cache too. Plugins can live in subfolders.
    if translate_plugins {
        fn plugin_js_newer(dir: &Path, cache_time: std::time::SystemTime) -> bool {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return false;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().starts_with('.') {
                    continue;
                }
                let path = entry.path();
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_dir() {
                    if plugin_js_newer(&path, cache_time) {
                        return true;
                    }
                } else if ft.is_file()
                    && path.extension().map(|x| x == "js").unwrap_or(false)
                {
                    if let Ok(t) = entry.metadata().and_then(|m| m.modified()) {
                        if t > cache_time {
                            return true;
                        }
                    }
                }
            }
            false
        }
        if let Some(root) = data_dir.parent() {
            let plugin_dir = root.join("js").join("plugins");
            if plugin_dir.is_dir() && plugin_js_newer(&plugin_dir, cache_time) {
                return false;
            }
        }
    }
    true
}

/// True if a KiriKiri cache exists, matches the options, and is at least as
/// new as every `.xp3` archive and loose `.ks` script in the game folder.
pub fn cache_fresh_kirikiri(cache: &Path, root: &Path, translate_plugins: bool) -> bool {
    let Ok(cache_time) = std::fs::metadata(cache).and_then(|m| m.modified()) else {
        return false;
    };
    let Ok(file) = std::fs::File::open(cache) else {
        return false;
    };
    let mut first = String::new();
    if BufReader::new(file).read_line(&mut first).unwrap_or(0) == 0 {
        return false;
    }
    match serde_json::from_str::<Header>(&first) {
        Ok(header)
            if header.version == CACHE_VERSION
                && header.plugins == translate_plugins
                && header.engine.to_ascii_lowercase().contains("kirikiri") => {}
        _ => return false,
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_archive = path
            .extension()
            .map(|x| x.eq_ignore_ascii_case("xp3"))
            .unwrap_or(false);
        if is_archive {
            if let Ok(t) = entry.metadata().and_then(|m| m.modified()) {
                if t > cache_time {
                    return false;
                }
            }
        }
    }
    fn loose_newer(dir: &Path, cache_time: std::time::SystemTime) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                if loose_newer(&path, cache_time) {
                    return true;
                }
            } else if path
                .extension()
                .map(|x| x.eq_ignore_ascii_case("ks"))
                .unwrap_or(false)
            {
                if let Ok(t) = entry.metadata().and_then(|m| m.modified()) {
                    if t > cache_time {
                        return true;
                    }
                }
            }
        }
        false
    }
    !loose_newer(root, cache_time)
}

/// True if a Ren'Py cache exists, matches the options, and is at least as
/// new as every `.rpa` archive and loose `.rpy`/`.rpyc` script under `game/`.
pub fn cache_fresh_renpy(cache: &Path, root: &Path, translate_plugins: bool) -> bool {
    let Ok(cache_time) = std::fs::metadata(cache).and_then(|m| m.modified()) else {
        return false;
    };
    let Ok(file) = std::fs::File::open(cache) else {
        return false;
    };
    let mut first = String::new();
    if BufReader::new(file).read_line(&mut first).unwrap_or(0) == 0 {
        return false;
    }
    match serde_json::from_str::<Header>(&first) {
        Ok(header)
            if header.version == CACHE_VERSION
                && header.plugins == translate_plugins
                && (header.engine.to_ascii_lowercase().contains("ren'py")
                    || header.engine.to_ascii_lowercase().contains("renpy")) => {}
        _ => return false,
    }
    fn loose_newer(dir: &Path, cache_time: std::time::SystemTime) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if path.is_dir() {
                if name.starts_with('.') || name == "cache" || name == "saves" {
                    continue;
                }
                if loose_newer(&path, cache_time) {
                    return true;
                }
            } else if [".rpa", ".rpy", ".rpyc", ".rpym", ".rpymc"]
                .iter()
                .any(|ext| name.ends_with(ext))
            {
                if let Ok(t) = entry.metadata().and_then(|m| m.modified()) {
                    if t > cache_time {
                        return true;
                    }
                }
            }
        }
        false
    }
    !loose_newer(&root.join("game"), cache_time)
}

/// Load a cache file written by [`save_cache`].
pub fn load_cache(cache: &Path) -> anyhow::Result<StringTable> {
    let file = std::fs::File::open(cache)?;
    let mut lines = BufReader::new(file).lines();

    let header_line = lines
        .next()
        .ok_or_else(|| anyhow::anyhow!("cache is empty"))??;
    let header: Header = serde_json::from_str(&header_line)?;

    let engine = header.engine.clone();
    let mut table = StringTable {
        game_name: header.game_name,
        engine: header.engine,
        language: header.language,
        encryption: header.encryption,
        strings: Vec::with_capacity(header.count),
    };
    for line in lines {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let mut s: GameString = serde_json::from_str(&line)?;
        // Keep-lists from older builds may have glued text into code tokens;
        // recompute them from the source so the guard never re-inserts names.
        s.keep = keep_tokens_for_key(&engine, &s.key, &s.source);
        table.strings.push(s);
    }
    cleanup_table(&mut table);
    Ok(table)
}

/// Merge translations (and original sources) from an older cache into a
/// freshly extracted table, matching by key. Keeps prior work when the
/// extractor gains coverage or the game files change.
pub fn merge_previous(table: &mut StringTable, previous: &StringTable) {
    use std::collections::HashMap;
    // Older protected-archive caches were extracted before the decryption
    // support and are full of ciphertext "strings". Ignore those previous
    // caches, but keep merging later caches that already record `encryption`.
    if table.encryption.is_some() && previous.encryption.is_none() {
        return;
    }
    let by_key: HashMap<&str, &GameString> = previous
        .strings
        .iter()
        .map(|s| (s.key.as_str(), s))
        .collect();
    // Plugin literal keys contain byte offsets, which shift when a script
    // is rewritten or edited. Fall back to (file, original text).
    let by_source: HashMap<(&str, &str), &GameString> = previous
        .strings
        .iter()
        .filter_map(|s| plugin_file(&s.key).map(|file| ((file, s.source.as_str()), s)))
        .collect();
    for s in &mut table.strings {
        let old = by_key.get(s.key.as_str()).copied().or_else(|| {
            let file = plugin_file(&s.key)?;
            by_source.get(&(file, s.source.as_str())).copied()
        });
        let Some(old) = old else {
            continue;
        };
        if !old.source.trim().is_empty() {
            s.source = old.source.clone();
            s.keep = keep_tokens_for_key(&table.engine, &s.key, &s.source);
        }
        if old.translation.is_some() {
            s.translation = old.translation.clone();
            if old.origin != crate::model::Origin::None {
                s.origin = old.origin;
            }
        }
    }
    // Preserve strings that were in the previous cache but did not reappear
    // in the fresh extraction. This happens when the game files were already
    // rewritten by Apply (translated lines are no longer Japanese) or when a
    // newer extractor drops a previously duplicated slot. Losing the cache
    // here used to erase every saved translation on a version bump.
    let mut present: std::collections::HashSet<String> = table
        .strings
        .iter()
        .map(|s| s.key.clone())
        .collect();
    for old in &previous.strings {
        if present.contains(&old.key) {
            continue;
        }
        if let Some((_, rest)) = old.key.split_once('#') {
            // Old duplicate whole-line slots for `[ptext ...]` tag lines are
            // now represented by their `text=` attribute slot instead.
            if !rest.contains(':') && old.source.trim_start().starts_with("[ptext") {
                continue;
            }
        }
        let mut restored = old.clone();
        restored.keep = keep_tokens_for_key(&table.engine, &restored.key, &restored.source);
        present.insert(restored.key.clone());
        table.strings.push(restored);
    }
}

