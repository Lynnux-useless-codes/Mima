    #[test]
    fn cheat_locale_labels_map_codes_and_fallbacks() {
        assert_eq!(cheat_locale_label(None), "System default");
        assert_eq!(cheat_locale_label(Some("ja_JP.UTF-8")), "日本語 (Japanese)");
        assert_eq!(cheat_locale_label(Some("zh_CN.UTF-8")), "简体中文 (Chinese)");
        assert_eq!(cheat_locale_label(Some("en_US.UTF-8")), "English (US)");
        assert_eq!(cheat_locale_label(Some("xx_XX.UTF-8")), "xx_XX.UTF-8");
        let old: CheatGameEntry =
            serde_json::from_str(r#"{"path":"/tmp/x","name":"x","engine":"Ren'Py"}"#).unwrap();
        assert!(old.executable.is_none());
        assert!(old.locale.is_none());
        assert!(!old.online && !old.raw);
        assert!(old.bw_x11 && old.bw_runtime && old.bw_unshare_pid);
        assert!(old.bw_new_session && old.bw_die_with_parent);
        assert!(!old.bw_writable_home && !old.bw_share_tmp);
        assert!(!old.bw_unshare_ipc && !old.bw_unshare_uts);
        assert!(!old.use_own_prefix);
        assert!(!old.favorite);
    }

    #[test]
    fn cheat_history_filter_and_search_include_cheat_catalog() {
        let renpy: CheatGameEntry = serde_json::from_str(
            r#"{"path":"/tmp/r","name":"Fancy Night","engine":"Ren'Py"}"#,
        )
        .unwrap();
        assert!(cheat_game_matches_query(&renpy, "fancy"));
        assert!(cheat_game_matches_query(&renpy, "/tmp/r"));
        assert!(cheat_game_matches_query(&renpy, "renpy"));
        assert!(cheat_game_matches_query(&renpy, "urm"));
        assert!(cheat_game_matches_query(&renpy, "skip unseen"));
        assert!(!cheat_game_matches_query(&renpy, "rpgm"));
        assert!(CheatEngineFilter::RenPy.matches(&renpy.engine));
        assert!(!CheatEngineFilter::RpgMaker.matches(&renpy.engine));

        let rpg: CheatGameEntry = serde_json::from_str(
            r#"{"path":"/tmp/g","name":"G","engine":"RPG Maker MZ"}"#,
        )
        .unwrap();
        assert!(cheat_game_matches_query(&rpg, "cheat ui"));
        assert!(cheat_game_matches_query(&rpg, "walk through walls"));
        assert!(!cheat_game_matches_query(&rpg, "console"));
        assert!(CheatEngineFilter::RpgMaker.matches(&rpg.engine));
        assert!(!CheatEngineFilter::RenPy.matches(&rpg.engine));

        assert!(CheatEngineFilter::Kirikiri.matches("KiriKiri"));
        assert!(CheatEngineFilter::Other.matches("Unsupported"));
        assert!(!CheatEngineFilter::Other.matches("RPG Maker MV"));
        assert!(CheatEngineFilter::All.matches("anything"));
    }

    #[test]
    fn cheat_log_tail_keeps_last_lines_and_truncates_long_ones() {
        let dir = temp_dir("cheat-tail");
        let path = dir.join("latest.log");
        let mut text = String::new();
        for i in 1..=20 {
            text.push_str(&format!("line {i}\n"));
        }
        text.push_str(&format!("{}\n", "x".repeat(300)));
        std::fs::write(&path, text).unwrap();
        let tail = read_cheat_log_tail(&path, 5);
        assert_eq!(tail.len(), 5);
        assert_eq!(tail[0], "line 17");
        assert_eq!(tail[3], "line 20");
        assert!(tail[4].starts_with(&"x".repeat(240)));
        assert!(tail[4].ends_with('…'));
        assert_eq!(tail[4].chars().count(), 241);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_default_games_prefix_and_old_settings_migration() {
        let default_settings = Settings::default();
        assert_eq!(default_settings.games_prefix, "~/Games/Prefix/Mima/default");
        let old: Settings = serde_json::from_str("{\"ollama_port\":11434}").unwrap();
        assert_eq!(old.games_prefix, "~/Games/Prefix/Mima/default");
        let custom: Settings = serde_json::from_str(
            "{\"games_prefix\":\"~/Games/Prefix/Mima/custom\"}",
        )
        .unwrap();
        assert_eq!(custom.games_prefix, "~/Games/Prefix/Mima/custom");

        let claude: Settings = serde_json::from_str(
            "{\"provider\":\"claude\",\"claude_url\":\"https://api.anthropic.com\",\"claude_api_key\":\"sk-ant-test\",\"claude_model\":\"claude-sonnet-4-5\"}",
        )
        .unwrap();
        assert_eq!(claude.provider, AiProvider::Claude);
        assert_eq!(claude.active_model(), "claude-sonnet-4-5");
        let handler = claude.provider_config().handler();
        assert_eq!(handler.provider, AiProvider::Claude);
        assert_eq!(handler.endpoint, "https://api.anthropic.com");
        assert_eq!(handler.model, "claude-sonnet-4-5");
    }

    #[test]
    fn save_kind_filter_only_matches_its_type() {
        assert!(SaveKindFilter::All.matches(mima_core::SaveKind::Str));
        assert!(SaveKindFilter::Int.matches(mima_core::SaveKind::Int));
        assert!(!SaveKindFilter::Int.matches(mima_core::SaveKind::Float));
        assert!(!SaveKindFilter::Bool.matches(mima_core::SaveKind::Str));
    }

    #[test]
    fn infers_array_object_template_defaults_and_unique_ids() {
        let items = vec![
            serde_json::json!({"id":"a","scope":0,"target":50.0,"rankSlot":false,"name":"A"}),
            serde_json::json!({"id":"b","scope":0,"target":75.0,"rankSlot":false,"name":"B"}),
            serde_json::json!({"id":"c","scope":0,"target":6.0,"rankSlot":false,"name":"C"}),
        ];
        let template = infer_array_item_template(&items).unwrap();
        let keys: Vec<&str> = template.fields.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, vec!["id", "scope", "target", "rankSlot", "name"]);
        let id = template.fields.iter().find(|f| f.key == "id").unwrap();
        assert!(id.unique);
        assert_eq!(id.value, Value::String(String::new()));
        let scope = template.fields.iter().find(|f| f.key == "scope").unwrap();
        assert!(!scope.unique);
        assert_eq!(scope.value, Value::from(0));
        let target = template.fields.iter().find(|f| f.key == "target").unwrap();
        assert!(!target.unique);
        assert_eq!(target.value, serde_json::json!(0.0));
        let rank = template.fields.iter().find(|f| f.key == "rankSlot").unwrap();
        assert_eq!(rank.value, Value::Bool(false));
        let name = template.fields.iter().find(|f| f.key == "name").unwrap();
        assert_eq!(name.value, Value::String(String::new()));
        assert!(matches!(template.value, Value::Object(_)));
    }

    #[test]
    fn infers_scalar_array_defaults_and_empty_array() {
        assert!(infer_array_item_template(&[]).is_none());
        let strings = vec![
            Value::String("a".into()),
            Value::String("b".into()),
        ];
        let t = infer_array_item_template(&strings).unwrap();
        assert_eq!(t.value, Value::String(String::new()));
        let bools = vec![Value::Bool(true), Value::Bool(true), Value::Bool(false)];
        let t = infer_array_item_template(&bools).unwrap();
        assert_eq!(t.value, Value::Bool(true));
        let floats = vec![serde_json::json!(1.5), serde_json::json!(2.5)];
        let t = infer_array_item_template(&floats).unwrap();
        assert!(matches!(t.value, Value::Number(_)));
        assert_eq!(t.value.as_f64(), Some(0.0));
    }

    #[test]
    fn suggests_missing_fields_from_sibling_objects() {
        let root = serde_json::json!({
            "list": [
                {"id": "a", "x": 1},
                {"id": "b", "x": 2, "new_flag": false},
                {"id": "c", "x": 3, "new_flag": true}
            ]
        });
        let scope = vec![
            mima_core::SaveKey::Key("list".into()),
            mima_core::SaveKey::Index(0),
        ];
        let current = root["list"][0].as_object().unwrap();
        let suggestions = infer_object_field_suggestions(&root, &scope, current);
        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].key, "new_flag");
        assert_eq!(suggestions[0].occurrences, 2);
        assert_eq!(suggestions[0].total, 2);
        assert_eq!(suggestions[0].value, Value::Bool(false));
    }


    #[test]
    fn rpgmaker_inference_ignores_jsonex_metadata_and_unwraps_arrays() {
        let items = vec![
            serde_json::json!({
                "@c": 10,
                "@": "Game_Item",
                "name": "Potion",
                "tags": {"@c": 11, "@a": ["heal"]}
            }),
            serde_json::json!({
                "@c": 12,
                "@": "Game_Item",
                "name": "Ether",
                "tags": {"@c": 13, "@a": ["mana"]}
            }),
        ];
        let template = infer_array_item_template(&items).unwrap();
        let keys: Vec<&str> = template.fields.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, vec!["name", "tags"]);
        assert!(keys.iter().all(|k| !k.starts_with('@')));
        let tags = template.fields.iter().find(|f| f.key == "tags").unwrap();
        assert!(tags.value.is_array());
        assert!(matches!(template.value, Value::Object(_)));

        let root = serde_json::json!({
            "party": {
                "@c": 1,
                "_actors": {"@c": 2, "@a": [
                    {"@c": 3, "@": "Actor", "name": "A"},
                    {"@c": 4, "@": "Actor", "name": "B", "nickname": ""}
                ]},
                "@": "Game_Party"
            }
        });
        let scope = vec![
            mima_core::SaveKey::Key("party".into()),
            mima_core::SaveKey::Key("_actors".into()),
            mima_core::SaveKey::Index(0),
        ];
        let current = root["party"]["_actors"]["@a"][0].as_object().unwrap();
        let suggestions = infer_object_field_suggestions(&root, &scope, current);
        let keys: Vec<&str> = suggestions.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, vec!["nickname"]);
    }

    #[test]
    fn save_history_dedupes_and_caps_recent_entries() {
        let mut history = SaveHistory::default();
        history.record_file("/saves/a.json");
        history.record_file("/saves/b.json");
        history.record_file("/saves/a.json");
        assert_eq!(
            history.recent_files,
            vec!["/saves/a.json", "/saves/b.json"]
        );
        for i in 0..20 {
            history.record_folder(&format!("/save/folder{i}"));
        }
        assert_eq!(history.recent_folders.len(), MAX_HISTORY_FOLDERS);
        assert_eq!(history.recent_folders[0], "/save/folder19");
        assert_eq!(normalize_history_path("/a/b/"), "/a/b");
        assert_eq!(normalize_history_path("/"), "/");
    }

