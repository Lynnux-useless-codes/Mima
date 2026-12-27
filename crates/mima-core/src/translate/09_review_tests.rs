#[cfg(test)]
mod pronoun_review_tests {
    use super::*;
    use crate::glossary::GlossaryEntry;
    use crate::model::{GameString, Origin, StringTable};

    fn entry(source: &str, target: &str, gender: Option<&str>) -> GlossaryEntry {
        GlossaryEntry {
            source: source.into(),
            target: target.into(),
            gender: gender.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn flags_explicit_pronoun_and_person_swaps() {
        assert!(pronoun_suspect("彼女は来た", "He came.", None, &[]).is_some());
        assert!(pronoun_suspect("彼女は来た", "She came.", None, &[]).is_none());
        assert!(pronoun_suspect("彼は来た", "She came.", None, &[]).is_some());
        assert!(pronoun_suspect("あなたは来た", "I came.", None, &[]).is_some());
        assert!(pronoun_suspect("私は行く", "You go.", None, &[]).is_some());
        assert!(pronoun_suspect("行く", "I go.", None, &[]).is_none());
    }

    #[test]
    fn flags_glossary_gender_drift_only_for_mentioned_names() {
        let glossary = vec![entry("絢音", "Ayane", Some("female"))];
        assert!(pronoun_suspect("絢音は来た", "He came.", None, &glossary).is_some());
        assert!(pronoun_suspect("絢音は来た", "She came.", None, &glossary).is_none());
        assert!(pronoun_suspect("誰かが来た", "He came.", None, &glossary).is_none());
    }

    #[test]
    fn builds_review_items_with_context_and_issue() {
        let table = StringTable {
            strings: vec![
                GameString {
                    key: "a.ast#s:1".into(),
                    source: "彼女は来た".into(),
                    translation: Some("He came.".into()),
                    origin: Origin::Machine,
                    keep: Vec::new(),
                    problems: Vec::new(),
                    speaker: Some("絢音".into()),
                },
                GameString {
                    key: "a.ast#s:2".into(),
                    source: "次".into(),
                    translation: Some("Next".into()),
                    origin: Origin::Machine,
                    keep: Vec::new(),
                    problems: Vec::new(),
                    speaker: None,
                },
            ],
            ..Default::default()
        };
        let items = pronoun_review_items_for_indices(&table, &[0], &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].speaker.as_deref(), Some("絢音"));
        assert_eq!(items[0].after, vec!["次"]);
        assert!(items[0].issue.as_deref().unwrap().contains("pronoun drift"));
    }

    #[test]
    fn batching_prefers_scene_boundaries_when_reasonable() {
        let item = |group: Option<&str>| TranslateItem {
            group: group.map(str::to_string),
            ..Default::default()
        };
        // Group boundary at index 4 falls in the second half of a size-6 batch,
        // so the first batch stops there instead of crossing scenes.
        let items = vec![
            item(Some("a")),
            item(Some("a")),
            item(Some("a")),
            item(Some("a")),
            item(Some("b")),
            item(Some("b")),
        ];
        assert_eq!(batch_ranges(&items, 6), vec![(0, 4), (4, 6)]);
        // A boundary at the very start is ignored to avoid tiny batches.
        let items = vec![
            item(Some("a")),
            item(Some("b")),
            item(Some("b")),
            item(Some("b")),
            item(Some("b")),
            item(Some("b")),
        ];
        assert_eq!(batch_ranges(&items, 6), vec![(0, 6)]);
        let no_groups = vec![item(None), item(None), item(None)];
        assert_eq!(batch_ranges(&no_groups, 2), vec![(0, 2), (2, 3)]);
    }
}
