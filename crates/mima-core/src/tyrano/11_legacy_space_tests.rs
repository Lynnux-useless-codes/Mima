#[cfg(test)]
mod legacy_space_tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mima-tyrano-legacy-space-{name}-{}-{}",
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

    fn scenario() -> &'static str {
        concat!(
            "[glink text=\"プレイする\" target=\"*play\"]\n",
            "[chara_new name=\"hero\" jname=\"主人公\"]\n",
            "[eval exp=\"f.label = '選択肢'\"]\n",
            "[tb_eval exp=\"f.item='栄養ドリンク'\" name=\"item\" cmd=\"=\" op=\"t\" val=\"栄養ドリンク\" val_2=\"undefined\"]\n",
            "こんにちは、テストです。\n",
        )
    }

    fn write_fixture(root: &Path, parser: &str, config: &str, lang_support: bool) -> Vec<u8> {
        let mut files: Vec<(&str, &[u8])> = vec![
            ("data/scenario/first.ks", scenario().as_bytes()),
            (
                "tyrano/plugins/kag/kag.parser.js",
                parser.as_bytes(),
            ),
            ("data/system/Config.tjs", config.as_bytes()),
        ];
        if lang_support {
            files.push((
                "index.html",
                br#"<input type="hidden" id="first_scenario_file" value="first.ks">"#,
            ));
            files.push((
                "tyrano/plugins/kag/kag.js",
                b"convertLang loadLang data/others/lang",
            ));
            files.push((
                "tyrano/plugins/kag/kag.tag_system.js",
                b"tyrano.plugin.kag.tag.lang_set = {};",
            ));
        }
        let bytes = build_asar(&files);
        let dir = root.join("resources");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.asar"), &bytes).unwrap();
        bytes
    }

    fn translations(root: &Path) -> Vec<(String, String)> {
        let table = extract_tyrano(root).unwrap();
        let find = |suffix: &str| {
            table
                .strings
                .iter()
                .find(|s| s.key.ends_with(suffix))
                .unwrap_or_else(|| panic!("missing key suffix {suffix}"))
                .key
                .clone()
        };
        vec![
            (find("#L0:text:0"), "Play now".to_string()),
            (find("#L1:jname:0"), "Hero Name".to_string()),
            (find("#L2:expr:0:0"), "Choice One".to_string()),
            (find("#L3:expr:0:0"), "Nutrient Drink".to_string()),
            (find("#L3:val:0"), "Nutrient Drink".to_string()),
            (find("#L4"), "Hello there, world.".to_string()),
        ]
    }

    const OLD_PARSER: &str = "tyrano.plugin.kag.parser={makeTag:function(s,l){\" \"==c&&(c=\"\")}};";
    const NEW_PARSER: &str = "// KeepSpaceInParameterValue Supported";

    #[test]
    fn old_parser_uses_nbsp_for_ui_attrs_and_expr_literals() {
        let root = temp_root("old");
        let backup = temp_root("old-backup");
        let original = write_fixture(&root, OLD_PARSER, "", false);
        let translations = translations(&root);
        let report = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(report.applied, 6);
        let bytes = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/first.ks",
        )
        .unwrap();
        let (text, _, _) = crate::kirikiri::decode_script(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].contains("text=\"Play\u{00A0}now\""), "{}", lines[0]);
        assert!(lines[1].contains("jname=\"Hero\u{00A0}Name\""), "{}", lines[1]);
        assert!(lines[2].contains("'Choice\u{00A0}One'"), "{}", lines[2]);
        assert_eq!(
            lines[3].matches("Nutrient\u{00A0}Drink").count(),
            2,
            "{}",
            lines[3]
        );
        // Dialogue lines are not tag parameters and keep ordinary spaces.
        assert_eq!(lines[4], "Hello there, world.");

        let after = std::fs::read(root.join("resources/app.asar")).unwrap();
        let again = apply_tyrano(&root, &translations, &backup).unwrap();
        assert_eq!(again.applied, 0);
        assert_eq!(std::fs::read(root.join("resources/app.asar")).unwrap(), after);

        crate::apply::undo_rpgm(&root, &backup).unwrap();
        assert_eq!(std::fs::read(root.join("resources/app.asar")).unwrap(), original);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn new_parser_preserves_ascii_spaces_by_default() {
        let root = temp_root("new");
        let backup = temp_root("new-backup");
        write_fixture(
            &root,
            NEW_PARSER,
            ";KeepSpaceInParameterValue = 2;\n",
            false,
        );
        let translations = translations(&root);
        apply_tyrano(&root, &translations, &backup).unwrap();
        let bytes = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/first.ks",
        )
        .unwrap();
        let (text, _, _) = crate::kirikiri::decode_script(&bytes);
        assert!(text.contains("text=\"Play now\""), "{text}");
        assert!(text.contains("jname=\"Hero Name\""), "{text}");
        assert!(text.contains("'Choice One'"), "{text}");
        assert!(!text.contains('\u{00A0}'), "{text}");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn config_level_one_enables_nbsp_even_on_new_parser() {
        let root = temp_root("config-one");
        let backup = temp_root("config-one-backup");
        write_fixture(
            &root,
            NEW_PARSER,
            ";KeepSpaceInParameterValue = 1;\n",
            false,
        );
        let translations = translations(&root);
        apply_tyrano(&root, &translations, &backup).unwrap();
        let bytes = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/scenario/first.ks",
        )
        .unwrap();
        let (text, _, _) = crate::kirikiri::decode_script(&bytes);
        assert!(text.contains("text=\"Play\u{00A0}now\""), "{text}");
        assert!(text.contains("jname=\"Hero\u{00A0}Name\""), "{text}");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }

    #[test]
    fn lang_pack_gets_nbsp_when_parser_strips_spaces() {
        let root = temp_root("lang");
        let backup = temp_root("lang-backup");
        write_fixture(
            &root,
            NEW_PARSER,
            ";KeepSpaceInParameterValue = 1;\n",
            true,
        );
        let translations = translations(&root);
        apply_tyrano(&root, &translations, &backup).unwrap();
        let bytes = read_archive_entry_bytes(
            &root,
            "resources/app.asar/data/others/lang/mima.json",
        )
        .unwrap();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            json["scenes"]["first.ks"]["tag"]["glink"]["text"]["プレイする"],
            "Play\u{00A0}now"
        );
        assert_eq!(
            json["scenes"]["first.ks"]["tag"]["chara_new"]["jname"]["主人公"],
            "Hero\u{00A0}Name"
        );
        assert_eq!(json["charas"]["hero"], "Hero\u{00A0}Name");
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&backup);
    }
}
