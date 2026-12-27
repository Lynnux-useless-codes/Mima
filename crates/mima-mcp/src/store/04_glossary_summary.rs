pub fn glossary_summary(project: &ProjectEntry) -> Value {
    let Some(path) = prepare_glossary_path(project) else {
        return json!({"available": false});
    };
    if !path.is_file() {
        return json!({"available": false, "path": path});
    }
    match mima_core::glossary::load_glossary(&path) {
        Ok(g) => json!({
            "available": true,
            "path": path,
            "entries": g.entries.len(),
        }),
        Err(e) => json!({
            "available": true,
            "path": path,
            "error": e.to_string(),
        }),
    }
}

pub fn load_glossary(project: &ProjectEntry) -> Result<mima_core::Glossary, String> {
    let path = prepare_glossary_path(project).ok_or_else(|| {
        format!(
            "project \"{}\" has no id or game path; cannot locate its glossary",
            project.name
        )
    })?;
    let mut glossary = if path.is_file() {
        mima_core::glossary::load_glossary(&path)
            .map_err(|e| format!("failed to read {}: {e}", path.display()))?
    } else {
        mima_core::Glossary::default()
    };
    // Reflect human-edited exact-source translations even before the UI has
    // written a refreshed glossary.json (read-only in-memory sync).
    if let Ok(loaded) = load_table(project) {
        mima_core::glossary::sync_from_translations(
            &mut glossary,
            &loaded.table.strings,
        );
    }
    Ok(glossary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_rounds_to_one_decimal() {
        assert_eq!(percent(0, 0), 0.0);
        assert_eq!(percent(0, 10), 0.0);
        assert_eq!(percent(1, 3), 33.3);
        assert_eq!(percent(3, 3), 100.0);
    }

    #[test]
    fn file_of_stops_at_hash() {
        assert_eq!(file_of("Map001.json#e1/p0/i2"), "Map001.json");
        assert_eq!(file_of("bookshelf/lore.txt#L3"), "bookshelf/lore.txt");
        assert_eq!(file_of("System.json"), "System.json");
    }

    fn table(keys: &[&str]) -> StringTable {
        StringTable {
            strings: keys
                .iter()
                .map(|key| GameString {
                    key: (*key).to_string(),
                    source: "source".into(),
                    translation: None,
                    origin: Origin::None,
                    keep: Vec::new(),
                    problems: Vec::new(),
                    speaker: None,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn resolve_file_exact_ci_and_suffix() {
        let t = table(&["Map001.json#a", "Map011.json#a", "bookshelf/lore.txt#L1"]);
        assert_eq!(resolve_file(&t, "Map001.json").unwrap(), "Map001.json");
        assert_eq!(resolve_file(&t, "map001.json").unwrap(), "Map001.json");
        assert_eq!(
            resolve_file(&t, "bookshelf/lore.txt").unwrap(),
            "bookshelf/lore.txt"
        );
        assert!(resolve_file(&t, "1.json").is_err(), "suffix must be unique");
        assert!(resolve_file(&t, "missing.json").is_err());
    }
}
