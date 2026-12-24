    #[test]
    fn multiple_wrapped_messages_shift_choices_once() {
        let root = temp_dir("multi-wrap-shift");
        let data = root.join("data");
        let cache = temp_dir("multi-wrap-shift-cache");
        let backup = cache.join("backup");

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        let list = vec![
            serde_json::json!({"code": 101, "parameters": ["", 0, 0, 2, ""]}),
            serde_json::json!({"code": 401, "parameters": ["一"]}),
            serde_json::json!({"code": 401, "parameters": ["二"]}),
            serde_json::json!({"code": 401, "parameters": ["三"]}),
            serde_json::json!({"code": 101, "parameters": ["", 0, 0, 2, ""]}),
            serde_json::json!({"code": 401, "parameters": ["四"]}),
            serde_json::json!({"code": 401, "parameters": ["五"]}),
            serde_json::json!({"code": 401, "parameters": ["六"]}),
            serde_json::json!({
                "code": 102,
                "parameters": [["スキップ！"], 0, 0, 2, 0]
            }),
            serde_json::json!({"code": 402, "parameters": [0, "スキップ！"]}),
            serde_json::json!({"code": 0, "parameters": []}),
        ];
        write(
            &data.join("Map001.json"),
            &serde_json::json!({"events": [{"id": 1, "pages": [{"list": list}]}]}),
        );

        let first = "Map001.json#e1/p0/i1";
        let second = "Map001.json#e1/p0/i5";
        let choice = "Map001.json#e1/p0/c9";
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(
            cache.join("strings.jsonl"),
            format!(
                "{}\n{}\n{}\n",
                serde_json::json!({"key": first, "source": "一\n二\n三"}),
                serde_json::json!({"key": second, "source": "四\n五\n六"}),
                serde_json::json!({"key": choice, "source": "スキップ！"})
            ),
        )
        .unwrap();

        let pairs = vec![
            (first.to_string(), "a\nb\nc\nd\ne\nf".to_string()),
            (second.to_string(), "g\nh\ni\nj".to_string()),
            (choice.to_string(), "Skip!".to_string()),
        ];
        apply_rpgm(&root, &pairs, &backup).unwrap();

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let list = now["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list[12]["code"].as_i64(), Some(102));
        assert_eq!(list[12]["parameters"][0][0], "Skip!");
        assert_eq!(list[13]["code"].as_i64(), Some(402));
        assert_eq!(list[13]["parameters"][1], "Skip!");

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn name_pop_tags_apply_and_undo_without_touching_arguments() {
        let root = temp_dir("namepop-apply");
        let data = root.join("data");
        let backup = temp_dir("namepop-apply-backup");

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        write(
            &data.join("Map001.json"),
            &serde_json::json!({
                "events": [{
                    "id": 1,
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

        let pairs = vec![
            (
                "Map001.json#e1/namePop0".to_string(),
                "Widow defeat".to_string(),
            ),
            (
                "Map001.json#e1/p0/t0/namePop0".to_string(),
                "Remy orgy".to_string(),
            ),
        ];
        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let ev = &now["events"][0];
        assert_eq!(ev["note"], "<namePop:Widow　defeat 12>");
        assert_eq!(
            ev["pages"][0]["list"][0]["parameters"][0],
            "<namePop:Remy　orgy -48 blue>"
        );
        // TMNamePop still sees one label token followed by shift/color.
        let note = ev["note"].as_str().unwrap();
        assert_eq!(note.split(' ').next(), Some("<namePop:Widow　defeat"));
        assert_eq!(note.split(' ').nth(1), Some("12>"));

        undo_file_rpgm(&root, &backup, "Map001.json").unwrap();
        let restored: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        assert_eq!(restored["events"][0]["note"], "<namePop:ウィドウ　敗北フェラ 12>");

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn plugin_choices_nested_json_strings_apply_and_undo() {
        let root = temp_dir("plugin-choices");
        let data = root.join("data");
        let backup = temp_dir("plugin-choices-backup");
        let original = r#"[{"label":"次のフェーズに進む","switchId":"","resultNumber":"0"}]"#;

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        write(
            &data.join("Map001.json"),
            &serde_json::json!({
                "events": [{
                    "id": 1,
                    "pages": [{"list": [
                        {"code": 357, "parameters": [
                            "LL_GalgeChoiceWindow", "showChoice", "選択肢の表示",
                            {"choices": original, "maxCols": "1"}
                        ]},
                        {"code": 0, "parameters": []}
                    ]}]
                }]
            }),
        );

        let pairs = vec![(
            "Map001.json#e1/p0/a0~choices~0~label".to_string(),
            "Proceed to the next phase".to_string(),
        )];
        apply_rpgm(&root, &pairs, &backup).unwrap();

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let raw = now["events"][0]["pages"][0]["list"][0]["parameters"][3]["choices"]
            .as_str()
            .unwrap();
        let choices: Value = serde_json::from_str(raw).unwrap();
        assert!(choices[0].is_string(), "struct<choices>[] items stay JSON strings");
        let item: Value = serde_json::from_str(choices[0].as_str().unwrap()).unwrap();
        assert_eq!(item["label"], "Proceed to the next phase");
        assert_eq!(item["switchId"], "");
        assert_eq!(item["resultNumber"], "0");

        undo_file_rpgm(&root, &backup, "Map001.json").unwrap();
        let restored: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        assert_eq!(
            restored["events"][0]["pages"][0]["list"][0]["parameters"][3]["choices"],
            original
        );

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn plugin_choice_after_wrapped_dialogue_applies_without_backup() {
        let root = temp_dir("plugin-choice-shift");
        let data = root.join("data");
        let cache = temp_dir("plugin-choice-shift-cache");
        let backup = cache.join("backup");
        let original = r#"[{"label":"次のフェーズに進む","switchId":"","resultNumber":"0"}]"#;

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        // Already wrapped: three message commands where the cache source had
        // one, so the plugin command moved from index 2 to index 4.
        write(
            &data.join("Map001.json"),
            &serde_json::json!({
                "events": [{
                    "id": 1,
                    "pages": [{"list": [
                        {"code": 101, "parameters": ["", 0, 0, 2, ""]},
                        {"code": 401, "parameters": ["wrapped 1"]},
                        {"code": 401, "parameters": ["wrapped 2"]},
                        {"code": 401, "parameters": ["wrapped 3"]},
                        {"code": 357, "parameters": [
                            "LL_GalgeChoiceWindow", "showChoice", "選択肢の表示",
                            {"choices": original}
                        ]},
                        {"code": 0, "parameters": []}
                    ]}]
                }]
            }),
        );

        let dialogue_key = "Map001.json#e1/p0/i1";
        let choice_key = "Map001.json#e1/p0/a2~choices~0~label";
        let translation = "one\ntwo\nthree\nfour\nfive";
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(
            cache.join("strings.jsonl"),
            format!(
                "{}\n{}\n",
                serde_json::json!({"key": dialogue_key, "source": "one", "translation": translation}),
                serde_json::json!({"key": choice_key, "source": "次のフェーズに進む", "translation": "Proceed"})
            ),
        )
        .unwrap();

        let pairs = vec![
            (dialogue_key.to_string(), translation.to_string()),
            (choice_key.to_string(), "Proceed".to_string()),
        ];
        apply_rpgm(&root, &pairs, &backup).unwrap();

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let list = now["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list[6]["code"].as_i64(), Some(357));
        let raw = list[6]["parameters"][3]["choices"].as_str().unwrap();
        let choices: Value = serde_json::from_str(raw).unwrap();
        assert!(choices[0].is_string());
        let item: Value = serde_json::from_str(choices[0].as_str().unwrap()).unwrap();
        assert_eq!(item["label"], "Proceed");

        undo_file_rpgm(&root, &backup, "Map001.json").unwrap();
        let restored: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let list = restored["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list[4]["code"].as_i64(), Some(357));
        assert_eq!(list[4]["parameters"][3]["choices"], original);

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache);
    }

