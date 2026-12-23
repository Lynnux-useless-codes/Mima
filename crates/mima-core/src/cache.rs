//! JSONL cache of extracted strings.
//!
//! Extracting a full RPG Maker game parses hundreds of `data/*.json` files.
//! After the first extraction we write the result to a `.jsonl` file — one
//! header line, then one `GameString` per line — and reuse it on later loads
//! as long as no game data file is newer than the cache.

use crate::model::{GameString, StringTable};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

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
    } else if lower.contains("kirikiri") {
        crate::kirikiri::keep_tokens(source)
    } else {
        crate::guard::rpgm_keep_tokens(key, source)
    }
}

/// Bumped whenever extraction gains coverage, so older caches that only
/// contain the previous string set are treated as stale.
// v14: Protected XP3 entries are decrypted on read.
const CACHE_VERSION: u32 = 14;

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

/// `js/plugins/Foo.js#123` -> `js/plugins/Foo.js`.
fn plugin_file(key: &str) -> Option<&str> {
    let (file, offset) = key.split_once('#')?;
    if file.starts_with("js/plugins/") && offset.chars().all(|c| c.is_ascii_digit()) {
        Some(file)
    } else {
        None
    }
}

/// Write the table as JSONL (header, then one string per line). Atomic via
/// a temp file + rename so a crash never leaves a half-written cache.
pub fn save_cache(cache: &Path, table: &StringTable, translate_plugins: bool) -> anyhow::Result<()> {
    if let Some(dir) = cache.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Keep the previous cache as a safety copy before replacing it.
    if cache.is_file() {
        let backup = cache.with_extension("jsonl.bak");
        let _ = std::fs::copy(cache, backup);
    }
    let tmp = cache.with_extension("jsonl.tmp");
    {
        let file = std::fs::File::create(&tmp)?;
        let mut w = BufWriter::new(file);

        let header = Header {
            version: CACHE_VERSION,
            game_name: table.game_name.clone(),
            engine: table.engine.clone(),
            language: table.language.clone(),
            count: table.strings.len(),
            plugins: translate_plugins,
            encryption: table.encryption.clone(),
        };
        writeln!(w, "{}", serde_json::to_string(&header)?)?;
        for s in &table.strings {
            serde_json::to_writer(&mut w, s)?;
            w.write_all(b"\n")?;
        }
        w.flush()?;
    }
    std::fs::rename(&tmp, cache)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gs(key: &str, source: &str, translation: Option<&str>) -> GameString {
        GameString {
            key: key.to_string(),
            source: source.to_string(),
            translation: translation.map(str::to_string),
            origin: crate::model::Origin::None,
            keep: Vec::new(),
            problems: Vec::new(),
        }
    }

    fn table(strings: Vec<GameString>) -> StringTable {
        StringTable {
            game_name: "g".into(),
            engine: "RPG Maker MV/MZ".into(),
            language: "en".into(),
            encryption: None,
            strings,
        }
    }

    #[test]
    fn merge_keeps_translations_and_original_sources() {
        let previous = table(vec![
            gs("Map001#e1/p0/i0", "こんにちは", Some("Hello")),
            gs("Map001#/events/1/name", "宿屋", None),
        ]);
        let mut fresh = table(vec![
            // Data on disk was already translated by the old build.
            gs("Map001#e1/p0/i0", "Hello", None),
            gs("Map001#/events/1/name", "Inn", None),
            // New coverage added by the current extractor.
            gs("Map001#/events/1/pages/0/list/3/parameters/0/1", "いいえ", None),
        ]);

        merge_previous(&mut fresh, &previous);

        assert_eq!(fresh.strings[0].source, "こんにちは");
        assert_eq!(fresh.strings[0].translation.as_deref(), Some("Hello"));
        assert_eq!(fresh.strings[1].source, "宿屋");
        assert!(fresh.strings[1].translation.is_none());
        assert_eq!(fresh.strings[2].source, "いいえ");
    }

    #[test]
    fn merge_matches_plugin_literals_by_source_when_offsets_shift() {
        let previous = table(vec![gs("js/plugins/UI.js#10", "はい", Some("Yes"))]);
        let mut fresh = table(vec![gs("js/plugins/UI.js#99", "はい", None)]);
        merge_previous(&mut fresh, &previous);
        assert_eq!(fresh.strings[0].translation.as_deref(), Some("Yes"));
    }

    #[test]
    fn merge_keeps_previous_strings_missing_from_fresh_extraction() {
        let previous = table(vec![
            gs("k_scenario.xp3/a.ks#L1", "こんにちは", Some("Hello")),
            gs("k_scenario.xp3/a.ks#L2", "さようなら", Some("Goodbye")),
        ]);
        let mut fresh = table(vec![gs("k_scenario.xp3/a.ks#L1", "こんにちは", None)]);
        merge_previous(&mut fresh, &previous);
        assert_eq!(fresh.strings.len(), 2);
        assert_eq!(fresh.strings[0].translation.as_deref(), Some("Hello"));
        assert_eq!(fresh.strings[1].key, "k_scenario.xp3/a.ks#L2");
        assert_eq!(fresh.strings[1].translation.as_deref(), Some("Goodbye"));
    }

    #[test]
    fn old_cache_version_is_stale() {
        let dir = std::env::temp_dir().join(format!(
            "mima-cache-version-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("strings.jsonl");
        std::fs::write(
            &cache,
            "{\"version\":1,\"game_name\":\"g\",\"engine\":\"e\",\"language\":\"en\",\"count\":0}\n",
        )
        .unwrap();
        assert!(!cache_fresh(&cache, &dir, false));

        std::fs::write(
            &cache,
            format!(
                "{{\"version\":{CACHE_VERSION},\"game_name\":\"g\",\"engine\":\"e\",\"language\":\"en\",\"count\":0}}\n"
            ),
        )
        .unwrap();
        assert!(cache_fresh(&cache, &dir, false));
        // Option toggled on: cache must be rebuilt.
        assert!(!cache_fresh(&cache, &dir, true));
    }

    #[test]
    fn plugin_option_is_written_to_header() {
        let dir = std::env::temp_dir().join(format!(
            "mima-cache-plugins-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("strings.jsonl");
        let mut t = table(vec![]);
        t.strings.push(gs("js/plugins/Foo.js#12", "はい", None));
        save_cache(&cache, &t, true).unwrap();
        assert!(cache_fresh(&cache, &dir, true));
        assert!(!cache_fresh(&cache, &dir, false));

        let loaded = load_cache(&cache).unwrap();
        assert_eq!(loaded.strings[0].key, "js/plugins/Foo.js#12");
    }

    #[test]
    fn cache_roundtrips_detected_encryption_and_ignores_old_gibberish() {
        let dir = std::env::temp_dir().join(format!(
            "mima-cache-encryption-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("strings.jsonl");
        let mut t = table(vec![]);
        t.engine = "KiriKiri".into();
        t.encryption = Some("Protected XP3".into());
        save_cache(&cache, &t, false).unwrap();
        let loaded = load_cache(&cache).unwrap();
        assert_eq!(loaded.encryption.as_deref(), Some("Protected XP3"));

        let previous = table(vec![gs("data.xp3/scenario/a.ks#L0", "ｺｺEｻｺ", None)]);
        let mut fresh = t.clone();
        merge_previous(&mut fresh, &previous);
        assert!(fresh.strings.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_recomputes_choice_and_template_keep_tokens() {
        let dir = std::env::temp_dir().join(format!(
            "mima-cache-keep-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("strings.jsonl");
        let mut t = table(vec![
            gs("Map001.json#e1/p0/c1", "技を教えてもらう<習得可:ドナ>", None),
            gs("js/plugins/Foo.js#12", "習得した${this._tab.name}スキルはありません", None),
        ]);
        save_cache(&cache, &t, true).unwrap();
        let loaded = load_cache(&cache).unwrap();
        assert!(loaded.strings[0].keep.iter().any(|k| k == "<習得可:ドナ>"));
        assert!(loaded.strings[1]
            .keep
            .iter()
            .any(|k| k == "${this._tab.name}"));
    }

    #[test]
    fn nested_plugin_change_invalidates_plugin_cache() {
        let dir = std::env::temp_dir().join(format!(
            "mima-cache-nested-plugin-{}",
            std::process::id()
        ));
        let data = dir.join("data");
        let nested = dir.join("js").join("plugins").join("option").join("GameOptions.js");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
        std::fs::write(&nested, "var a = 'はい';\n").unwrap();
        let cache = dir.join("strings.jsonl");
        save_cache(&cache, &table(vec![]), true).unwrap();
        assert!(cache_fresh(&cache, &data, true));
        std::thread::sleep(std::time::Duration::from_millis(25));
        std::fs::write(&nested, "var a = 'いいえ';\n").unwrap();
        assert!(!cache_fresh(&cache, &data, true));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
