fn encode_request_markup(
    items: &mut [TranslateItem],
) -> std::collections::HashMap<String, Vec<(String, String)>> {
    let mut maps = std::collections::HashMap::new();
    for item in items {
        let (encoded, chunks) = crate::guard::encode_colon_markup(&item.text);
        if !chunks.is_empty() {
            item.text = encoded;
            for (token, _) in &chunks {
                item.keep.push(token.clone());
            }
            maps.insert(item.id.clone(), chunks);
        }
    }
    maps
}

fn restore_response_markup(
    chunk: &[TranslateItem],
    translations: &mut std::collections::HashMap<String, String>,
    maps: &std::collections::HashMap<String, Vec<(String, String)>>,
) {
    for item in chunk {
        if let Some(tr) = translations.get_mut(&item.id) {
            if let Some(mapping) = maps.get(&item.id) {
                *tr = crate::guard::restore_colon_markup(tr, mapping);
            }
        }
    }
}

fn with_markup_note(
    system: &str,
    maps: &std::collections::HashMap<String, Vec<(String, String)>>,
) -> String {
    if maps.is_empty() {
        return system.to_string();
    }
    format!(
        "{system}\n\nGame markup markers like ⟦MIMA_TAG_0⟧ are placeholders. Keep every marker exactly as written, in its original order and position; never translate, remove, split or duplicate them. If an item has only markers and whitespace, return it unchanged."
    )
}

#[cfg(test)]
mod colon_markup_translate_tests {
    use super::*;

    #[test]
    fn request_items_replace_markup_and_restore_response() {
        let mut items = vec![TranslateItem {
            id: "0".into(),
            text: ":::anomaly_text:::間::::end_anomaly::::::anomaly_description::\n:メールの本文中に不自然な間や改行が含まれている。:::".into(),
            ..Default::default()
        }];
        let maps = encode_request_markup(&mut items);
        assert!(items[0].text.contains("⟦MIMA_TAG_0⟧"));
        assert!(!items[0].text.contains(":::"));
        assert!(items[0]
            .keep
            .iter()
            .any(|k| k == "⟦MIMA_TAG_0⟧"));
        let mut responses = std::collections::HashMap::from([(
            "0".to_string(),
            "⟦MIMA_TAG_0⟧Pause⟦MIMA_TAG_1⟧\\n:There are unnatural pauses.⟦MIMA_TAG_2⟧".to_string(),
        )]);
        // Replace the escaped newline with the real newline the model returns.
        let v = responses.get_mut("0").unwrap();
        *v = v.replace("\\n", "\n");
        restore_response_markup(&items, &mut responses, &maps);
        let out = &responses["0"];
        assert!(out.contains("::::end_anomaly::::::anomaly_description::\n:"));
        assert!(!out.contains("MIMA_TAG"));
    }
}
