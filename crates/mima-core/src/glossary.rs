//! Per-project glossary: fixed source → target terms (character names,
//! locations, items) that must stay consistent across all translations.
//!
//! The on-disk format is intentionally compatible with XLibrary game packs:
//! `{ "format": ..., "version": ..., "entries": [ { "source", "target" } ] }`.
//! A bare array of entries is also accepted.

use std::path::Path;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GlossaryEntry {
    pub source: String,
    pub target: String,
}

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
                && texts.iter().any(|t| t.contains(e.source.as_str()))
        })
        .collect()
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
