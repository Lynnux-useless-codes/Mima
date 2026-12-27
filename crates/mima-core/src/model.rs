//! The strings model: what an adapter extracts, what the pipeline
//! translates, what the UI shows.

use serde::{Deserialize, Serialize};

/// One translatable string extracted from a game.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameString {
    /// Stable key within the game, e.g. "www/data/Map001.json#e3/p0/7".
    pub key: String,
    /// Original (source-language) text, control codes included.
    pub source: String,
    /// Translation, once known.
    pub translation: Option<String>,
    /// How the translation came to be.
    pub origin: Origin,
    /// Control codes that must survive translation with identical counts.
    pub keep: Vec<String>,
    /// Problem flags for the UI (control-codes, empty, refusal, too-long).
    pub problems: Vec<String>,
    /// Speaker display name for dialogue lines when the extractor knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}

/// Where a translation came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Not translated yet.
    None,
    /// Model translation.
    Machine,
    /// Human edit via the UI; protected from re-runs.
    Edited,
    /// Adopted from an existing translation pack.
    Adopted,
}

/// All strings of one game, in stable order.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StringTable {
    pub game_name: String,
    pub engine: String,
    pub language: String,
    /// Detected on-disk archive protection, e.g. `Protected XP3`.
    /// `None` for unencrypted games.
    #[serde(default)]
    pub encryption: Option<String>,
    pub strings: Vec<GameString>,
}

impl StringTable {
    pub fn untranslated(&self) -> impl Iterator<Item = &GameString> {
        self.strings
            .iter()
            .filter(|s| s.translation.as_deref().unwrap_or("").is_empty())
    }
}
