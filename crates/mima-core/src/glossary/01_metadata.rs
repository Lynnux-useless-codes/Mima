use serde::Deserialize;

fn deserialize_relations<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    let value = Option::<OneOrMany>::deserialize(deserializer)?;
    let items = match value {
        None => Vec::new(),
        Some(OneOrMany::One(raw)) => raw
            .split(',')
            .map(|s| s.trim().to_string())
            .collect::<Vec<_>>(),
        Some(OneOrMany::Many(items)) => items
            .into_iter()
            .map(|s| s.trim().to_string())
            .collect::<Vec<_>>(),
    };
    Ok(items.into_iter().filter(|s| !s.is_empty()).collect())
}

impl GlossaryEntry {
    pub fn has_metadata(&self) -> bool {
        self.gender
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
            || self.relations.iter().any(|r| !r.trim().is_empty())
            || self
                .note
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
    }

    /// Compact human-readable metadata, e.g. `gender: female; relations: mother`.
    pub fn metadata_summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(gender) = self
            .gender
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("gender: {gender}"));
        }
        let relations: Vec<&str> = self
            .relations
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if !relations.is_empty() {
            parts.push(format!("relations: {}", relations.join(", ")));
        }
        if let Some(note) = self
            .note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(format!("note: {note}"));
        }
        parts.join("; ")
    }

    /// One line for the model prompt, including any character metadata.
    pub fn prompt_line(&self) -> String {
        let summary = self.metadata_summary();
        if summary.is_empty() {
            format!("- {} → {}\n", self.source.trim(), self.target.trim())
        } else {
            format!(
                "- {} → {} ({})\n",
                self.source.trim(),
                self.target.trim(),
                summary
            )
        }
    }
}
