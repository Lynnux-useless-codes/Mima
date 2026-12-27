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
            speaker: None,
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
    fn merge_preserves_edited_origin() {
        let mut old = gs("Map001#e1/p0/i0", "こんにちは", Some("Hello"));
        old.origin = crate::model::Origin::Edited;
        let previous = table(vec![old]);
        let mut fresh = table(vec![gs("Map001#e1/p0/i0", "こんにちは", None)]);
        merge_previous(&mut fresh, &previous);
        assert_eq!(fresh.strings[0].translation.as_deref(), Some("Hello"));
        assert_eq!(fresh.strings[0].origin, crate::model::Origin::Edited);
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
        let t = table(vec![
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
