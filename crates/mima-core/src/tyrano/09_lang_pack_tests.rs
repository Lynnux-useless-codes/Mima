#[cfg(test)]
mod lang_pack_tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-tyrano-langpack-{name}-{}-{}",
            std::process::id(),
            crate::analytics::now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn insert_asar_file(node: &mut Value, parts: &[&str], size: usize, offset: u64) {
        if parts.len() == 1 {
            if node.get("files").is_none() {
                node["files"] = serde_json::json!({});
            }
            node["files"][parts[0]] =
                serde_json::json!({"size": size, "offset": offset.to_string()});
            return;
        }
        if node.get("files").is_none() {
            node["files"] = serde_json::json!({});
        }
        let files = node["files"].as_object_mut().unwrap();
        if !files.contains_key(parts[0]) {
            files.insert(parts[0].to_string(), serde_json::json!({"files": {}}));
        }
        let child = files.get_mut(parts[0]).unwrap();
        insert_asar_file(child, &parts[1..], size, offset);
    }

    fn build_asar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut header = serde_json::json!({"files": {}});
        let mut data = Vec::new();
        for (path, bytes) in files {
            let parts: Vec<&str> = path.split('/').collect();
            insert_asar_file(&mut header, &parts, bytes.len(), data.len() as u64);
            data.extend_from_slice(bytes);
        }
        let json = serde_json::to_vec(&header).unwrap();
        let padded = (8 + json.len() + 3) & !3;
        let header_size = padded as u32;
        let mut out = Vec::new();
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&header_size.to_le_bytes());
        out.extend_from_slice(&(header_size - 4).to_le_bytes());
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(&json);
        out.resize(8 + padded, 0);
        out.extend_from_slice(&data);
        out
    }

    fn write_lang_fixture(root: &Path) -> Vec<u8> {
        let scenario = concat!(
            "[glink text=\"プレイする\" target=\"*play\"]\n",
            "#akane\n",
            "こんにちは。[r]元気？\n",
            "[chara_new name=\"akane\" jname=\"茜\"]\n",
        );
        let lang = r#"window.tyrano_lang = {"word":{"go_title":"タイトルに戻る？","exit_game":"終了しますか？"},"novel":{}};"#;
        let bytes = build_asar(&[
            ("index.html", br#"<input type="hidden" id="first_scenario_file" value="first.ks">"#),
            (
                "tyrano/plugins/kag/kag.js",
                b"convertLang loadLang data/others/lang",
            ),
            (
                "tyrano/plugins/kag/kag.tag_system.js",
                b"tyrano.plugin.kag.tag.lang_set = {};",
            ),
            ("tyrano/lang.js", lang.as_bytes()),
            ("data/scenario/first.ks", scenario.as_bytes()),
            ("data/image/keep.bin", b"\x00\x01keep\xff"),
        ]);
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.asar"), &bytes).unwrap();
        bytes
    }

    fn fixture_translations(root: &Path) -> (Vec<(String, String)>, [String; 4]) {
        let table = extract_tyrano(root).unwrap();
        let text_key = |source: &str| {
            table
                .strings
                .iter()
                .find(|s| s.source == source)
                .unwrap_or_else(|| panic!("missing source {source:?} in {:?}", table.strings.iter().map(|s| &s.source).collect::<Vec<_>>()))
                .key
                .clone()
        };
        let glink = text_key("プレイする");
        let line = text_key("こんにちは。[r]元気？");
        let jname = text_key("茜");
        let go_title = table
            .strings
            .iter()
            .find(|s| s.key.ends_with("#lang:word:go_title"))
            .unwrap()
            .key
            .clone();
        let translations = vec![
            (glink.clone(), "Play".to_string()),
            (line.clone(), "Hello.[r]How are you?".to_string()),
            (jname.clone(), "Akane".to_string()),
            (go_title.clone(), "Return to title?".to_string()),
        ];
        (translations, [glink, line, jname, go_title])
    }

    fn read_lang_json(root: &Path) -> serde_json::Value {
        let bytes =
            read_archive_entry_bytes(root, "resources/app.asar/data/others/lang/mima.json")
                .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[test]
    fn default_tyrano_apply_writes_lang_pack_and_keeps_scripts() {
        let root = temp_root("asar");
        let backup = temp_root("backup");
        let original = write_lang_fixture(&root);
        let (translations, keys) = fixture_translations(&root);
        let report = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(report.applied, 4);
        assert_eq!(report.files, 1);

        let json = read_lang_json(&root);
        let scene = &json["scenes"]["first.ks"];
        assert_eq!(scene["scenario"]["こんにちは。"], "Hello.");
        assert_eq!(scene["scenario"]["元気？"], "How are you?");
        assert_eq!(scene["tag"]["glink"]["text"]["プレイする"], "Play");
        assert_eq!(scene["tag"]["chara_new"]["jname"]["茜"], "Akane");
        assert_eq!(json["charas"]["akane"], "Akane");
        assert_eq!(json["systems"]["go_title"], "Return to title?");
        assert_eq!(json["systems"]["exit_game"], "終了しますか？");

        let script =
            read_archive_entry_bytes(&root, "resources/app.asar/data/scenario/first.ks").unwrap();
        let (text, _, _) = crate::kirikiri::decode_script(&script);
        assert!(text.starts_with("[lang_set name=\"mima\"]\n"));
        assert!(text.contains("こんにちは。[r]元気？"));
        assert!(!text.contains("Hello.[r]How are you?"));
        assert_eq!(text.matches("[lang_set name=\"mima\"]").count(), 1);
        assert_eq!(
            read_archive_entry_bytes(&root, "resources/app.asar/data/image/keep.bin").unwrap(),
            b"\x00\x01keep\xff"
        );

        // Re-applying is a no-op.
        let after_first = std::fs::read(root.join("resources/app.asar")).unwrap();
        let again = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(again.applied, 0);
        assert_eq!(again.files, 0);
        assert_eq!(std::fs::read(root.join("resources/app.asar")).unwrap(), after_first);

        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(root.join("resources/app.asar")).unwrap(), original);
        assert!(keys.iter().any(|k| k.contains("#L0:text:0")));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn forced_tyrano_translate_replaces_scripts_directly() {
        let root = temp_root("forced");
        let backup = temp_root("forced-backup");
        let original = write_lang_fixture(&root);
        let (translations, _) = fixture_translations(&root);
        let report =
            apply_tyrano_with_mode(&root, &translations, &backup, true).unwrap();
        assert_eq!(report.applied, 4);
        assert!(read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/others/lang/mima.json"
        )
        .is_err());
        let script =
            read_archive_entry_bytes(&root, "resources/app.asar/data/scenario/first.ks").unwrap();
        let (text, _, _) = crate::kirikiri::decode_script(&script);
        assert!(text.contains("Hello.[r]How are you?"));
        assert!(text.contains("text=\"Play\""));
        assert!(text.contains("jname=\"Akane\""));
        assert!(!text.contains("[lang_set name=\"mima\"]"));
        let lang = read_archive_entry_bytes(&root, "resources/app.asar/tyrano/lang.js").unwrap();
        let (lang_text, _, _) = crate::kirikiri::decode_script(&lang);
        assert!(lang_text.contains("Return to title?"));
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(root.join("resources/app.asar")).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn unsupported_tyrano_engine_falls_back_to_direct_replace() {
        let root = temp_root("fallback");
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("app.asar");
        let original = build_asar(&[
            ("package.json", br#"{"name":"tyranogame"}"#),
            ("data/scenario/a.ks", "こんにちは。\n".as_bytes()),
        ]);
        std::fs::write(&archive, &original).unwrap();
        let backup = temp_root("fallback-backup");
        let table = extract_tyrano(&root).unwrap();
        let key = table.strings[0].key.clone();
        apply_tyrano(
            &root,
            &[(key, "Hello.".to_string())],
            &backup,
        )
        .unwrap();
        assert!(read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/others/lang/mima.json"
        )
        .is_err());
        assert_eq!(
            read_archive_entry_bytes(&root, "resources/app.asar/data/scenario/a.ks").unwrap(),
            b"Hello.\n"
        );
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(&archive).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn language_pack_mode_direct_patches_js_literals_in_same_apply() {
        let root = temp_root("hybrid");
        let backup = temp_root("hybrid-backup");
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        let scenario = "[iscript]\nf.test = \"テスト\";\n[endscript]\nこんにちは。\n";
        let original = build_asar(&[
            (
                "index.html",
                br#"<input type="hidden" id="first_scenario_file" value="first.ks">"#,
            ),
            (
                "tyrano/plugins/kag/kag.js",
                b"convertLang loadLang data/others/lang",
            ),
            (
                "tyrano/plugins/kag/kag.tag_system.js",
                b"tyrano.plugin.kag.tag.lang_set = {};",
            ),
            ("data/scenario/first.ks", scenario.as_bytes()),
        ]);
        std::fs::write(dir.join("app.asar"), &original).unwrap();
        let table = extract_tyrano(&root).unwrap();
        let js_key = table
            .strings
            .iter()
            .find(|s| s.source == "テスト")
            .unwrap()
            .key
            .clone();
        let text_key = table
            .strings
            .iter()
            .find(|s| s.source == "こんにちは。")
            .unwrap()
            .key
            .clone();
        let translations = vec![
            (js_key, "Test".to_string()),
            (text_key, "Hello.".to_string()),
        ];
        let report = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(report.applied, 2);
        let json = read_lang_json(&root);
        assert_eq!(json["scenes"]["first.ks"]["scenario"]["こんにちは。"], "Hello.");
        let script =
            read_archive_entry_bytes(&root, "resources/app.asar/data/scenario/first.ks").unwrap();
        let (text, _, _) = crate::kirikiri::decode_script(&script);
        assert!(text.contains("f.test = \"Test\";"));
        assert!(text.contains("こんにちは。"));
        assert!(!text.contains("Hello."));
        assert!(text.starts_with("[lang_set name=\"mima\"]\n"));
        let again = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(again.applied, 0);
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(dir.join("app.asar")).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn loose_tyrano_language_pack_creates_json_and_undo_removes_it() {
        let root = temp_root("loose");
        let backup = temp_root("loose-backup");
        std::fs::create_dir_all(root.join("tyrano/plugins/kag")).unwrap();
        std::fs::create_dir_all(root.join("data/scenario")).unwrap();
        std::fs::write(
            root.join("tyrano/plugins/kag/kag.js"),
            b"convertLang loadLang data/others/lang",
        )
        .unwrap();
        std::fs::write(
            root.join("tyrano/plugins/kag/kag.tag_system.js"),
            b"tyrano.plugin.kag.tag.lang_set = {};",
        )
        .unwrap();
        let original_ks = "こんにちは。\n".as_bytes().to_vec();
        std::fs::write(root.join("data/scenario/first.ks"), &original_ks).unwrap();
        let table = extract_tyrano(&root).unwrap();
        let key = table.strings[0].key.clone();
        let report = apply_tyrano(
            &root,
            &[(key, "Hello.".to_string())],
            &backup,
        )
        .unwrap();
        assert_eq!(report.applied, 1);
        let lang_path = root.join("data/others/lang/mima.json");
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&lang_path).unwrap()).unwrap();
        assert_eq!(json["scenes"]["first.ks"]["scenario"]["こんにちは。"], "Hello.");
        let script = std::fs::read_to_string(root.join("data/scenario/first.ks")).unwrap();
        assert!(script.starts_with("[lang_set name=\"mima\"]\n"));
        assert!(script.contains("こんにちは。"));
        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(
            std::fs::read(root.join("data/scenario/first.ks")).unwrap(),
            original_ks
        );
        assert!(!lang_path.exists());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }
}
