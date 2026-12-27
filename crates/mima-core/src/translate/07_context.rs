use crate::model::{GameString, StringTable};
use std::collections::HashSet;

const MAX_CONTEXT_CHARS: usize = 160;

fn file_part(key: &str) -> &str {
    key.split('#').next().unwrap_or(key)
}

fn clip_context(text: &str) -> String {
    let flat: String = text
        .chars()
        .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
        .collect();
    let trimmed = flat.trim();
    if trimmed.chars().count() <= MAX_CONTEXT_CHARS {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(MAX_CONTEXT_CHARS).collect();
    out.push('…');
    out
}

fn format_context_line(string: &GameString) -> String {
    let text = clip_context(&string.source);
    match string
        .speaker
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(speaker) => format!("{speaker}: {text}"),
        None => text,
    }
}

/// Build batch items for `indices` in `table`, attaching speaker metadata and
/// one neighboring source line before/after within the same file. This works
/// for every engine without engine-specific parsing; extractors can fill
/// `GameString.speaker` when they know it (for example Artemis `.ast` lines).
pub fn translate_items_for_indices(
    table: &StringTable,
    indices: &[usize],
) -> Vec<TranslateItem> {
    let mut items = Vec::with_capacity(indices.len());
    for &index in indices {
        let Some(string) = table.strings.get(index) else {
            continue;
        };
        if string.source.trim().is_empty() {
            continue;
        }
        let file = file_part(&string.key);
        let mut before = Vec::new();
        if index > 0 {
            let prev = &table.strings[index - 1];
            if file_part(&prev.key) == file && !prev.source.trim().is_empty() {
                before.push(format_context_line(prev));
            }
        }
        let mut after = Vec::new();
        if let Some(next) = table.strings.get(index + 1) {
            if file_part(&next.key) == file && !next.source.trim().is_empty() {
                after.push(format_context_line(next));
            }
        }
        items.push(TranslateItem {
            id: index.to_string(),
            text: string.source.clone(),
            keep: string.keep.clone(),
            fix: string.problems.clone(),
            speaker: string
                .speaker
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            before,
            after,
            group: Some(file.to_string()),
        });
    }
    items
}

/// Collect distinct speaker display names from extracted dialogue strings,
/// in first-seen order.
pub fn collect_speakers(table: &StringTable) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for string in &table.strings {
        if let Some(speaker) = string
            .speaker
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if seen.insert(speaker.to_string()) {
                out.push(speaker.to_string());
            }
        }
    }
    out
}

/// Lightweight source-only context for non-table translation (e.g. image
/// regions); neighbors are optional.
pub fn context_only_item(
    id: String,
    text: String,
    keep: Vec<String>,
    fix: Vec<String>,
) -> TranslateItem {
    TranslateItem {
        id,
        text,
        keep,
        fix,
        ..Default::default()
    }
}

#[cfg(test)]
mod context_tests {
    use super::*;

    fn game_string(key: &str, source: &str, speaker: Option<&str>) -> GameString {
        GameString {
            key: key.into(),
            source: source.into(),
            translation: None,
            origin: crate::model::Origin::None,
            keep: Vec::new(),
            problems: Vec::new(),
            speaker: speaker.map(str::to_string),
        }
    }

    #[test]
    fn attaches_speaker_and_same_file_neighbors() {
        let table = StringTable {
            strings: vec![
                game_string("script/a.ast#s:1", "前のセリフ", Some("絢音")),
                game_string("script/a.ast#s:2", "「元気？」", Some("祐亮")),
                game_string("script/a.ast#s:3", "次のセリフ", Some("絢音")),
                game_string("script/b.ast#s:1", "別ファイル", None),
            ],
            ..Default::default()
        };
        let items = translate_items_for_indices(&table, &[1, 2, 3]);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].speaker.as_deref(), Some("祐亮"));
        assert_eq!(items[0].before, vec!["絢音: 前のセリフ"]);
        assert_eq!(items[0].after, vec!["絢音: 次のセリフ"]);
        // No neighbor leaks across file boundaries.
        assert_eq!(items[1].speaker.as_deref(), Some("絢音"));
        assert_eq!(items[1].before, vec!["祐亮: 「元気？」"]);
        assert!(items[1].after.is_empty());
        assert_eq!(items[2].speaker, None);
        assert!(items[2].before.is_empty());
        assert!(items[2].after.is_empty());
        // Context is serialized for the provider, and omitted when empty.
        let json = serde_json::to_string(&items[0]).unwrap();
        assert!(json.contains("\"speaker\":\"祐亮\""));
        assert!(json.contains("\"before\":[\"絢音: 前のセリフ\"]"));
        let plain = context_only_item("0".into(), "Text".into(), Vec::new(), Vec::new());
        let plain_json = serde_json::to_string(&plain).unwrap();
        assert!(!plain_json.contains("speaker"));
        assert!(!plain_json.contains("before"));
        assert!(!plain_json.contains("after"));
    }

    #[test]
    fn truncates_long_context_lines() {
        let long = "あ".repeat(400);
        let table = StringTable {
            strings: vec![
                game_string("a.ks#L1", &long, None),
                game_string("a.ks#L2", "short", None),
            ],
            ..Default::default()
        };
        let items = translate_items_for_indices(&table, &[1]);
        assert_eq!(items[0].before[0].chars().count(), MAX_CONTEXT_CHARS + 1);
        assert!(items[0].before[0].ends_with('…'));
    }
}
