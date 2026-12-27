#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "mima-extract-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn write_data(root: &Path, name: &str, value: &Value) {
        let data = root.join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join(name), serde_json::to_vec_pretty(value).unwrap()).unwrap();
    }

    #[test]
    fn plugin_literals_are_opt_in() {
        let root = temp_root("plugin-literals");
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::create_dir_all(root.join("js").join("plugins")).unwrap();
        std::fs::write(
            root.join("js").join("plugins").join("UI.js"),
            "// \"コメント\"\nvar a = \"はい\";\nvar b = `テンプレート`;\nvar c = \"img/pic.png\";\nvar d = 'いいえ';\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("js").join("plugins").join("option")).unwrap();
        std::fs::write(
            root.join("js").join("plugins").join("option").join("GameOptions.js"),
            "this.addCommand('タイトルへ', 'goto_title');\nthis.addCommand('やめる', 'close_options');\nconst msg = `習得した${this._tab.name}スキルはありません`;\n",
        )
        .unwrap();

        let off = extract_rpgm(&root).unwrap();
        assert!(!off.strings.iter().any(|s| s.key.starts_with("js/plugins/")));

        let on = extract_rpgm_opts(
            &root,
            ExtractOptions {
                translate_plugins: true,
                ..Default::default()
            },
        )
        .unwrap();
        let keys: Vec<&str> = on
            .strings
            .iter()
            .filter(|s| s.key.starts_with("js/plugins/"))
            .map(|s| s.key.as_str())
            .collect();
        assert_eq!(keys.len(), 6);
        assert!(keys.iter().any(|k| k.starts_with("js/plugins/UI.js#")));
        assert!(keys
            .iter()
            .any(|k| k.starts_with("js/plugins/option/GameOptions.js#")));
        let sources: Vec<&str> = on.strings.iter().map(|s| s.source.as_str()).collect();
        assert!(sources.contains(&"はい"));
        assert!(sources.contains(&"いいえ"));
        assert!(sources.contains(&"テンプレート"));
        assert!(sources.contains(&"タイトルへ"));
        assert!(sources.contains(&"やめる"));
        let template_source = "習得した${this._tab.name}スキルはありません";
        assert!(sources.contains(&template_source));
        let template_string = on
            .strings
            .iter()
            .find(|s| s.source == template_source)
            .unwrap();
        assert!(template_string
            .keep
            .contains(&"${this._tab.name}".to_string()));
        assert!(!sources.iter().any(|s| s.contains("コメント")));
        assert!(!sources.iter().any(|s| s.contains("img/pic.png")));
    }

    #[test]
    fn choice_markup_is_kept_as_protected_tokens() {
        let root = temp_root("choice-markup");
        write_data(
            &root,
            "Map001.json",
            &serde_json::json!({
                "events": [
                    null,
                    {
                        "id": 1,
                        "pages": [{
                            "list": [
                                {"code": 102, "parameters": [["技を教えてもらう<習得可:ドナ>", "ナデーロ<NEW:ドナ:ナデーロ> if(s[451])"], 0, 0, 2, 0]},
                                {"code": 402, "parameters": [0, "技を教えてもらう<習得可:ドナ>"]},
                                {"code": 402, "parameters": [1, "ナデーロ<NEW:ドナ:ナデーロ> if(s[451])"]}
                            ]
                        }]
                    }
                ]
            }),
        );
        let table = extract_rpgm(&root).unwrap();
        let first = table
            .strings
            .iter()
            .find(|s| s.key == "Map001.json#e1/p0/c1")
            .unwrap();
        assert!(first.keep.iter().any(|k| k == "<習得可:ドナ>"));
        let second = table
            .strings
            .iter()
            .find(|s| s.key == "Map001.json#e1/p0/c2")
            .unwrap();
        assert!(second.keep.iter().any(|k| k == "<NEW:ドナ:ナデーロ>"));
        assert!(second.keep.iter().any(|k| k == "if(s[451])"));
    }

    #[test]
    fn choice_text_falls_back_to_102_array() {
        let list = vec![
            serde_json::json!({"code": 102, "parameters": [["はい", "いいえ"], 0, 0, 2, 0]}),
            serde_json::json!({"code": 402, "parameters": [1]}),
        ];
        assert_eq!(choice_text(&list, 1, &list[1]).as_deref(), Some("いいえ"));
    }

    #[test]
    fn harvests_names_and_unknown_fields_once() {
        let root = temp_root("generic");
        write_data(
            &root,
            "Map001.json",
            &serde_json::json!({
                "displayName": "街",
                "events": [
                    null,
                    {
                        "id": 1,
                        "name": "宿屋の主人",
                        "note": "<メモ:翻訳しない>",
                        "pages": [{
                            "image": {"characterName": "アクター1", "direction": 2},
                            "list": [
                                {"code": 101, "parameters": ["", 0, 0, 2, "店主"]},
                                {"code": 401, "parameters": ["いらっしゃいませ"]},
                                {"code": 401, "parameters": ["宿泊しますか？"]},
                                {"code": 102, "parameters": [["はい", "いいえ"], 0, 0, 2, 0]},
                                {"code": 402, "parameters": [0, "はい"]},
                                {"code": 402, "parameters": [1, "いいえ"]},
                                {"code": 231, "parameters": [1, "てんこ敬礼　着衣", 0, 0, 0, 100, 100, 255, 0]},
                                {"code": 320, "parameters": ["アリス"]},
                                {"code": 0, "parameters": []}
                            ]
                        }]
                    }
                ]
            }),
        );
        write_data(
            &root,
            "Actors.json",
            &serde_json::json!([null, {
                "id": 1,
                "name": "アリス",
                "battlerName": "アクター1",
                "note": "<職業:魔法使い>"
            }]),
        );

        let table = extract_rpgm(&root).unwrap();
        let keys: Vec<&str> = table.strings.iter().map(|s| s.key.as_str()).collect();
        let sources: Vec<&str> = table.strings.iter().map(|s| s.source.as_str()).collect();

        // Generic coverage: event name, choice list, change-name command.
        assert!(keys.contains(&"Map001.json#/events/1/name"));
        assert!(!keys.iter().any(|k| k.contains("/list/3/parameters")));
        assert!(keys.contains(&"Map001.json#/events/1/pages/0/list/7/parameters/0"));
        // Typed coverage still present and not duplicated.
        assert!(keys.contains(&"Map001.json#displayName"));
        assert!(keys.contains(&"Map001.json#e1/p0/i1"));
        assert!(keys.contains(&"Map001.json#e1/p0/n0"));
        assert!(keys.contains(&"Map001.json#e1/p0/c4"));
        assert!(keys.contains(&"Map001.json#e1/p0/c5"));
        assert_eq!(sources.iter().filter(|s| **s == "はい").count(), 1);
        assert!(keys.contains(&"Actors.json#1/name"));
        let dialogue = table
            .strings
            .iter()
            .find(|s| s.key == "Map001.json#e1/p0/i1")
            .unwrap();
        assert!(dialogue.source.starts_with("いらっしゃいませ"));
        assert_eq!(
            table
                .strings
                .iter()
                .filter(|s| s.source.contains("いらっしゃいませ"))
                .count(),
            1
        );
        // Notes and resource filenames are not prose.
        assert!(!sources.iter().any(|s| s.contains("メモ")));
        assert!(!sources.iter().any(|s| s.contains("翻訳しない")));
        assert!(!sources.iter().any(|s| *s == "アクター1"));
        assert!(!sources.iter().any(|s| s.contains("てんこ敬礼")));
    }

    #[test]
    fn extracts_runtime_name_pop_tags_from_notes_and_annotations() {
        let root = temp_root("namepop");
        write_data(
            &root,
            "Map001.json",
            &serde_json::json!({
                "events": [null, {
                    "id": 1,
                    "name": "EV002",
                    "note": "<namePop:ウィドウ　敗北フェラ 12>",
                    "pages": [{
                        "list": [
                            {"code": 108, "parameters": ["<namePop:レミィ　乱交 -48 blue>"]},
                            {"code": 0, "parameters": []}
                        ]
                    }]
                }]
            }),
        );

        let table = extract_rpgm(&root).unwrap();
        let by_key: HashMap<&str, &str> = table
            .strings
            .iter()
            .map(|s| (s.key.as_str(), s.source.as_str()))
            .collect();
        assert_eq!(
            by_key.get("Map001.json#e1/namePop0").copied(),
            Some("ウィドウ　敗北フェラ")
        );
        assert_eq!(
            by_key.get("Map001.json#e1/p0/t0/namePop0").copied(),
            Some("レミィ　乱交")
        );
        assert!(!by_key.values().any(|s| s.contains("namePop")));
        assert!(!by_key.values().any(|s| s.contains("blue")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_plugin_command_choices_from_nested_json_strings() {
        let root = temp_root("plugin-choices");
        let choices = r#"[{"label":"次のフェーズに進む","switchId":"","resultNumber":"0"}]"#;
        write_data(
            &root,
            "Map001.json",
            &serde_json::json!({
                "events": [{
                    "id": 1,
                    "pages": [{"list": [
                        {"code": 357, "parameters": [
                            "LL_GalgeChoiceWindow", "showChoice", "選択肢の表示",
                            {"choices": choices, "maxCols": "1"}
                        ]},
                        {"code": 0, "parameters": []}
                    ]}]
                }]
            }),
        );

        let table = extract_rpgm(&root).unwrap();
        let by_key: HashMap<&str, &str> = table
            .strings
            .iter()
            .map(|s| (s.key.as_str(), s.source.as_str()))
            .collect();
        assert_eq!(
            by_key.get("Map001.json#e1/p0/a0~choices~0~label").copied(),
            Some("次のフェーズに進む")
        );
        assert!(!by_key.values().any(|s| s.contains("switchId")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn skips_plugin_resource_names() {
        let root = temp_root("plugin-resource-names");
        write_data(
            &root,
            "System.json",
            &serde_json::json!({"gameTitle": "テスト"}),
        );
        std::fs::create_dir_all(root.join("js")).unwrap();
        std::fs::create_dir_all(root.join("img/pictures")).unwrap();
        std::fs::write(root.join("img/pictures/魔王姉　立ち絵6.png"), b"x").unwrap();
        let sp = serde_json::json!([{
            "id": "1",
            "imageName": "魔王姉　立ち絵6",
            "note": "表示するセリフ"
        }]);
        let plugins = serde_json::json!([{
            "name": "Standing",
            "status": true,
            "description": "",
            "parameters": { "sPictures": serde_json::to_string(&sp).unwrap() }
        }]);
        let plugins_js = format!("var $plugins = {};\n", serde_json::to_string(&plugins).unwrap());
        std::fs::write(root.join("js/plugins.js"), plugins_js).unwrap();

        let table = extract_rpgm(&root).unwrap();
        let by_key: HashMap<&str, &str> = table
            .strings
            .iter()
            .map(|s| (s.key.as_str(), s.source.as_str()))
            .collect();
        assert!(
            !by_key.values().any(|s| s.contains("魔王姉")),
            "imageName must not be extracted: {by_key:?}"
        );
        assert_eq!(
            by_key.get("js/plugins.js#p0/sPictures/0/note").copied(),
            Some("表示するセリフ")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn extraction_reads_backup_originals_when_game_is_applied() {
        let root = temp_root("backup-originals");
        let backup = temp_root("backup-originals-bak");
        write_data(
            &root,
            "System.json",
            &serde_json::json!({"gameTitle": "翻訳済み"}),
        );
        write_data(
            &root,
            "Map001.json",
            &serde_json::json!({
                "events": [{
                    "id": 1,
                    "pages": [{"list": [
                        {"code": 401, "parameters": ["翻訳済みせりふ"]}
                    ]}]
                }]
            }),
        );
        let orig_data = backup.join("data");
        std::fs::create_dir_all(&orig_data).unwrap();
        std::fs::write(
            orig_data.join("System.json"),
            serde_json::to_vec(&serde_json::json!({"gameTitle": "げーむ"})).unwrap(),
        )
        .unwrap();
        std::fs::write(
            orig_data.join("Map001.json"),
            serde_json::to_vec(&serde_json::json!({
                "events": [{
                    "id": 1,
                    "pages": [{"list": [
                        {"code": 401, "parameters": ["元のせりふ"]}
                    ]}]
                }]
            }))
            .unwrap(),
        )
        .unwrap();

        let table = extract_rpgm_opts(
            &root,
            ExtractOptions {
                translate_plugins: false,
                backup_dir: Some(backup.clone()),
            },
        )
        .unwrap();
        let sources: Vec<&str> = table.strings.iter().map(|s| s.source.as_str()).collect();
        assert!(sources.contains(&"元のせりふ"), "{sources:?}");
        assert!(sources.contains(&"げーむ"), "{sources:?}");
        assert!(!sources.contains(&"翻訳済みせりふ"), "{sources:?}");
        assert!(!sources.contains(&"翻訳済み"), "{sources:?}");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

}
