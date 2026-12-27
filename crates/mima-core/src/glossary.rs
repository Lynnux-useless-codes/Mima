//! Per-project glossary: fixed source → target terms (character names,
//! locations, items) that must stay consistent across all translations.
//!
//! The on-disk format is intentionally compatible with XLibrary game packs:
//! `{ "format": ..., "version": ..., "entries": [ { "source", "target" } ] }`.
//! A bare array of entries is also accepted.

use std::path::Path;

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct GlossaryEntry {
    pub source: String,
    pub target: String,
    /// Character gender/pronouns note, e.g. "female", "male", "she/her".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gender: Option<String>,
    /// Character relations/roles, e.g. ["mother", "main character"].
    #[serde(
        default,
        alias = "relation",
        deserialize_with = "deserialize_relations",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub relations: Vec<String>,
    /// Free-form note shown to the translation model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

include!("glossary/01_metadata.rs");

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Glossary {
    #[serde(default = "default_format")]
    pub format: String,
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<GlossaryEntry>,
}

fn default_format() -> String {
    "mima-glossary".into()
}

fn default_version() -> u32 {
    1
}

impl Default for Glossary {
    fn default() -> Self {
        Self {
            format: default_format(),
            version: default_version(),
            entries: Vec::new(),
        }
    }
}

/// Load a glossary from our format, an XLibrary pack, or a bare array.
pub fn load_glossary(path: &Path) -> anyhow::Result<Glossary> {
    let text = std::fs::read_to_string(path)?;
    if let Ok(g) = serde_json::from_str::<Glossary>(&text) {
        return Ok(g);
    }
    if let Ok(entries) = serde_json::from_str::<Vec<GlossaryEntry>>(&text) {
        return Ok(Glossary {
            entries,
            ..Default::default()
        });
    }
    anyhow::bail!("unrecognized glossary format in {}", path.display())
}

/// Write the glossary as pretty JSON (atomic via temp file + rename).
pub fn save_glossary(path: &Path, glossary: &Glossary) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(glossary)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Entries whose source term appears in at least one of the given texts.
/// Only these are worth sending to the model for a given batch.
pub fn relevant_entries<'a>(
    glossary: &'a Glossary,
    texts: &[&str],
) -> Vec<&'a GlossaryEntry> {
    glossary
        .entries
        .iter()
        .filter(|e| {
            !e.source.is_empty()
                && !e.target.is_empty()
                && (e.has_metadata()
                    || texts.iter().any(|t| t.contains(e.source.as_str())))
        })
        .collect()
}

fn unwrap_pair<'a>(text: &'a str, open: char, close: char) -> Option<&'a str> {
    let text = text.trim();
    if !text.starts_with(open) || !text.ends_with(close) {
        return None;
    }
    let rest = &text[open.len_utf8()..];
    rest.strip_suffix(close)
}

fn wrapped_candidate(source: &str, term: &str, translation: &str) -> Option<String> {
    for (open, close) in [
        ('【', '】'),
        ('「', '」'),
        ('『', '』'),
        ('（', '）'),
        ('(', ')'),
        ('＜', '＞'),
    ] {
        let Some(inner) = unwrap_pair(source, open, close) else {
            continue;
        };
        if inner.trim() != term {
            continue;
        }
        let target = unwrap_pair(translation, open, close)
            .unwrap_or(translation)
            .trim();
        if !target.is_empty() {
            return Some(target.to_string());
        }
    }
    None
}

/// Update glossary targets from human-edited strings whose source matches a
/// glossary term exactly (or wrapped in brackets like `【田中さん】`). Machine
/// translations never overwrite curated glossary entries, so a stale target
/// can only be refreshed by an explicit human edit. Returns changed count.
pub fn sync_from_translations(
    glossary: &mut Glossary,
    strings: &[crate::model::GameString],
) -> usize {
    use crate::model::Origin;
    let mut changed = 0usize;
    for entry in &mut glossary.entries {
        let term = entry.source.trim();
        if term.is_empty() {
            continue;
        }
        let mut exact_preferred: Option<String> = None;
        let mut exact_legacy: Option<String> = None;
        let mut wrapped_preferred: Option<String> = None;
        let mut wrapped_legacy: Option<String> = None;
        for s in strings {
            let preferred = s.origin == Origin::Edited;
            let legacy = matches!(s.origin, Origin::None | Origin::Adopted);
            if !preferred && !legacy {
                continue;
            }
            let Some(translation) = s.translation.as_deref() else {
                continue;
            };
            let translation = translation.trim();
            if translation.is_empty() {
                continue;
            }
            let source = s.source.trim();
            if source == term {
                if preferred {
                    exact_preferred = Some(translation.to_string());
                } else {
                    exact_legacy = Some(translation.to_string());
                }
            } else if preferred && wrapped_preferred.is_none() {
                if let Some(candidate) = wrapped_candidate(source, term, translation) {
                    wrapped_preferred = Some(candidate);
                }
            } else if legacy && wrapped_legacy.is_none() {
                if let Some(candidate) = wrapped_candidate(source, term, translation) {
                    wrapped_legacy = Some(candidate);
                }
            }
        }
        let target = exact_preferred
            .or(exact_legacy)
            .or(wrapped_preferred)
            .or(wrapped_legacy);
        if let Some(target) = target {
            if target != entry.target {
                entry.target = target;
                changed += 1;
            }
        }
    }
    changed
}

