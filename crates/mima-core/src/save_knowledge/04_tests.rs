#[cfg(test)]
mod tests {
    use super::*;
    use crate::savefile::load_save_text;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-save-knowledge-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn knowledge_jsonl_roundtrips_and_preserves_notes() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("saves.jsonl");
        let mut map = BTreeMap::new();
        map.insert(
            "user.gold".to_string(),
            SaveFieldKnowledge {
                key: "user.gold".into(),
                note: "gold ore, not currency".into(),
                meanings: vec![SaveMeaning {
                    label: "Gold ore count".into(),
                    confidence: "possible".into(),
                    evidence: vec!["inventory[].gold".into()],
                    reasoning: "Found in inventory context".into(),
                }],
                unclear_reason: String::new(),
                explained_at: Some(123),
                model: "test".into(),
                stale: true,
            },
        );
        save_save_knowledge(&path, &map).unwrap();
        let back = load_save_knowledge(&path).unwrap();
        assert_eq!(back, map);
        assert!(load_save_knowledge(&dir.join("missing.jsonl"))
            .unwrap()
            .is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn template_path_collapses_array_indices() {
        let path = vec![
            SaveKey::Key("missions".into()),
            SaveKey::Index(3),
            SaveKey::Key("objectives".into()),
            SaveKey::Index(0),
            SaveKey::Key("gold".into()),
        ];
        assert_eq!(template_path(&path), "missions[].objectives[].gold");
        let scalar_arr = vec![SaveKey::Key("tags".into()), SaveKey::Index(2)];
        assert_eq!(template_path(&scalar_arr), "tags[]");
    }

    #[test]
    fn facts_and_context_include_siblings_and_array_structure() {
        let text = r#"{
            "user": {"name": "Lynn", "gold": 500, "inventory": [{"gold": 2, "name": "Gold Ore"}]},
            "missions": [{"id": 1, "done": true}, {"id": 2, "done": false}]
        }"#;
        let loaded = load_save_text(text).unwrap();
        let facts = save_field_facts(&loaded, "user.gold").unwrap();
        assert_eq!(facts.type_label, "int");
        assert_eq!(facts.count, 1);
        assert!(facts.context.contains("parent=user"));
        assert!(facts.context.contains("inventory=array[1]"));
        assert!(facts.context.contains("Gold Ore"));
        let all = all_save_field_facts(&loaded);
        let mission_done = all.iter().find(|f| f.key == "missions[].done").unwrap();
        assert_eq!(mission_done.count, 2);
        assert_eq!(mission_done.examples, vec!["true", "false"]);
    }

    #[test]
    fn related_facts_pull_in_inventory_from_other_save() {
        let dir = temp_dir("related");
        let main = dir.join("main.sav");
        let player = dir.join("player.sav");
        std::fs::write(&main, r#"{"user":{"gold":500}}"#).unwrap();
        std::fs::write(
            &player,
            r#"{"player":{"inventory":[{"gold":2,"name":"Gold Ore","qty":1}]}}"#,
        )
        .unwrap();
        let prompts = debug_prompts(&main, &[player]).unwrap();
        assert_eq!(prompts.len(), 1);
        assert!(prompts[0].contains("user.gold"));
        assert!(prompts[0].contains("player.inventory[].gold"));
        assert!(prompts[0].contains("Gold Ore"));
        assert!(prompts[0].chars().count() <= 7000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_ungrounded_evidence_and_normalizes_confidence() {
        let req = vec!["user.gold".to_string()];
        let ground = "field facts: user.gold int 500; parent user; siblings: gold=500, inventory=array[1]";
        let content = r#"{"fields":[{"key":"user.gold","meanings":[
            {"label":"Gold ore count","confidence":"high","evidence":["inventory=array[1]"],"reasoning":"near inventory"},
            {"label":"Currency","confidence":"maybe","evidence":["wallet.total"],"reasoning":"invented"},
            {"label":"Unsupported","confidence":"likely","evidence":["totally made up phrase"],"reasoning":""}
        ],"unclear_reason":""}]}"#;
        let parsed = parse_explain_response(content, &req, ground).unwrap();
        let (meanings, _) = parsed.get("user.gold").unwrap();
        assert_eq!(meanings.len(), 1);
        assert_eq!(meanings[0].label, "Gold ore count");
        assert_eq!(meanings[0].confidence, "likely");
        assert_eq!(meanings[0].evidence, vec!["inventory=array[1]"]);
    }

    #[test]
    fn prompt_stays_bounded_for_large_save() {
        let dir = temp_dir("bounded");
        let file = dir.join("big.sav");
        let mut missions = Vec::new();
        for i in 0..500 {
            missions.push(json!({"id": i, "done": i % 2 == 0, "name": format!("Mission {i}")}));
        }
        let text = serde_json::to_string(&json!({"missions": missions})).unwrap();
        std::fs::write(&file, text).unwrap();
        let prompts = debug_prompts(&file, &[]).unwrap();
        assert_eq!(prompts.len(), 1);
        assert!(prompts[0].chars().count() <= 7000);
        assert!(prompts[0].contains("missions[].id"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
