    #[test]
    fn apply_then_undo_restores_originals() {
        let root = temp_dir("rpgm");
        let data = root.join("data");
        let backup = temp_dir("backup");

        let system = serde_json::json!({
            "gameTitle": "Original",
            "terms": {"basic": ["Attack", "Guard"]}
        });
        let map = serde_json::json!({
            "displayName": "Town",
            "events": [{
                "id": 1,
                "pages": [{"list": [
                    {"code": 401, "parameters": ["Hello"]},
                    {"code": 401, "parameters": ["there"]},
                    {"code": 402, "parameters": ["Yes", "No"]},
                    {"code": 0, "parameters": []}
                ]}]
            }]
        });
        let actors = serde_json::json!([{"id": 1, "name": "Hero"}]);
        let common = serde_json::json!([{
            "id": 1,
            "list": [
                {"code": 401, "parameters": ["Hi"]},
                {"code": 402, "parameters": ["Ok", "Cancel"]}
            ]
        }]);

        write(&data.join("System.json"), &system);
        write(&data.join("Map001.json"), &map);
        write(&data.join("Actors.json"), &actors);
        write(&data.join("CommonEvents.json"), &common);
        let original_map = std::fs::read_to_string(data.join("Map001.json")).unwrap();

        let pairs = vec![
            ("System.json#gameTitle".into(), "Translated".into()),
            ("System.json#terms/basic/0".into(), "Strike".into()),
            ("Map001.json#displayName".into(), "Ville".into()),
            ("Map001.json#e1/p0/i0".into(), "Bonjour\nmonde".into()),
            ("Map001.json#e1/p0/c2".into(), "Oui".into()),
            ("Actors.json#1/name".into(), "Héros".into()),
            ("CommonEvents.json#e1/p0/i0".into(), "Salut".into()),
            ("CommonEvents.json#1/c1".into(), "Annuler".into()),
        ];

        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());
        assert_eq!(report.files, 4);
        assert!(is_applied(&backup));

        let system_now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("System.json")).unwrap())
                .unwrap();
        assert_eq!(system_now["gameTitle"], "Translated");
        assert_eq!(system_now["terms"]["basic"][0], "Strike");

        let map_now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        assert_eq!(map_now["displayName"], "Ville");
        let list = map_now["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list[0]["parameters"][0], "Bonjour");
        assert_eq!(list[1]["parameters"][0], "monde");
        assert_eq!(list[2]["parameters"][1], "Oui");

        let actors_now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Actors.json")).unwrap())
                .unwrap();
        assert_eq!(actors_now[0]["name"], "Héros");

        let common_now: Value = serde_json::from_str(
            &std::fs::read_to_string(data.join("CommonEvents.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(common_now[0]["list"][0]["parameters"][0], "Salut");
        assert_eq!(common_now[0]["list"][1]["parameters"][1], "Annuler");

        let undo = undo_rpgm(&root, &backup).unwrap();
        assert_eq!(undo.files, 4);
        assert!(!is_applied(&backup));
        assert_eq!(
            std::fs::read_to_string(data.join("Map001.json")).unwrap(),
            original_map
        );
        let system_back: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("System.json")).unwrap())
                .unwrap();
        assert_eq!(system_back["gameTitle"], "Original");
        assert_eq!(system_back["terms"]["basic"][0], "Attack");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn wrapping_multiple_messages_does_not_shift_source_lookups() {
        let root = temp_dir("wrap-multi");
        let data = root.join("data");
        let backup = temp_dir("wrap-multi-backup");
        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        let map = serde_json::json!({
            "events": [{
                "id": 1,
                "pages": [{"list": [
                    {"code": 101, "parameters": ["", 0, 0, 2, "まお"]},
                    {"code": 401, "parameters": ["一行目"]},
                    {"code": 101, "parameters": ["", 0, 0, 2, "ファナ"]},
                    {"code": 401, "parameters": ["二行目"]},
                    {"code": 101, "parameters": ["", 0, 0, 2, "まお"]},
                    {"code": 401, "parameters": ["三行目"]},
                    {"code": 0, "parameters": []}
                ]}]
            }]
        });
        write(&data.join("Map001.json"), &map);
        let long = "This is a deliberately long English line that has to wrap across several message commands inside the game window.";
        let pairs = vec![
            ("Map001.json#e1/p0/n0".to_string(), "Mao".to_string()),
            ("Map001.json#e1/p0/i1".to_string(), long.to_string()),
            ("Map001.json#e1/p0/n2".to_string(), "Fana".to_string()),
            ("Map001.json#e1/p0/i3".to_string(), long.replace("deliberately", "very").to_string()),
            ("Map001.json#e1/p0/n4".to_string(), "Mao".to_string()),
            ("Map001.json#e1/p0/i5".to_string(), long.replace("long", "short").to_string()),
        ];
        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());
        let now: Value = serde_json::from_str(
            &std::fs::read_to_string(data.join("Map001.json")).unwrap(),
        )
        .unwrap();
        let list = now["events"][0]["pages"][0]["list"].as_array().unwrap();
        let names: Vec<&str> = list
            .iter()
            .filter(|c| c["code"].as_i64() == Some(101))
            .map(|c| c["parameters"][4].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["Mao", "Fana", "Mao"]);
        // Three 101 message groups, each with wrapped text and no gaps/holes.
        let mut got = Vec::new();
        let mut current = Vec::new();
        for cmd in list {
            match cmd["code"].as_i64() {
                Some(101) => {
                    if !current.is_empty() {
                        got.push(current.join(" "));
                        current.clear();
                    }
                }
                Some(401) => current.push(cmd["parameters"][0].as_str().unwrap().to_string()),
                _ => {}
            }
        }
        if !current.is_empty() {
            got.push(current.join(" "));
        }
        assert_eq!(got.len(), 3, "{got:?}");
        assert!(got[0].contains("deliberately long"));
        assert!(got[1].contains("very long"));
        assert!(got[2].contains("short"));
        // Every 401 belongs to its own speaker group, not another group's leftover.
        assert_eq!(list.iter().filter(|c| c["code"].as_i64() == Some(101)).count(), 3);
    }

    #[test]
    fn set_dialogue_fills_available_commands() {
        let mut list = vec![
            serde_json::json!({"code": 401, "parameters": ["one"]}),
            serde_json::json!({"code": 401, "parameters": ["two"]}),
            serde_json::json!({"code": 0, "parameters": []}),
        ];
        assert!(set_dialogue(&mut list, 0, "a\nb\nc", None));
        assert_eq!(list[0]["parameters"][0], "a");
        assert_eq!(list[1]["parameters"][0], "b\nc");

        assert!(set_dialogue(&mut list, 0, "only", None));
        assert_eq!(list[0]["parameters"][0], "only");
        assert_eq!(list[1]["parameters"][0], "");
    }

    #[test]
    fn wrapping_inserts_message_commands_and_shifts_later_keys() {
        let root = temp_dir("wrap-insert");
        let data = root.join("data");
        let backup = temp_dir("wrap-insert-backup");

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));
        let map = serde_json::json!({
            "events": [{
                "id": 1,
                "pages": [{"list": [
                    {"code": 101, "parameters": ["", 0, 0, 2, ""]},
                    {"code": 401, "parameters": ["短い"]},
                    {"code": 357, "parameters": [
                        "Shop", "open", "", {"label": "Label"}
                    ]},
                    {"code": 0, "parameters": []}
                ]}]
            }]
        });
        write(&data.join("Map001.json"), &map);

        let long = "This single Japanese source line becomes a much longer English sentence that must be split across several message commands before it can be shown inside the small RPG Maker message window without overflowing the edge.";
        let pairs = vec![
            ("Map001.json#e1/p0/i1".to_string(), long.to_string()),
            (
                "Map001.json#e1/p0/a2~label".to_string(),
                "Treasure".to_string(),
            ),
        ];

        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let list = now["events"][0]["pages"][0]["list"].as_array().unwrap();
        let lines: Vec<&str> = list
            .iter()
            .filter(|cmd| cmd["code"].as_i64() == Some(401))
            .filter_map(|cmd| cmd["parameters"][0].as_str())
            .collect();
        assert!(lines.len() > 1, "expected wrapped lines, got {lines:?}");
        assert!(
            lines.iter().all(|line| !line.contains('\n')),
            "embedded newlines must not be written into a 401 command: {lines:?}"
        );
        let rebuilt = lines
            .iter()
            .flat_map(|line| line.split_whitespace())
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(rebuilt, long);

        // The plugin command was originally after the dialogue; its key had
        // to follow the inserted commands to the new index.
        let plugin = list
            .iter()
            .find(|cmd| cmd["code"].as_i64() == Some(357))
            .unwrap();
        assert_eq!(plugin["parameters"][3]["label"], "Treasure");

        // Re-applying the same cache must be idempotent: no duplicate lines,
        // and later command keys still land on the shifted command.
        let again = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(again.applied, pairs.len());
        let again_json: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let again_list = again_json["events"][0]["pages"][0]["list"]
            .as_array()
            .unwrap();
        assert_eq!(again_list.len(), list.len());
        let again_plugin = again_list
            .iter()
            .find(|cmd| cmd["code"].as_i64() == Some(357))
            .unwrap();
        assert_eq!(again_plugin["parameters"][3]["label"], "Treasure");

        // Undo restores the original file, removing every inserted command.
        let undone = undo_file_rpgm(&root, &backup, "Map001.json").unwrap();
        assert_eq!(undone.remaining, 0);
        let restored: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map001.json")).unwrap())
                .unwrap();
        let restored_list = restored["events"][0]["pages"][0]["list"]
            .as_array()
            .unwrap();
        assert_eq!(restored_list.len(), 4);
        assert_eq!(restored_list[1]["parameters"][0], "短い");
        assert_eq!(restored_list[2]["parameters"][3]["label"], "Label");
        assert!(applied_files(&backup).is_empty());

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn already_wrapped_file_without_backup_still_shifts_choice_keys() {
        let root = temp_dir("wrapped-no-backup");
        let data = root.join("data");
        let cache = temp_dir("wrapped-no-backup-cache");
        let backup = cache.join("backup");

        write(&data.join("System.json"), &serde_json::json!({"gameTitle": "T"}));

        // The game file has already been wrapped: six 401 commands where the
        // original source had three. There is no backup to recover from.
        let mut list = vec![serde_json::json!({"code": 101, "parameters": ["", 0, 0, 2, ""]})];
        for i in 0..6 {
            list.push(serde_json::json!({"code": 401, "parameters": [format!("wrapped {i}")]}));
        }
        for _ in 0..16 {
            list.push(serde_json::json!({"code": 0, "parameters": []}));
        }
        list.push(serde_json::json!({
            "code": 102,
            "parameters": [["スキップ！", "普通にゲームをする"], 0, 0, 2, 0]
        }));
        list.push(serde_json::json!({"code": 402, "parameters": [0, "スキップ！"]}));
        list.push(serde_json::json!({"code": 0, "parameters": []}));
        assert_eq!(list.len(), 26);
        write(
            &data.join("Map005.json"),
            &serde_json::json!({"events": [{"id": 1, "pages": [{"list": list}]}]}),
        );

        let dialogue_key = "Map005.json#e1/p0/i1";
        let choice_key = "Map005.json#e1/p0/c21";
        let source = "one\ntwo\nthree";
        let long = "This single Japanese source line becomes a much longer English sentence that must be split across several message commands before it can be shown inside the small RPG Maker message window without overflowing the edge.";
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(
            cache.join("strings.jsonl"),
            format!(
                "{}\n{}\n",
                serde_json::json!({"key": dialogue_key, "source": source, "translation": long}),
                serde_json::json!({"key": choice_key, "source": "スキップ！", "translation": "Skip!"})
            ),
        )
        .unwrap();

        let pairs = vec![
            (dialogue_key.to_string(), long.to_string()),
            (choice_key.to_string(), "Skip!".to_string()),
        ];
        let report = apply_rpgm(&root, &pairs, &backup).unwrap();
        assert_eq!(report.applied, pairs.len());

        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(data.join("Map005.json")).unwrap())
                .unwrap();
        let list = now["events"][0]["pages"][0]["list"].as_array().unwrap();
        assert_eq!(list.len(), 26, "no duplicate message commands");
        assert_eq!(list[23]["code"].as_i64(), Some(102));
        assert_eq!(list[23]["parameters"][0][0], "Skip!");
        assert_eq!(list[24]["code"].as_i64(), Some(402));
        assert_eq!(list[24]["parameters"][1], "Skip!");

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache);
    }