/// Merge entries from `incoming` that don't exist yet (by source).
/// Returns how many were added.
pub fn merge(glossary: &mut Glossary, incoming: Vec<GlossaryEntry>) -> usize {
    let mut added = 0;
    for entry in incoming {
        if entry.source.is_empty()
            || glossary.entries.iter().any(|e| e.source == entry.source)
        {
            continue;
        }
        glossary.entries.push(entry);
        added += 1;
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{GameString, Origin};

    fn string(source: &str, translation: &str, origin: Origin) -> GameString {
        GameString {
            key: source.to_string(),
            source: source.to_string(),
            translation: Some(translation.to_string()),
            origin,
            keep: Vec::new(),
            problems: Vec::new(),
            speaker: None,
        }
    }

    #[test]
    fn sync_updates_only_from_edited_translations() {
        let mut glossary = Glossary {
            entries: vec![
                GlossaryEntry {
                    source: "田中さん".into(),
                    target: "Mr. Tanaka".into(),
                    ..Default::default()
                },
                GlossaryEntry {
                    source: "佐藤さん".into(),
                    target: "Mr. Sato".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let strings = vec![
            string("田中さん", "Ms. Tanaka", Origin::Edited),
            string("田中さん", "Mr. Tanaka", Origin::Machine),
            string("佐藤さん", "Mr. Sato", Origin::Machine),
            string("【佐藤さん】", "【Mr. Sato】", Origin::Edited),
        ];
        assert_eq!(sync_from_translations(&mut glossary, &strings), 1);
        assert_eq!(glossary.entries[0].target, "Ms. Tanaka");
        assert_eq!(glossary.entries[1].target, "Mr. Sato");
    }

    #[test]
    fn sync_recovers_legacy_none_origin_translations_but_not_machine() {
        let mut glossary = Glossary {
            entries: vec![
                GlossaryEntry {
                    source: "田中さん".into(),
                    target: "Mr. Tanaka".into(),
                    ..Default::default()
                },
                GlossaryEntry {
                    source: "佐藤さん".into(),
                    target: "Mr. Sato".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let strings = vec![
            string("田中さん", "Ms. Tanaka", Origin::None),
            string("佐藤さん", "Mr. Sato", Origin::Machine),
        ];
        assert_eq!(sync_from_translations(&mut glossary, &strings), 1);
        assert_eq!(glossary.entries[0].target, "Ms. Tanaka");
        assert_eq!(glossary.entries[1].target, "Mr. Sato");
    }

    #[test]
    fn metadata_roundtrips_and_formats_prompt_lines() {
        let json = r#"{
            "format": "mima-glossary",
            "entries": [
                {"source": "絢音", "target": "Ayane", "gender": "female", "relation": "love interest, main heroine", "note": "speaks softly"},
                {"source": "祐亮", "target": "Yusuke", "gender": "male", "relations": ["teacher", "narrator"]}
            ]
        }"#;
        let glossary: Glossary = serde_json::from_str(json).unwrap();
        assert_eq!(glossary.entries[0].relations, vec!["love interest", "main heroine"]);
        assert_eq!(glossary.entries[1].relations, vec!["teacher", "narrator"]);
        assert_eq!(
            glossary.entries[0].prompt_line(),
            "- 絢音 → Ayane (gender: female; relations: love interest, main heroine; note: speaks softly)\n"
        );
        assert_eq!(
            glossary.entries[1].metadata_summary(),
            "gender: male; relations: teacher, narrator"
        );
        let back = serde_json::to_string(&glossary).unwrap();
        assert!(back.contains("\"relations\":[\"teacher\",\"narrator\"]"));
        // Plain source→target entries serialize without metadata fields.
        let plain = GlossaryEntry {
            source: "部屋".into(),
            target: "Room".into(),
            ..Default::default()
        };
        assert!(!plain.has_metadata());
        assert!(!serde_json::to_string(&plain).unwrap().contains("gender"));
        // Metadata entries stay visible even when their name is not in this batch.
        let g = Glossary { entries: glossary.entries.clone(), ..Default::default() };
        let rel = relevant_entries(&g, &["unrelated line"]);
        assert_eq!(rel.len(), 2);
    }

    #[test]
    fn sync_unwraps_bracketed_name_edits() {
        let mut glossary = Glossary {
            entries: vec![GlossaryEntry {
                source: "田中さん".into(),
                target: "Mr. Tanaka".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let strings = vec![string("【田中さん】", "【Ms. Tanaka】", Origin::Edited)];
        assert_eq!(sync_from_translations(&mut glossary, &strings), 1);
        assert_eq!(glossary.entries[0].target, "Ms. Tanaka");
    }
}
