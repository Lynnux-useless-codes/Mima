/// Repair cached colon markup and drop duplicate rows produced by extracting
/// an already-applied (translated) game.
pub fn cleanup_table(table: &mut StringTable) {
    for s in &mut table.strings {
        if let Some(tr) = s.translation.as_deref() {
            if !tr.trim().is_empty() {
                if let Some(fixed) = crate::guard::repair_colon_markup(&s.source, tr) {
                    s.translation = Some(fixed);
                }
            }
        }
    }
    fn norm(text: &str) -> String {
        text.chars().filter(|c| !c.is_whitespace()).collect()
    }
    let mut translated_sources: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for s in &table.strings {
        if let Some(tr) = s.translation.as_deref() {
            if !tr.trim().is_empty() {
                translated_sources
                    .entry(norm(tr))
                    .or_insert_with(|| s.key.clone());
            }
        }
    }
    if translated_sources.is_empty() {
        return;
    }
    table.strings.retain(|s| {
        let has_translation = s
            .translation
            .as_deref()
            .map(|t| !t.trim().is_empty())
            .unwrap_or(false);
        if has_translation {
            return true;
        }
        match translated_sources.get(&norm(&s.source)) {
            Some(owner) => owner == &s.key,
            None => true,
        }
    });
}

#[cfg(test)]
mod cleanup_tests {
    use super::*;
    use crate::model::{GameString, Origin};

    fn gs(key: &str, source: &str, translation: Option<&str>) -> GameString {
        GameString {
            key: key.into(),
            source: source.into(),
            translation: translation.map(str::to_string),
            origin: if translation.is_some() {
                Origin::Machine
            } else {
                Origin::None
            },
            keep: Vec::new(),
            problems: Vec::new(),
            speaker: None,
        }
    }

    #[test]
    fn drops_re_extracted_applied_duplicates() {
        let mut table = StringTable {
            strings: vec![
                gs("CommonEvents.json#e1/p0/i1", "こんにちは", Some("Hello")),
                gs("CommonEvents.json#e1/p0/i2", "Hello", None),
                gs("CommonEvents.json#e1/p0/i3", "さようなら", None),
            ],
            ..Default::default()
        };
        cleanup_table(&mut table);
        let keys: Vec<&str> = table.strings.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys, vec!["CommonEvents.json#e1/p0/i1", "CommonEvents.json#e1/p0/i3"]);
    }

    #[test]
    fn repairs_mangled_colon_markup_in_cached_translation() {
        let mut table = StringTable {
            strings: vec![gs(
                "CommonEvents.json#e117/p0/i116",
                ":::anomaly_text:::間::::end_anomaly::::::anomaly_description::\n:メールの本文中に不自然な間や改行が含まれている。:::",
                Some(":::anomaly_text:::Pause::::end_anomaly::::::anomaly_description::\n:There are unnatural pauses and line breaks within the body of the email.:::"),
            )],
            ..Default::default()
        };
        cleanup_table(&mut table);
        assert!(table.strings[0]
            .translation
            .as_deref()
            .unwrap()
            .contains("::::end_anomaly::::::anomaly_description::\n:There"));
    }
}
